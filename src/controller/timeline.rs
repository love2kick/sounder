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
use std::sync::mpsc::Receiver;
use std::sync::{Arc, mpsc};

use sounder_core::input::InputLink;
use sounder_engine::{BlockStatus, TrackId};
use sounder_io::record::{AudioRecorder, QueueRecorder};
use sounder_model::{ClipId, MIN_CLIP_TICKS, TimelineClip, TimelineContent};

use super::warp_queue::{RenderKey, WarpDone, WarpQueue, WarpTarget};
use super::{Controller, NoticeKind};
use crate::importer::{ClipPlacement, ImportKind};
use capture::Capture;

pub(super) use warp::clip_warp_tempo;

/// The timeline state of the controller.
pub(super) struct TimelineState {
    /// The clips that the Arrangement view copied.
    pub(super) clipboard: Option<super::clipboard::ClipCopy>,
    /// Tells if the arrangement recording runs.
    pub(super) recording: bool,
    pub(super) recorder: Option<AudioRecorder>,
    /// The input stream for the monitoring of audio tracks while no
    /// recording runs, and the link that it feeds.
    monitor: Option<(AudioRecorder, Arc<InputLink>)>,
    /// Tells if the last start of the monitor stream failed. The next try
    /// comes after the monitoring is off and on again.
    monitor_failed: bool,
    /// The tracks that get the recorded audio, in the order of the recorder outputs.
    pub(super) record_tracks: Vec<TrackId>,
    /// The resample recording of tracks with an input from another track or
    /// from the master, and its tracks in the order of the outputs.
    resample: Option<(QueueRecorder, Vec<TrackId>)>,
    /// The play position of the first resampled frame, from the engine.
    pub(super) resample_start: Option<f64>,
    /// The position where the recording started, in ticks.
    record_start: f64,
    /// The number of bars of the count-in before a recording from stop.
    pub(super) count_in: u32,
    /// Tells if a recording keeps only the audio after the loop start (punch in).
    pub(super) punch_in: bool,
    /// Tells if a recording keeps only the audio before the loop end (punch out).
    pub(super) punch_out: bool,
    /// The folder for new recordings.
    pub(super) record_dir: PathBuf,
    /// The input device ID for recordings, or `None` for the default input device.
    pub(super) input_device: Option<String>,
    /// The session clip that plays on each track during the arrangement
    /// recording.
    pub(super) capture: HashMap<TrackId, Capture>,
    /// The timing of the last blocks, for the placement of recordings.
    pub(super) timings: VecDeque<BlockStatus>,
    pub(super) warp_queue: WarpQueue,
    warp_rx: Receiver<WarpDone>,
    /// The warp renders in progress or in the queue: clip, tempo and render key.
    warp_pending: Vec<RenderKey>,
    /// The clips and slots of the last render jobs that play now.
    warp_playing: Vec<WarpTarget>,
    /// The renders that failed. A clip does not ask again for the same render.
    warp_failed: Vec<RenderKey>,
    /// The audio, the tempo key and the render key of the renders in
    /// progress or in the queue: a clip with the same render waits for it.
    warp_sources: Vec<(usize, u64, u64)>,
    /// The number of finished warp renders.
    warp_renders: usize,
    /// Tells if an imported loop gets warp with its tempo.
    warp_new_loops: bool,
    takes: u32,
}

impl TimelineState {
    pub(super) fn new(record_dir: PathBuf) -> Self {
        let (warp_tx, warp_rx) = mpsc::channel();
        Self {
            clipboard: None,
            recording: false,
            recorder: None,
            monitor: None,
            monitor_failed: false,
            record_tracks: Vec::new(),
            resample: None,
            resample_start: None,
            record_start: 0.0,
            count_in: 0,
            punch_in: false,
            punch_out: false,
            record_dir,
            input_device: None,
            capture: HashMap::new(),
            timings: VecDeque::new(),
            warp_queue: WarpQueue::new(warp_tx),
            warp_rx,
            warp_pending: Vec::new(),
            warp_playing: Vec::new(),
            warp_failed: Vec::new(),
            warp_sources: Vec::new(),
            warp_renders: 0,
            warp_new_loops: true,
            takes: 0,
        }
    }
}

impl Controller {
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
        self.checkpoint(label, None);
        let tempo = self.settings.tempo;
        self.project.change_clip(id, |clip| change(clip, tempo));
        self.rebuild_graph();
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
        self.checkpoint("Move clip", None);
        if let Some((_, mut clip)) = self.project.remove_clip(id) {
            clip.set_start(start);
            self.project.insert_clip(to, clip);
        }
        self.rebuild_graph();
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
        self.checkpoint("Split clip", None);
        right.id = self.project.new_clip_id();
        let right_id = right.id;
        self.project.change_clip(id, |clip| *clip = left);
        self.project.insert_clip(track, right);
        self.rebuild_graph();
        Ok(right_id)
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
        self.checkpoint(label, None);
        clip.id = self.project.new_clip_id();
        clip.set_start(at);
        let id = clip.id;
        self.project.insert_clip(track, clip);
        self.rebuild_graph();
        Ok(id)
    }

    /// Remove a clip from the timeline.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip does not exist.
    pub fn delete_clip(&mut self, id: ClipId) -> Result<(), String> {
        self.clip_track(id)?;
        self.checkpoint("Delete clip", None);
        self.project.remove_clip(id);
        self.rebuild_graph();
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
