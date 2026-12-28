//! The timeline (Arrangement view): the clip edits and the state of the timeline. The children
//! have the warp, the audio clips of the slots and the arrangement recording (audio input and
//! Session play).
//!
//! Positions are in ticks. The caller snaps them to its grid.

mod capture;
mod input_monitor;
mod recording;
mod resample;
mod slot_audio;
mod takes;
mod warp;
mod warp_renders;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use sounder_engine::{BlockStatus, TrackId};
use sounder_io::record::AudioRecorder;
use sounder_model::{ClipId, MIN_CLIP_TICKS, TimelineClip, TimelineContent};

use super::undo::Step;
use super::{Controller, NoticeKind};
use crate::importer::{ClipPlacement, ImportKind};
use capture::Capture;
use input_monitor::InputMonitor;
use resample::Resample;
use warp_renders::WarpRenders;

pub(super) use warp::clip_warp_tempo;

/// The timeline state of the controller.
pub(super) struct TimelineState {
    /// The clips that the Arrangement view copied.
    pub(super) clipboard: Option<super::clipboard::ClipCopy>,
    /// Tells if the arrangement recording runs.
    pub(super) recording: bool,
    recorder: Option<AudioRecorder>,
    monitor: InputMonitor,
    /// The tracks that get the recorded audio, in the order of the recorder outputs.
    record_tracks: Vec<TrackId>,
    pub(super) resample: Resample,
    /// The position where the recording started, in ticks.
    record_start: f64,
    /// The number of bars of the count-in before a recording from stop.
    pub(super) count_in: u32,
    /// Tells if a recording keeps only the audio after the loop start (punch in).
    punch_in: bool,
    /// Tells if a recording keeps only the audio before the loop end (punch out).
    punch_out: bool,
    /// The folder for new recordings.
    pub(super) record_dir: PathBuf,
    /// The input device ID for recordings, or `None` for the default input device.
    input_device: Option<String>,
    /// The session clip that plays on each track during the arrangement
    /// recording.
    capture: HashMap<TrackId, Capture>,
    /// The timing of the last blocks, for the placement of recordings.
    pub(super) timings: VecDeque<BlockStatus>,
    pub(super) warp: WarpRenders,
    /// Tells if an imported loop gets warp with its tempo.
    warp_new_loops: bool,
    /// The number of the recordings, for the names of their files.
    takes: u32,
}

impl TimelineState {
    pub(super) fn new(record_dir: PathBuf) -> Self {
        Self {
            clipboard: None,
            recording: false,
            recorder: None,
            monitor: InputMonitor::default(),
            record_tracks: Vec::new(),
            resample: Resample::default(),
            record_start: 0.0,
            count_in: 0,
            punch_in: false,
            punch_out: false,
            record_dir,
            input_device: None,
            capture: HashMap::new(),
            timings: VecDeque::new(),
            warp: WarpRenders::default(),
            warp_new_loops: true,
            takes: 0,
        }
    }
}

impl Controller {
    /// Give the track of a clip.
    fn clip_track(&self, id: ClipId) -> Result<TrackId, String> {
        self.project
            .clip(id)
            .map(|(track, _)| track)
            .ok_or_else(|| format!("Clip {id} is gone. Select another clip."))
    }

    /// Change a clip with an undo step and send the new render graph.
    pub(super) fn edit_clip(
        &mut self,
        id: ClipId,
        label: &str,
        change: impl FnOnce(&mut TimelineClip, f64),
    ) -> Result<(), String> {
        self.clip_track(id)?;
        let tempo = self.settings.tempo;
        self.edit(Step::graph(label), |project| {
            project.change_clip(id, |clip| change(clip, tempo));
        });
        Ok(())
    }

    /// Move a clip to `start` ticks, and to another track if `track` is `Some`.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip or the track does not exist, or if a MIDI
    /// clip goes to an audio track (or an audio clip to a MIDI track).
    pub fn move_clip(
        &mut self,
        id: ClipId,
        start: f64,
        track: Option<TrackId>,
    ) -> Result<(), String> {
        let from = self.clip_track(id)?;
        let to = track.unwrap_or(from);
        if to != from {
            let target = self
                .project
                .track(to)
                .ok_or_else(|| format!("Track {to} is gone. Select another track."))?;
            let is_midi_clip = self
                .project
                .clip(id)
                .is_some_and(|(_, c)| matches!(c.content, TimelineContent::Midi(_)));
            if target.is_midi() != is_midi_clip {
                return Err("A MIDI clip needs a MIDI track, an audio clip an audio track.".into());
            }
        }
        self.edit(Step::graph("Move clip"), |project| {
            if let Some((_, mut clip)) = project.remove_clip(id) {
                clip.set_start(start);
                project.insert_clip(to, clip);
            }
        });
        Ok(())
    }

    /// Move the start of a clip to `start` ticks. The content stays in place.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip does not exist.
    pub fn trim_clip_start(&mut self, id: ClipId, start: f64) -> Result<(), String> {
        let map = self.tempo_timeline_48k();
        self.edit_clip(id, "Trim clip", |clip, _| {
            clip.trim_start(start, clip.mean_tempo(&map, start));
        })
    }

    /// Move the end of a clip to `end` ticks.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip does not exist.
    pub fn trim_clip_end(&mut self, id: ClipId, end: f64) -> Result<(), String> {
        let map = self.tempo_timeline_48k();
        self.edit_clip(id, "Trim clip", |clip, _| {
            clip.trim_end(end, clip.mean_tempo(&map, end));
        })
    }

    /// Stretch a clip to `factor` times its length: a MIDI clip with its
    /// notes, an audio clip with its warp (see [`TimelineClip::stretch`]). An
    /// audio clip without warp gets warp in the same undo step, and a notice
    /// tells it.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip does not exist or cannot stretch so far.
    pub fn stretch_clip(&mut self, id: ClipId, factor: f64) -> Result<(), String> {
        let map = self.tempo_timeline_48k();
        let (_, clip) = self
            .project
            .clip(id)
            .ok_or_else(|| format!("Clip {id} is gone. Select another clip."))?;
        let mut new = clip.clone();
        new.stretch(factor, &map)?;
        if (factor - 1.0).abs() < 1e-6 {
            return Ok(());
        }
        let warp_of = |clip: &TimelineClip| match &clip.content {
            TimelineContent::Audio(audio) => audio.warp,
            TimelineContent::Midi(_) => None,
        };
        let warp_on = warp_of(clip).is_none() && warp_of(&new).is_some();
        self.edit_clip(id, "Stretch clip", |clip, _| *clip = new)?;
        self.refresh_warp();
        if warp_on {
            self.notice(
                NoticeKind::Info,
                "Warp on: a stretched clip follows the project tempo and keeps its pitch."
                    .to_owned(),
            );
        }
        Ok(())
    }

    /// Repeat the clip content for `length` ticks, or play it one time (`None`).
    ///
    /// # Errors
    ///
    /// Gives a message if the clip does not exist.
    pub fn set_clip_loop(&mut self, id: ClipId, length: Option<f64>) -> Result<(), String> {
        self.edit_clip(id, "Clip loop", |clip, _| match &mut clip.content {
            TimelineContent::Audio(audio) => {
                let params = &mut audio.clip.params;
                // A new length keeps the trimmed start of the loop (D80).
                if params.looped != length.is_some() {
                    params.loop_offset = 0;
                }
                params.looped = length.is_some();
                if let Some(length) = length {
                    params.loop_length = length.max(MIN_CLIP_TICKS);
                }
            }
            TimelineContent::Midi(midi) => {
                let mut content = (*midi.clip).clone();
                content.looped = length.is_some();
                midi.clip = Arc::new(content);
                midi.length = length.unwrap_or(midi.clip.length()).max(MIN_CLIP_TICKS);
                midi.offset = 0.0;
            }
        })
    }

    /// Split a clip at `at` ticks. Give the ID of the right part.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip does not exist or `at` is not inside it.
    pub fn split_clip(&mut self, id: ClipId, at: f64) -> Result<ClipId, String> {
        let track = self.clip_track(id)?;
        let map = self.tempo_timeline_48k();
        let (left, mut right) = self
            .project
            .clip(id)
            .and_then(|(_, clip)| clip.split(at, &map))
            .ok_or("The split position must be inside the clip.")?;
        Ok(self.edit(Step::graph("Split clip"), |project| {
            right.id = project.new_clip_id();
            let right_id = right.id;
            project.change_clip(id, |clip| *clip = left);
            project.insert_clip(track, right);
            right_id
        }))
    }

    /// Put a copy of a clip directly after it. Give the ID of the copy.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip does not exist.
    pub fn duplicate_clip(&mut self, id: ClipId) -> Result<ClipId, String> {
        let (track, clip) = self
            .project
            .clip(id)
            .map(|(t, c)| (t, c.clone()))
            .ok_or_else(|| format!("Clip {id} is gone. Select another clip."))?;
        let end = clip.end(self.settings.tempo);
        self.paste(track, end, clip, "Duplicate clip")
    }

    /// Put `clip` on a track at `at` ticks with a new ID, as the undo step `label`.
    fn paste(
        &mut self,
        track: TrackId,
        at: f64,
        mut clip: TimelineClip,
        label: &str,
    ) -> Result<ClipId, String> {
        let target = self
            .project
            .track(track)
            .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
        if target.is_midi() != matches!(clip.content, TimelineContent::Midi(_)) {
            return Err("A MIDI clip needs a MIDI track, an audio clip an audio track.".into());
        }
        Ok(self.edit(Step::graph(label), |project| {
            clip.id = project.new_clip_id();
            clip.set_start(at);
            let id = clip.id;
            project.insert_clip(track, clip);
            id
        }))
    }

    /// Remove a clip from the timeline.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip does not exist.
    pub fn delete_clip(&mut self, id: ClipId) -> Result<(), String> {
        self.clip_track(id)?;
        self.edit(Step::graph("Delete clip"), |project| {
            project.remove_clip(id);
        });
        Ok(())
    }

    /// Load an audio file into a new clip on a track at `start` ticks.
    ///
    /// # Errors
    ///
    /// Gives a message if the audio output does not run or the track is not an audio track.
    pub fn add_clip_from_file(
        &mut self,
        track: TrackId,
        path: PathBuf,
        start: f64,
    ) -> Result<(), String> {
        if crate::midi_file::is_midi_file(&path) {
            return self.add_midi_clip_from_file(track, &path, start);
        }
        let rate = self.import_rate();
        if !self.project.track(track).is_some_and(|t| !t.is_midi()) {
            return Err(format!("Track {track} is not an audio track."));
        }
        let placement = ClipPlacement {
            start,
            ..ClipPlacement::default()
        };
        let kind = ImportKind::Place {
            track,
            placements: vec![placement],
            replace: false,
            takes: false,
        };
        self.importer.start(path, kind, rate);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
