//! The timeline (Arrangement view): clip edits, undo and redo, warp, and the
//! arrangement recording (audio input and Session play).
//!
//! Positions are in ticks. The caller snaps them to its grid.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{SystemTime, UNIX_EPOCH};

use sounder_core::buffer::AudioBuffer;
use sounder_core::input::InputLink;
use sounder_engine::{BlockStatus, LaneStatus, MAX_RESAMPLE, ResampleSet, ResampleSource, TrackId};
use sounder_io::record::{AudioRecorder, QueueRecorder, RecordOutput, RecordingResult};
use sounder_model::automation::lane_or_insert;
use sounder_model::{
    AudioTimelineClip, AutomationOwner, AutomationPoint, ClipId, ClipSource, ClipTempo,
    MIN_CLIP_TICKS, MidiArrangementClip, Monitor, POINT_EPSILON, Project, SlotClip, TimelineClip,
    TimelineContent, WARP_TEMPO_RANGE,
};

use super::scenes::{keys_scene_map, scene_keys};
use super::warp_queue::{
    PLAYING, RenderKey, SLOT, TIMELINE, WarpDone, WarpJob, WarpQueue, WarpTarget,
};
use super::{ClipRef, Controller, NoticeKind};
use crate::importer::{ClipPlacement, ImportKind};

/// A render that a clip needs: the priority, the clip, its original audio,
/// the clip and the tempo of the render.
type WarpNeed = (
    u8,
    WarpTarget,
    Arc<AudioBuffer>,
    AudioTimelineClip,
    ClipTempo,
);

/// The number of block timings that the controller keeps (about 20 s of audio).
const MAX_TIMINGS: usize = 4_000;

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

/// A session clip that plays during the arrangement recording.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Capture {
    /// The slot (scene index).
    slot: usize,
    /// The launch position of the clip content in ticks. A legato launch
    /// keeps the launch position of the clip before it.
    since: f64,
    /// The position where the clip started to play, or where the recording started.
    start: f64,
}

impl Controller {
    // --- Undo and redo ---

    /// Record an undo step before an edit. Fast edits with the same `merge` key give one step.
    pub(super) fn checkpoint(&mut self, label: &str, merge: Option<&str>) {
        self.history.record(label, merge, &self.project);
        self.person_edit();
        // The edit after the checkpoint is a change for the unsaved mark,
        // also through a method of the model that does not count it. The
        // undo step keeps the revision before the edit.
        self.project.touch();
    }

    /// Put back the project before the last edit. Give the label of the edit.
    ///
    /// # Errors
    ///
    /// Gives a message if there is nothing to undo.
    pub fn undo(&mut self) -> Result<String, String> {
        let flags = self.track_flags();
        let scenes = scene_keys(&self.project);
        let transport = self.project.transport;
        let label = self
            .history
            .undo(&mut self.project)
            .ok_or("Nothing to undo.")?;
        self.restore_transport(transport);
        self.after_history_change(&flags, &scenes);
        Ok(label)
    }

    /// Do the last undone edit again. Give the label of the edit.
    ///
    /// # Errors
    ///
    /// Gives a message if there is nothing to redo.
    pub fn redo(&mut self) -> Result<String, String> {
        let flags = self.track_flags();
        let scenes = scene_keys(&self.project);
        let transport = self.project.transport;
        let label = self
            .history
            .redo(&mut self.project)
            .ok_or("Nothing to redo.")?;
        self.restore_transport(transport);
        self.after_history_change(&flags, &scenes);
        Ok(label)
    }

    /// The label of the edit that undo puts back, or `None`.
    pub fn undo_label(&self) -> Option<&str> {
        self.history.undo_label()
    }

    /// The label of the edit that redo does again, or `None`.
    pub fn redo_label(&self) -> Option<&str> {
        self.history.redo_label()
    }

    /// The arm and monitor settings of each track. Undo does not change them.
    fn track_flags(&self) -> Vec<(TrackId, bool, Monitor)> {
        self.project
            .tracks()
            .iter()
            .map(|t| (t.id, t.armed, t.monitor))
            .collect()
    }

    ///
    /// `scenes` are the scene row keys before the change: the clips that play
    /// and the playing scene mark keep their rows when the rows moved.
    fn after_history_change(&mut self, flags: &[(TrackId, bool, Monitor)], scenes: &[String]) {
        for &(id, armed, monitor) in flags {
            if let Some(track) = self.project.track_mut(id) {
                track.armed = armed;
                track.monitor = monitor;
            }
        }
        self.limit_scene_selection();
        let map = keys_scene_map(scenes, &scene_keys(&self.project));
        // With the same row count, only a full new order moves the rows. An
        // edit of a slot or a track changes the keys, not the rows.
        let same_count = map.len() == self.project.scenes().len();
        let same_rows = same_count
            && (map.iter().any(Option::is_none)
                || map.iter().enumerate().all(|(old, new)| *new == Some(old)));
        if same_rows {
            self.rebuild_graph();
        } else {
            self.rebuild_after_scene_change(map);
        }
        self.refresh_warp();
        self.sync_plugin_kits();
        // An undo can go back to the saved state: compare the text at once.
        self.forget_dirty_check();
    }

    /// Apply a change to the project and to all states of the undo history.
    ///
    /// Use this for changes that are not edits of the user: audio that an
    /// import gives for a new sample rate, or a warp render.
    pub(super) fn apply_everywhere(&mut self, mut change: impl FnMut(&mut Project)) {
        change(&mut self.project);
        for state in self.history.states_mut() {
            change(state);
        }
    }

    // --- Clip edits ---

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

    // --- Warp ---

    /// Turn warp on with the original tempo `bpm` of the audio, or off (`None`).
    ///
    /// With warp, the clip follows the project tempo. A stretch in a worker
    /// thread makes the audio for the tempo: until it is ready, the engine
    /// stretches the audio in real time. A clip that streams from disk always
    /// plays the real-time stretch. The changes of one clip within a short
    /// time (a drag of the BPM field) make one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip, or the tempo is not valid.
    pub fn set_warp(&mut self, id: ClipId, bpm: Option<f64>) -> Result<(), String> {
        let (_, clip) = self
            .project
            .clip(id)
            .ok_or_else(|| format!("Clip {id} is gone. Select another clip."))?;
        let TimelineContent::Audio(audio) = &clip.content else {
            return Err("Warp is for audio clips only.".into());
        };
        if let Some(bpm) = bpm
            && !WARP_TEMPO_RANGE.contains(&bpm)
        {
            return Err("The original tempo must be 20 to 999 BPM.".into());
        }
        // Only a change of the tempo merges with a drag: "Warp off" or "on" is its own step (D75).
        let merge = (audio.warp.is_some() && bpm.is_some()).then(|| format!("warp clip {id}"));
        self.clip_track(id)?;
        self.checkpoint("Warp", merge.as_deref());
        self.project.change_clip(id, |clip| {
            if let TimelineContent::Audio(audio) = &mut clip.content {
                audio.warp = bpm;
            }
        });
        self.refresh_warp();
        self.rebuild_graph();
        Ok(())
    }

    /// Turn warp on with the original tempo of the audio (see
    /// [`crate::sample_info::warp_tempo`]): the tempo in the file name, a
    /// clear beat, else the length rule. A notice tells the tempo and how
    /// Sounder found it. Give the tempo.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip.
    pub fn turn_warp_on(&mut self, id: ClipId) -> Result<f64, String> {
        let (_, clip) = self
            .project
            .clip(id)
            .ok_or_else(|| format!("Clip {id} is gone. Select another clip."))?;
        let TimelineContent::Audio(audio) = &clip.content else {
            return Err("Warp is for audio clips only.".into());
        };
        let name = clip
            .file
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or(&clip.name);
        let found = clip_warp_tempo(name, audio, self.settings.tempo);
        self.set_warp(id, Some(found.bpm()))?;
        self.notice(NoticeKind::Info, found.message());
        Ok(found.bpm())
    }

    /// Turn warp of the audio clips `ids` on (with the tempo of each audio,
    /// see [`Controller::turn_warp_on`]) or off. One undo step and one notice
    /// for all clips. MIDI clips stay as they are.
    ///
    /// # Errors
    ///
    /// Gives a message if no clip of `ids` is an audio clip.
    pub fn set_clips_warp(&mut self, ids: &[ClipId], on: bool) -> Result<(), String> {
        let tempo = self.settings.tempo;
        let changes: Vec<(ClipId, Option<f64>)> = ids
            .iter()
            .filter_map(|&id| {
                let (_, clip) = self.project.clip(id)?;
                let TimelineContent::Audio(audio) = &clip.content else {
                    return None;
                };
                let name = (clip.file.as_ref())
                    .and_then(|path| path.file_name())
                    .and_then(|name| name.to_str())
                    .unwrap_or(&clip.name);
                let bpm = on.then(|| clip_warp_tempo(name, audio, tempo).bpm());
                Some((id, bpm))
            })
            .collect();
        if changes.is_empty() {
            return Err("Select an audio clip: warp is for audio clips only.".into());
        }
        self.checkpoint(if on { "Warp on" } else { "Warp off" }, None);
        for &(id, bpm) in &changes {
            self.project.change_clip(id, |clip| {
                if let TimelineContent::Audio(audio) = &mut clip.content {
                    audio.warp = bpm;
                }
            });
        }
        let count = changes.len();
        let text = match (on, count) {
            (true, 1) => "Warp on: the clip follows the project tempo.".to_owned(),
            (true, _) => format!("Warp on for {count} clips: they follow the project tempo."),
            (false, 1) => "Warp off: the clip plays at its own speed.".to_owned(),
            (false, _) => format!("Warp off for {count} clips: they play at their own speed."),
        };
        self.notice(NoticeKind::Info, text);
        self.refresh_warp();
        self.rebuild_graph();
        Ok(())
    }

    /// Give the audio clip of a slot.
    fn slot_audio(&self, track: TrackId, scene: usize) -> Result<&AudioTimelineClip, String> {
        let slot = self
            .project
            .slot(track, scene)
            .ok_or_else(|| format!("Slot {} of track {track} is empty.", scene + 1))?;
        slot.clip
            .audio()
            .ok_or_else(|| "Warp is for audio clips only.".to_owned())
    }

    /// Change the audio clip of a slot with an undo step, then start the
    /// renders and send the new render graph.
    fn edit_slot_audio(
        &mut self,
        track: TrackId,
        scene: usize,
        label: &str,
        merge: Option<&str>,
        change: impl FnOnce(&mut AudioTimelineClip),
    ) -> Result<(), String> {
        self.slot_audio(track, scene)?;
        self.checkpoint(label, merge);
        if let Some(slot) = self.project.slot_mut(track, scene)
            && let SlotClip::Audio(audio) = &mut slot.clip
        {
            // The render stays until a new one comes: `render_key` tells if
            // the change needs one (D79).
            change(audio);
        }
        self.refresh_warp();
        self.rebuild_graph();
        Ok(())
    }

    /// Check that the audio clip of a slot is in memory: transpose and
    /// reverse need a render, and a clip that streams from disk has none (D78).
    fn slot_in_memory(&self, track: TrackId, scene: usize) -> Result<(), String> {
        match self.slot_audio(track, scene)?.clip.source {
            ClipSource::Memory(_) => Ok(()),
            ClipSource::Stream(_) => {
                Err("This edit needs a clip in memory, not a streamed clip.".into())
            }
        }
    }

    /// Set the original tempo of the audio clip of a slot in BPM, or turn
    /// warp off (`None`). One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot has no audio clip in memory, or the tempo is not valid.
    pub fn set_slot_warp(
        &mut self,
        track: TrackId,
        scene: usize,
        bpm: Option<f64>,
    ) -> Result<(), String> {
        let old = self.slot_audio(track, scene)?.warp;
        if let Some(bpm) = bpm
            && !WARP_TEMPO_RANGE.contains(&bpm)
        {
            return Err("The original tempo must be 20 to 999 BPM.".into());
        }
        let merge = (old.is_some() && bpm.is_some()).then(|| format!("warp slot {track} {scene}"));
        self.edit_slot_audio(track, scene, "Warp", merge.as_deref(), |audio| {
            audio.warp = bpm
        })
    }

    /// Turn warp on for the audio clip of a slot with the original tempo of
    /// the audio (see [`Controller::turn_warp_on`]). Give the tempo.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot has no audio clip.
    pub fn turn_slot_warp_on(&mut self, track: TrackId, scene: usize) -> Result<f64, String> {
        let audio = self.slot_audio(track, scene)?;
        let slot = self.project.slot(track, scene);
        let name = slot
            .and_then(|s| s.file.as_ref())
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .or(slot.map(|s| s.name.as_str()))
            .unwrap_or_default();
        let found = clip_warp_tempo(name, audio, self.settings.tempo);
        self.set_slot_warp(track, scene, Some(found.bpm()))?;
        self.notice(NoticeKind::Info, found.message());
        Ok(found.bpm())
    }

    /// Set the warp mode of the audio clip of a slot. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot has no audio clip.
    pub fn set_slot_warp_mode(
        &mut self,
        track: TrackId,
        scene: usize,
        mode: sounder_core::warp::WarpMode,
    ) -> Result<(), String> {
        self.edit_slot_audio(track, scene, "Warp mode", None, |audio| {
            audio.warp_mode = mode
        })
    }

    /// Set the transpose of the audio clip of a slot in semitones. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot has no audio clip.
    pub fn set_slot_transpose(
        &mut self,
        track: TrackId,
        scene: usize,
        semitones: f32,
    ) -> Result<(), String> {
        self.slot_in_memory(track, scene)?;
        let semitones = semitones
            .round()
            .clamp(-super::edits::MAX_TRANSPOSE, super::edits::MAX_TRANSPOSE);
        self.edit_slot_audio(track, scene, "Clip transpose", None, |audio| {
            audio.transpose = semitones
        })
    }

    /// Play the audio clip of a slot backwards (`true`) or forwards. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot has no audio clip.
    pub fn set_slot_reverse(
        &mut self,
        track: TrackId,
        scene: usize,
        on: bool,
    ) -> Result<(), String> {
        self.slot_in_memory(track, scene)?;
        self.edit_slot_audio(track, scene, "Clip reverse", None, |audio| {
            audio.clip.params.reverse = on
        })
    }

    /// Set the fades of the audio clip of a slot in milliseconds. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot has no audio clip.
    pub fn set_slot_fades(
        &mut self,
        track: TrackId,
        scene: usize,
        fade_in_ms: f32,
        fade_out_ms: f32,
    ) -> Result<(), String> {
        let rate = self.slot_audio(track, scene)?.clip.sample_rate as f32;
        let frames =
            |ms: f32| (ms.clamp(0.0, super::edits::MAX_FADE_MS) / 1_000.0 * rate).round() as u32;
        let (fade_in, fade_out) = (frames(fade_in_ms), frames(fade_out_ms));
        self.edit_slot_audio(track, scene, "Clip fades", None, |audio| {
            audio.clip.params.fade_in = fade_in;
            audio.clip.params.fade_out = fade_out;
        })
    }

    /// Turn warp on so that the content of an audio clip is `bars` bars long
    /// at the time signature of the project. Give the original tempo.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not an audio clip, or the tempo for
    /// `bars` is outside 20 to 999 BPM.
    pub fn set_warp_bars(&mut self, clip: ClipRef, bars: f64) -> Result<f64, String> {
        if !(bars.is_finite() && bars > 0.0) {
            return Err("Give the length in bars as a number above 0.".into());
        }
        let audio = match clip {
            ClipRef::Timeline(id) => match self.project.clip(id).map(|(_, c)| &c.content) {
                Some(TimelineContent::Audio(audio)) => audio,
                Some(_) => return Err("Warp is for audio clips only.".into()),
                None => return Err(format!("Clip {id} is gone. Select another clip.")),
            },
            ClipRef::Slot(track, scene) => self.slot_audio(track, scene)?,
        };
        let p = &audio.clip.params;
        let seconds = p.source_end.saturating_sub(p.source_start) as f64
            / f64::from(audio.clip.sample_rate.max(1));
        let signature = self.settings.time_signature;
        let quarters = f64::from(signature.ticks_per_bar())
            / f64::from(sounder_core::time::TICKS_PER_QUARTER)
            * bars;
        // The exact tempo: a loop must not drift. The answer is for people.
        let bpm = quarters * 60.0 / seconds.max(1e-3);
        if !WARP_TEMPO_RANGE.contains(&bpm) {
            return Err(format!(
                "{bars} bars give {bpm:.1} BPM. The original tempo must be 20 to 999 BPM."
            ));
        }
        match clip {
            ClipRef::Timeline(id) => self.set_warp(id, Some(bpm))?,
            ClipRef::Slot(track, scene) => self.set_slot_warp(track, scene, Some(bpm))?,
        }
        Ok((bpm * 100.0).round() / 100.0)
    }

    /// Turn warp on or off for the loops of later imports. See
    /// [`crate::sample_info::loop_tempo`].
    pub fn set_warp_new_loops(&mut self, on: bool) {
        self.timeline.warp_new_loops = on;
    }

    /// Give the warp of a new clip from the file `name`: the loop
    /// tempo and the warp mode, or `None` for a one-shot or with the setting
    /// "Warp new loops" off. A clip that streams from disk gets the real-time
    /// stretch of the engine.
    pub(super) fn new_loop_warp(
        &self,
        name: &str,
        loop_tempo: Option<f64>,
    ) -> Option<(f64, sounder_core::warp::WarpMode)> {
        let tempo = loop_tempo.filter(|bpm| WARP_TEMPO_RANGE.contains(bpm))?;
        self.timeline
            .warp_new_loops
            .then(|| (tempo, crate::sample_info::loop_warp_mode(name)))
    }

    /// Give the renders that the clips need now, with their priority: the
    /// clips at the play position and the playing slots first, then the
    /// other timeline clips, then the other slots.
    fn warp_jobs(&self) -> Vec<WarpNeed> {
        // A warped timeline clip follows the tempo map over its length. A
        // slot clip has no place on the timeline: it renders for the tempo now.
        let timeline = self.tempo_timeline(48_000.0);
        let slot_tempo = ClipTempo::constant(self.play_tempo());
        let position = self.settings.position;
        let mut jobs = Vec::new();
        let mut add = |priority, target, audio: &AudioTimelineClip, tempo: ClipTempo| {
            if let ClipSource::Memory(buffer) = &audio.clip.source
                && audio.needs_render()
                && !audio.is_rendered(&tempo)
                && buffer.frames() > 0
            {
                jobs.push((priority, target, Arc::clone(buffer), audio.clone(), tempo));
            }
        };
        for track in self.project.tracks() {
            let lane = self.session.get(&track.id);
            for clip in &track.clips {
                if let TimelineContent::Audio(audio) = &clip.content {
                    let tempo = audio.clip_tempo(&timeline, clip.start());
                    let playing = lane.is_none_or(|lane| lane.arrangement)
                        && (clip.start()..clip.end(self.settings.tempo)).contains(&position);
                    let priority = if playing { PLAYING } else { TIMELINE };
                    add(priority, WarpTarget::Clip(clip.id), audio, tempo);
                }
            }
            for (scene, slot) in track.slots.iter().enumerate() {
                if let Some(audio) = slot.as_ref().and_then(|s| s.clip.audio()) {
                    let playing = lane.is_some_and(|lane| {
                        lane.playing == Some(scene)
                            || lane.queued == Some(sounder_engine::Queued::Launch(scene))
                    });
                    let priority = if playing { PLAYING } else { SLOT };
                    let target = WarpTarget::Slot(track.id, scene);
                    add(priority, target, audio, slot_tempo.clone());
                }
            }
        }
        for (track, index, audio) in self.sample_warp_jobs() {
            add(
                SLOT,
                WarpTarget::Sample(track, index),
                &audio,
                slot_tempo.clone(),
            );
        }
        jobs
    }

    /// Start the render of each clip with warp or a transpose that has no
    /// audio for its settings and the current tempo: the timeline clips and
    /// the audio clips of the session slots.
    pub(super) fn refresh_warp(&mut self) {
        let jobs = self.warp_jobs();
        // A waiting job of a clip that needs no render now is stale: the clip
        // is gone, has no warp, or has its render.
        let needed: Vec<WarpTarget> = jobs.iter().map(|job| job.1).collect();
        self.timeline.warp_playing = jobs
            .iter()
            .filter(|job| job.0 == PLAYING)
            .map(|job| job.1)
            .collect();
        let stale = self
            .timeline
            .warp_queue
            .cancel(|target| needed.contains(&target));
        self.timeline
            .warp_pending
            .retain(|key| !stale.contains(key));
        // Clips with the same audio, settings and tempo share one render: a
        // big project has the same loop in many slots.
        let mut started = Vec::new();
        for (priority, target, original, audio, tempo) in jobs {
            let key = (target, tempo.key(), audio.render_key_for(&tempo));
            if self.timeline.warp_failed.contains(&key) {
                continue;
            }
            if self.timeline.warp_pending.contains(&key) {
                // A clip that starts to play moves its waiting render to the front.
                self.timeline.warp_queue.set_priority(priority, target);
                continue;
            }
            let render = (Arc::as_ptr(&original) as usize, key.1, key.2);
            let other = |k: &RenderKey| k.0 != target && k.1 == render.1 && k.2 == render.2;
            if started.contains(&render)
                || (self.timeline.warp_pending.iter().any(other)
                    && self.timeline.warp_sources.contains(&render))
            {
                continue;
            }
            started.push(render);
            self.timeline.warp_sources.push(render);
            self.timeline.warp_pending.push(key);
            let job = WarpJob {
                key,
                original,
                audio,
                tempo,
            };
            if let Some(old) = self.timeline.warp_queue.push(priority, job) {
                // The newer job replaced a job that did not start.
                self.timeline.warp_pending.retain(|k| *k != old);
            }
        }
    }

    /// Tell if the last warp render of a clip failed and no new render waits
    /// or runs for it. The clip then plays the real-time stretch (D77).
    pub fn render_failed(&self, clip: ClipRef) -> bool {
        let target = match clip {
            ClipRef::Timeline(id) => WarpTarget::Clip(id),
            ClipRef::Slot(track, scene) => WarpTarget::Slot(track, scene),
        };
        let pending = self.timeline.warp_pending.iter().any(|k| k.0 == target);
        !pending && self.timeline.warp_failed.iter().any(|k| k.0 == target)
    }

    /// Tell if the last warp render of sampler sample `index` of a track failed
    /// and no new render waits or runs for it (D77).
    pub fn sample_render_failed(&self, track: TrackId, index: usize) -> bool {
        let target = WarpTarget::Sample(track, index);
        let pending = self.timeline.warp_pending.iter().any(|k| k.0 == target);
        !pending && self.timeline.warp_failed.iter().any(|k| k.0 == target)
    }

    /// The number of the warp renders that wait or run.
    pub fn warp_renders_pending(&self) -> usize {
        self.timeline.warp_pending.len()
    }

    /// The number of the warp renders that wait or run for clips that play now.
    pub fn warp_renders_playing(&self) -> usize {
        self.timeline
            .warp_pending
            .iter()
            .filter(|key| self.timeline.warp_playing.contains(&key.0))
            .count()
    }

    /// Use the finished warp renders.
    pub(super) fn handle_warp_results(&mut self) {
        let mut changed = false;
        while let Ok(done) = self.timeline.warp_rx.try_recv() {
            self.timeline.warp_renders += 1;
            let WarpDone {
                key,
                original,
                stretched,
            } = done;
            let target = key.0;
            self.timeline.warp_pending.retain(|pending| *pending != key);
            let Some(stretched) = stretched else {
                let source = Arc::as_ptr(&original) as usize;
                self.timeline
                    .warp_sources
                    .retain(|render| render.0 != source || render.2 != key.2);
                // The clip plays the real-time stretch. One notice for each render.
                self.timeline.warp_failed.push(key);
                self.notice(
                    NoticeKind::Error,
                    "A warp render failed. The clip plays with the real-time stretch. \
                     Change the warp of the clip to try again."
                        .into(),
                );
                continue;
            };
            if let WarpTarget::Sample(track, index) = target {
                changed |= self.take_sample_render(track, index, &original, &stretched);
                continue;
            }
            let source = Arc::as_ptr(&original) as usize;
            let original = ClipSource::Memory(original);
            let timeline = self.tempo_timeline(48_000.0);
            let slot_tempo = ClipTempo::constant(self.play_tempo());
            // A render for an old tempo or old settings is not used: a newer render comes.
            let fits = |audio: &AudioTimelineClip, tempo: &ClipTempo| {
                audio.render_key_for(&stretched.tempo) == stretched.key
                    && (audio.warp.is_none() || stretched.tempo == *tempo)
                    && audio.clip.source.same_data(&original)
            };
            // The render goes to each clip and slot that it fits: clips with the
            // same audio, settings and tempo share it (their jobs did not start).
            self.timeline
                .warp_sources
                .retain(|render| render.0 != source || render.2 != stretched.key);
            let mut targets = Vec::new();
            for track in self.project.tracks() {
                for clip in &track.clips {
                    if let TimelineContent::Audio(audio) = &clip.content
                        && (WarpTarget::Clip(clip.id) == target
                            || fits(audio, &audio.clip_tempo(&timeline, clip.start())))
                    {
                        targets.push(WarpTarget::Clip(clip.id));
                    }
                }
                for (scene, slot) in track.slots.iter().enumerate() {
                    if let Some(audio) = slot.as_ref().and_then(|s| s.clip.audio())
                        && (WarpTarget::Slot(track.id, scene) == target || fits(audio, &slot_tempo))
                    {
                        targets.push(WarpTarget::Slot(track.id, scene));
                    }
                }
            }
            self.apply_everywhere(|project| {
                for &target in &targets {
                    match target {
                        WarpTarget::Clip(clip) => {
                            project.change_clip(clip, |clip| {
                                let start = clip.start();
                                if let TimelineContent::Audio(audio) = &mut clip.content
                                    && fits(audio, &audio.clip_tempo(&timeline, start))
                                {
                                    audio.stretched = Some(stretched.clone());
                                    changed = true;
                                }
                            });
                        }
                        WarpTarget::Slot(track, scene) => {
                            if let Some(slot) = project.slot_mut(track, scene)
                                && let SlotClip::Audio(audio) = &mut slot.clip
                                && fits(audio, &slot_tempo)
                            {
                                audio.stretched = Some(stretched.clone());
                                changed = true;
                            }
                        }
                        WarpTarget::Sample(..) => {}
                    }
                }
            });
        }
        if changed {
            self.rebuild_graph();
        }
    }

    // --- Arrangement recording ---

    /// Give the project tempo over an audio clip that starts at `start`
    /// (ticks). A warped clip renders for it.
    pub fn clip_tempo(&self, audio: &AudioTimelineClip, start: f64) -> ClipTempo {
        audio.clip_tempo(&self.tempo_timeline(48_000.0), start)
    }

    /// Set the folder for new audio recordings.
    pub fn set_record_dir(&mut self, dir: PathBuf) {
        self.timeline.record_dir = dir;
    }

    /// Set the input device for recordings by its ID, or the default input device (`None`).
    pub fn set_input_device(&mut self, id: Option<String>) {
        self.timeline.input_device = id;
    }

    /// Tell if the arrangement recording runs.
    pub fn is_arrangement_recording(&self) -> bool {
        self.timeline.recording
    }

    /// Tell if an audio track plays the input device now: it monitors
    /// ("In", or "Auto" and armed) and takes the input device channels.
    fn monitors_input(&self) -> bool {
        self.project.tracks().iter().any(|t| {
            !t.is_midi()
                && !t.routing.group
                && !t.routing.resample
                && t.routing.audio_input.is_none()
                && t.monitor.plays(t.armed)
        })
    }

    /// Start or stop the input stream for the monitoring of audio tracks.
    ///
    /// The stream runs while an audio track monitors the input and no
    /// recording runs (the recorder feeds the monitoring itself). A new
    /// engine (after an output restart) gets a new stream.
    pub(super) fn update_input_monitoring(&mut self) {
        let link = self.input_link();
        let wanted = self.monitors_input() && self.timeline.recorder.is_none();
        let current = self
            .timeline
            .monitor
            .as_ref()
            .is_some_and(|(_, used)| link.as_ref().is_some_and(|l| Arc::ptr_eq(l, used)));
        if !wanted {
            self.timeline.monitor = None;
            self.timeline.monitor_failed = false;
            return;
        }
        if current || self.timeline.monitor_failed {
            return;
        }
        self.timeline.monitor = None;
        let Some(link) = link else {
            return;
        };
        match AudioRecorder::start(
            self.timeline.input_device.as_deref(),
            &[],
            self.midi.clock().origin(),
            Some(Arc::clone(&link)),
        ) {
            Ok(stream) => self.timeline.monitor = Some((stream, link)),
            Err(error) => {
                self.timeline.monitor_failed = true;
                self.notice(
                    NoticeKind::Error,
                    format!("Cannot start the audio input for the monitoring: {error}."),
                );
            }
        }
    }

    /// Start or stop the arrangement recording.
    ///
    /// The recording puts three things on the timeline:
    ///
    /// - The audio input, on each armed audio track.
    /// - The MIDI input, on each armed MIDI track (see [`super::midi_record`]).
    ///   With no armed track: on the keys track (see [`super::keys`]).
    /// - The session clips that play, as timeline clips on their tracks.
    ///
    /// A start with the transport stopped starts the transport. A transport
    /// stop ends the recording.
    ///
    /// # Errors
    ///
    /// Gives a message if the audio output does not run or the input device cannot start.
    pub fn set_arrangement_record(&mut self, on: bool) -> Result<(), String> {
        if on == self.timeline.recording {
            return Ok(());
        }
        if !on {
            self.end_arrangement_recording();
            return Ok(());
        }
        self.sample_rate()
            .ok_or("The audio output does not run. Try again later.")?;
        let tracks: Vec<TrackId> = self
            .project
            .tracks()
            .iter()
            .filter(|t| {
                t.armed
                    && !t.is_midi()
                    && !t.routing.group
                    && !t.routing.resample
                    && t.routing.audio_input.is_none()
            })
            .map(|t| t.id)
            .collect();
        self.start_resample()?;
        if !tracks.is_empty() {
            self.timeline.takes += 1;
            let take = self.timeline.takes;
            let outputs: Vec<RecordOutput> = tracks
                .iter()
                .filter_map(|&id| self.project.track(id))
                .map(|track| RecordOutput {
                    path: self.timeline.record_dir.join(take_name(take, &track.name)),
                    channels: track.routing.external.channels(),
                })
                .collect();
            // The recorder feeds the monitoring too: one stream for each device.
            self.timeline.monitor = None;
            let recorder = AudioRecorder::start(
                self.timeline.input_device.as_deref(),
                &outputs,
                self.midi.clock().origin(),
                self.input_link(),
            )
            .map_err(|error| format!("Cannot start the audio input: {error}."))?;
            self.notice(
                NoticeKind::Info,
                format!(
                    "Recording {} tracks from {} into {}.",
                    outputs.len(),
                    recorder.device_name(),
                    self.timeline.record_dir.display()
                ),
            );
            self.timeline.recorder = Some(recorder);
        }
        self.timeline.record_tracks = tracks;
        self.start_capture();
        self.start_keys_take();
        let mut midi = self.project.tracks().iter().filter(|t| t.is_midi());
        if midi.any(|t| self.track_records(t.id)) {
            self.start_midi_take();
        }
        if !self.settings.playing {
            self.send(sounder_engine::Command::CountIn(self.timeline.count_in));
        }
        Ok(())
    }

    /// Start the capture of the session clips: the clips that play now, from
    /// the position of the transport.
    pub(super) fn start_capture(&mut self) {
        self.timeline.recording = true;
        self.timeline.capture.clear();
        // From now on the song position is the position of the transport.
        self.send(sounder_engine::Command::SetArrangementRecord(true));
        self.tell_other_tempo();
        let position = self.play_position();
        let playing: Vec<(TrackId, Capture)> = self
            .session
            .iter()
            .filter_map(|(track, lane)| {
                let slot = lane.playing?;
                let start = position.max(lane.since);
                Some((
                    *track,
                    Capture {
                        slot,
                        since: lane.since,
                        start,
                    },
                ))
            })
            .collect();
        self.timeline.capture.extend(playing);
        self.timeline.record_start = position;
    }

    /// Tell the user that the recording of the grid will play with another
    /// tempo: the line that plays has its own one, and the song keeps its tempo.
    fn tell_other_tempo(&mut self) {
        let (grid, song) = (self.play_tempo(), self.settings.tempo);
        if self.is_grid_playing() && grid != song {
            self.notice(
                NoticeKind::Info,
                format!(
                    "The line plays at {grid} BPM and the song at {song} BPM. The recording \
                     plays at the tempo of the song."
                ),
            );
        }
    }

    /// Set the count-in in bars before a recording from stop: 0, 1, 2 or 4.
    pub fn set_count_in(&mut self, bars: u32) {
        self.timeline.count_in = bars.min(4);
    }

    /// The count-in in bars before a recording from stop.
    pub fn count_in(&self) -> u32 {
        self.timeline.count_in
    }

    /// Turn punch in and punch out on or off. With punch in, a recording keeps
    /// only the audio after the loop start, with punch out only the audio
    /// before the loop end.
    pub fn set_punch(&mut self, punch_in: bool, punch_out: bool) {
        self.timeline.punch_in = punch_in;
        self.timeline.punch_out = punch_out;
    }

    /// The punch in and punch out settings.
    pub fn punch(&self) -> (bool, bool) {
        (self.timeline.punch_in, self.timeline.punch_out)
    }

    /// Keep the timing of a block, for the placement of audio recordings.
    pub(super) fn keep_timing(&mut self, block: BlockStatus) {
        let timings = &mut self.timeline.timings;
        if timings.len() >= MAX_TIMINGS {
            timings.pop_front();
        }
        timings.push_back(block);
    }

    /// Follow the session state of a track during the arrangement recording:
    /// a session clip that ends becomes a timeline clip.
    pub(super) fn capture_session(&mut self, track: TrackId, lane: &LaneStatus) {
        if !self.timeline.recording {
            return;
        }
        let open = self.timeline.capture.get(&track).copied();
        let same = open.is_some_and(|c| lane.playing == Some(c.slot) && lane.since == c.since);
        if same {
            return;
        }
        if let Some(capture) = open {
            self.timeline.capture.remove(&track);
            self.capture_clip(track, capture, lane.changed_at);
        }
        if let Some(slot) = lane.playing {
            let capture = Capture {
                slot,
                since: lane.since,
                start: lane.changed_at,
            };
            self.timeline.capture.insert(track, capture);
        }
    }

    /// Move the slot indices of the open session captures after a change of
    /// the scene rows (see [`super::scenes::scene_map`]). The capture of a
    /// removed scene goes away: its clip is not in the project any more.
    pub(super) fn remap_capture(&mut self, map: &[Option<usize>]) {
        self.timeline.capture.retain(
            |_, capture| match map.get(capture.slot).copied().flatten() {
                Some(slot) => {
                    capture.slot = slot;
                    true
                }
                None => false,
            },
        );
    }

    /// End the arrangement recording: the open session clips become timeline
    /// clips, and the recorded audio goes to the armed tracks.
    pub(super) fn end_arrangement_recording(&mut self) {
        if !self.timeline.recording {
            return;
        }
        self.timeline.recording = false;
        self.send(sounder_engine::Command::SetArrangementRecord(false));
        let end = self.settings.position;
        let open: Vec<(TrackId, Capture)> = self.timeline.capture.drain().collect();
        for (track, capture) in open {
            self.capture_clip(track, capture, end);
        }
        self.end_midi_take(end);
        self.end_keys_take();
        self.end_resample();
        let Some(recorder) = self.timeline.recorder.take() else {
            return;
        };
        match recorder.finish() {
            Ok(result) => self.place_recording(result),
            Err(error) => self.notice(
                NoticeKind::Error,
                format!("Cannot write the recording: {error}."),
            ),
        }
    }

    /// Cancel the arrangement recording in its count-in: it makes no clip and
    /// leaves no audio file.
    pub(super) fn cancel_arrangement_recording(&mut self) {
        if !std::mem::take(&mut self.timeline.recording) {
            return;
        }
        self.send(sounder_engine::Command::SetArrangementRecord(false));
        self.timeline.capture.clear();
        self.timeline.record_tracks.clear();
        self.cancel_midi_take();
        self.end_keys_take();
        let mut results = Vec::new();
        if let Some(recorder) = self.timeline.recorder.take() {
            results.push(recorder.finish());
        }
        if let Some((recorder, _)) = self.timeline.resample.take() {
            self.send(sounder_engine::Command::Resample(ResampleSet::default()));
            let (result, consumer) = recorder.finish();
            if let (Some(consumer), Some(audio)) = (consumer, self.audio.as_mut()) {
                audio.engine.put_resample(consumer);
            }
            results.push(result);
        }
        for path in results.into_iter().flatten().flat_map(|r| r.paths) {
            if let Err(error) = std::fs::remove_file(&path) {
                tracing::warn!(%error, "Cannot remove the count-in audio {}", path.display());
            }
        }
    }

    /// Start the resample recording of the armed audio tracks with an input
    /// from another track or from the master, if there are some.
    ///
    /// # Errors
    ///
    /// Gives a message for more than [`MAX_RESAMPLE`] tracks, or if a file cannot be made.
    fn start_resample(&mut self) -> Result<(), String> {
        let sources: Vec<(TrackId, ResampleSource)> = self
            .project
            .tracks()
            .iter()
            .filter(|t| t.armed && !t.is_midi() && !t.routing.group)
            .filter_map(|t| {
                let source = if t.routing.resample {
                    ResampleSource::Master
                } else {
                    let input = t.routing.audio_input?;
                    ResampleSource::Track(input.track, input.tap)
                };
                Some((t.id, source))
            })
            .collect();
        if sources.is_empty() {
            return Ok(());
        }
        let kinds: Vec<ResampleSource> = sources.iter().map(|&(_, s)| s).collect();
        let set = ResampleSet::new(&kinds).ok_or_else(|| {
            format!("At most {MAX_RESAMPLE} tracks can record an input from other tracks.")
        })?;
        let rate = self.sample_rate().ok_or("The audio output does not run.")?;
        let consumer = self
            .audio
            .as_mut()
            .and_then(|audio| audio.engine.take_resample())
            .ok_or("A resample recording runs already.")?;
        self.timeline.takes += 1;
        let take = self.timeline.takes;
        let outputs: Vec<RecordOutput> = sources
            .iter()
            .enumerate()
            .filter_map(|(index, &(id, _))| {
                let track = self.project.track(id)?;
                Some(RecordOutput {
                    path: self.timeline.record_dir.join(take_name(take, &track.name)),
                    channels: index * 2..index * 2 + 2,
                })
            })
            .collect();
        let channels = (sources.len() * 2) as u16;
        let recorder = QueueRecorder::start(consumer, channels, rate, &outputs)
            .map_err(|error| format!("Cannot start the resample recording: {error}."))?;
        self.timeline.resample_start = None;
        self.timeline.resample = Some((recorder, sources.iter().map(|&(id, _)| id).collect()));
        self.send(sounder_engine::Command::Resample(set));
        Ok(())
    }

    /// End the resample recording and put its files on the timeline.
    fn end_resample(&mut self) {
        let Some((recorder, tracks)) = self.timeline.resample.take() else {
            return;
        };
        self.send(sounder_engine::Command::Resample(ResampleSet::default()));
        let (result, consumer) = recorder.finish();
        if let (Some(consumer), Some(audio)) = (consumer, self.audio.as_mut()) {
            audio.engine.put_resample(consumer);
        }
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                self.notice(
                    NoticeKind::Error,
                    format!("Cannot write the resample recording: {error}."),
                );
                return;
            }
        };
        let (Some(tick), Some(rate)) = (self.timeline.resample_start.take(), self.sample_rate())
        else {
            self.notice(
                NoticeKind::Error,
                "The resample recording has no audio.".into(),
            );
            return;
        };
        if result.frames == 0 {
            self.notice(
                NoticeKind::Error,
                "The resample recording has no audio.".into(),
            );
            return;
        }
        let spt = self.timeline_spt();
        let settings = &self.settings;
        let placements = take_placements(
            Take {
                tick,
                length: result.frames as f64 / spt,
                record_start: self.timeline.record_start,
            },
            (settings.loop_range.start(), settings.loop_range.end()),
            settings.loop_enabled,
            (self.timeline.punch_in, self.timeline.punch_out),
            spt / f64::from(rate),
        );
        for (track, path) in tracks.into_iter().zip(result.paths) {
            let kind = ImportKind::Place {
                track,
                placements: placements.clone(),
                replace: true,
                takes: true,
            };
            self.importer.start(path, kind, rate);
        }
    }

    /// Put the clip of a slot on the timeline from the start of `capture` to `end` ticks.
    ///
    /// The content keeps its launch position: a clip that started in the middle
    /// of its content (legato, or a recording that started during the clip)
    /// starts there on the timeline too.
    fn capture_clip(&mut self, track: TrackId, capture: Capture, end: f64) {
        let tempo = self.settings.tempo;
        let Capture { slot, since, start } = capture;
        if end - start < MIN_CLIP_TICKS {
            return;
        }
        let Some(model) = self.project.slot(track, slot).cloned() else {
            return;
        };
        let content = match &model.clip {
            SlotClip::Audio(clip) => {
                // The arrangement clip keeps the warp settings of the slot.
                let mut audio = AudioTimelineClip {
                    stretched: None,
                    ..clip.clone()
                };
                audio.clip.params.start = since;
                if audio.clip.params.looped {
                    audio.clip.params.loop_length = end - since;
                }
                TimelineContent::Audio(audio)
            }
            SlotClip::Midi(clip) => TimelineContent::Midi(MidiArrangementClip {
                clip: Arc::clone(clip),
                start: since,
                length: end - since,
                offset: 0.0,
            }),
        };
        self.checkpoint("Record session", None);
        let map = self.tempo_timeline_48k();
        self.project.clear_range(track, start, end, &map);
        if let Some(id) =
            self.project
                .add_clip(track, model.name.clone(), model.file.clone(), content)
        {
            // A one-shot clip that is shorter than the range keeps its own length.
            self.project.change_clip(id, |clip| {
                if clip.end(tempo) > end {
                    clip.trim_end(end, tempo);
                }
                if start > since {
                    clip.trim_start(start, tempo);
                }
            });
        }
        self.capture_envelopes(track, &model, since, (start, end));
        self.rebuild_graph();
    }

    /// Copy session clips to the arrangement at the tick `at`, one pass each,
    /// in one undo step. The clips replace the timeline clips in their range.
    /// Give the IDs of the new timeline clips.
    ///
    /// # Errors
    ///
    /// Gives a message if no slot of `slots` has a clip.
    pub fn copy_slots_to_arrangement(
        &mut self,
        slots: &[(TrackId, usize)],
        at: f64,
    ) -> Result<Vec<ClipId>, String> {
        let models: Vec<(TrackId, sounder_model::SlotModel)> = slots
            .iter()
            .filter_map(|&(track, scene)| Some((track, self.project.slot(track, scene)?.clone())))
            .collect();
        if models.is_empty() {
            return Err("The slot is empty. Select a slot with a clip.".into());
        }
        self.checkpoint("Copy to the arrangement", None);
        let ids = models
            .into_iter()
            .filter_map(|(track, model)| self.place_slot_clip(track, &model, at))
            .collect();
        self.rebuild_graph();
        Ok(ids)
    }

    /// Copy the clip of the slot `(from, scene)` to the timeline of `track`
    /// at the tick `at`, one pass, in one undo step. The track can be another
    /// track of the same kind. The clip replaces the timeline clips in its
    /// range. Give the ID of the new timeline clip.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot is empty or the clip does not fit the track.
    pub fn copy_slot_to_track(
        &mut self,
        (from, scene): (TrackId, usize),
        track: TrackId,
        at: f64,
    ) -> Result<ClipId, String> {
        let model = self
            .project
            .slot(from, scene)
            .cloned()
            .ok_or("The slot is empty. Drag a slot with a clip.")?;
        let model = self.fitted_slot(model, track)?;
        self.checkpoint("Copy to the arrangement", None);
        let id = self.place_slot_clip(track, &model, at);
        self.rebuild_graph();
        id.ok_or_else(|| format!("Track {track} is gone. Select another track."))
    }

    /// Put the clip of a session slot on the timeline of `track` at the
    /// tick `at` (one pass) with its clip envelopes, without an undo step.
    /// The clip replaces the timeline clips in its range.
    fn place_slot_clip(
        &mut self,
        track: TrackId,
        model: &sounder_model::SlotModel,
        at: f64,
    ) -> Option<ClipId> {
        let tempo = self.settings.tempo;
        let at = at.max(0.0);
        let (content, length) = match &model.clip {
            SlotClip::Audio(clip) => {
                let mut audio = AudioTimelineClip {
                    stretched: None,
                    ..clip.clone()
                };
                audio.clip.params.start = at;
                let length = clip.content_ticks(tempo);
                (TimelineContent::Audio(audio), length)
            }
            SlotClip::Midi(clip) => {
                let length = clip.length().max(MIN_CLIP_TICKS);
                let content = TimelineContent::Midi(MidiArrangementClip {
                    clip: Arc::clone(clip),
                    start: at,
                    length,
                    offset: 0.0,
                });
                (content, length)
            }
        };
        let map = self.tempo_timeline_48k();
        self.project.clear_range(track, at, at + length, &map);
        let id = self
            .project
            .add_clip(track, model.name.clone(), model.file.clone(), content)?;
        self.capture_envelopes(track, model, at, (at, at + length));
        Some(id)
    }

    /// Copy the clip envelopes of a session clip into the arrangement lanes of
    /// its track for the range `(start, end)`. The clip started at `since`. A
    /// looped clip repeats its envelopes at each pass.
    fn capture_envelopes(
        &mut self,
        track: TrackId,
        slot: &sounder_model::SlotModel,
        since: f64,
        (start, end): (f64, f64),
    ) {
        let (length, looped) = match &slot.clip {
            SlotClip::Midi(clip) => (clip.length(), clip.looped),
            SlotClip::Audio(clip) => (
                clip.content_ticks(self.settings.tempo),
                clip.clip.params.looped,
            ),
        };
        let Some(lanes) = self.project.lanes_mut(AutomationOwner::Track(track)) else {
            return;
        };
        for envelope in slot.envelopes.iter().filter(|e| !e.envelope.is_empty()) {
            let lane = lane_or_insert(lanes, envelope.target);
            lane.envelope.clear_range(start - POINT_EPSILON, end);
            let passes = if looped && length > 0.0 {
                ((end - since) / length).ceil().max(1.0) as u64
            } else {
                1
            };
            for pass in 0..passes {
                let offset = since + pass as f64 * length;
                for point in envelope.envelope.points() {
                    let tick = point.tick + offset;
                    if (start..end).contains(&tick) {
                        lane.envelope.insert(AutomationPoint { tick, ..*point });
                    }
                }
            }
        }
    }

    /// Import a finished audio recording onto the record tracks, at the
    /// position where its first frame was audible.
    fn place_recording(&mut self, result: RecordingResult) {
        if result.dropped > 0 {
            self.notice(
                NoticeKind::Error,
                format!(
                    "The recording lost {} frames: the disk was too slow.",
                    result.dropped
                ),
            );
        }
        let (Some(rate), Some(time)) = (self.sample_rate(), result.start_time) else {
            self.notice(NoticeKind::Error, "The recording has no audio.".into());
            return;
        };
        if result.frames == 0 {
            self.notice(NoticeKind::Error, "The recording has no audio.".into());
            return;
        }
        let tick = self.tick_at_time(time).unwrap_or(self.settings.position);
        let spt = self.timeline_spt();
        let seconds_per_tick = spt / f64::from(rate);
        let length = result.frames as f64 * f64::from(rate) / f64::from(result.sample_rate) / spt;
        let settings = &self.settings;
        let placements = take_placements(
            Take {
                tick,
                length,
                record_start: self.timeline.record_start,
            },
            (settings.loop_range.start(), settings.loop_range.end()),
            settings.loop_enabled,
            (self.timeline.punch_in, self.timeline.punch_out),
            seconds_per_tick,
        );
        self.notice(
            NoticeKind::Info,
            format!(
                "Recorded {:.1} s at {} Hz.",
                result.frames as f64 / f64::from(result.sample_rate),
                result.sample_rate
            ),
        );
        let tracks = std::mem::take(&mut self.timeline.record_tracks);
        for (track, path) in tracks.into_iter().zip(result.paths) {
            let kind = ImportKind::Place {
                track,
                placements: placements.clone(),
                replace: true,
                takes: true,
            };
            self.importer.start(path, kind, rate);
        }
    }

    /// The samples per tick of the last block, or of the project tempo.
    fn timeline_spt(&self) -> f64 {
        self.timeline.timings.back().map_or_else(
            || {
                let rate = self.sample_rate().unwrap_or(48_000);
                sounder_model::frames_per_tick(rate, self.settings.tempo)
            },
            |block| block.samples_per_tick,
        )
    }

    /// Give the transport position in ticks that was audible at `time`
    /// (nanoseconds on the engine clock), or `None` without block timings.
    fn tick_at_time(&self, time: u64) -> Option<f64> {
        let latency = self
            .audio
            .as_ref()
            .map_or(0, |audio| audio.output.latency_nanos());
        let rate = self.sample_rate()?;
        tick_at(&self.timeline.timings, latency, rate, time)
    }
}

/// Give the transport position in ticks that was audible at `time` (nanoseconds
/// on the engine clock), from the block timings.
///
/// The first frame of a block is audible `latency` nanoseconds after the
/// block time. The function uses the last playing block that was audible
/// before `time`, or else the first playing block after it. Gives `None`
/// without playing blocks.
fn tick_at(timings: &VecDeque<BlockStatus>, latency: u64, rate: u32, time: u64) -> Option<f64> {
    let playing = || timings.iter().filter(|b| b.playing);
    let block = playing()
        .rev()
        .find(|b| b.time + latency <= time)
        .or_else(|| playing().next())?;
    let audible = (block.time + latency) as f64;
    let frames = (time as f64 - audible) * f64::from(rate) / 1e9;
    Some(block.start_position + frames / block.samples_per_tick)
}

/// Give the file name of the take number `take` of a track: the time, the number and the track.
fn take_name(take: u32, track: &str) -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let track: String = track
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    format!("take-{seconds}-{take}-{track}.wav")
}

/// The timing of a recording, in ticks.
#[derive(Debug, Clone, Copy)]
struct Take {
    /// The timeline position of the first recorded frame.
    tick: f64,
    /// The recording length.
    length: f64,
    /// The position where the recording started: audio before it (the
    /// count-in) is cut away.
    record_start: f64,
}

/// Give the placements of a recording: one for each loop pass, cut by the punch range.
///
/// `range` is the loop range in ticks. With the loop on, each pass through
/// the loop becomes one placement. `punch` (in, out) cuts the audio to the
/// loop range also with the loop off. Audio before tick 0 is cut away.
fn take_placements(
    take: Take,
    range: (f64, f64),
    loop_on: bool,
    punch: (bool, bool),
    seconds_per_tick: f64,
) -> Vec<ClipPlacement> {
    let Take {
        tick,
        length,
        record_start,
    } = take;
    let (loop_start, loop_end) = range;
    // A part of the recording: the timeline position and the recording time range.
    let placement = |at: f64, from: f64, to: f64| ClipPlacement {
        start: at,
        loop_length: None,
        skip_seconds: (from - tick).max(0.0) * seconds_per_tick,
        max_seconds: Some((to - from).max(0.0) * seconds_per_tick),
    };
    let first = record_start.max(0.0).max(tick);
    let end = tick + length;
    let mut parts = Vec::new();
    let (mut time, mut position) = (first, first);
    while time < end {
        // The timeline jumps back to the loop start at the loop end; the recording time runs on.
        let wraps = loop_on && loop_end > loop_start && position < loop_end;
        let pass_end = if wraps {
            (time + (loop_end - position)).min(end)
        } else {
            end
        };
        let (mut from, mut at, mut to) = (time, position, pass_end);
        if punch.0 && at < loop_start {
            from += loop_start - at;
            at = loop_start;
        }
        if punch.1 {
            to = to.min(from + (loop_end - at).max(0.0));
        }
        if to > from {
            parts.push(placement(at, from, to));
        }
        if !wraps {
            break;
        }
        time = pass_end;
        position = loop_start;
    }
    parts
}

/// Give the original tempo of an audio clip from the file `name` for
/// "Warp" (see [`crate::sample_info::warp_tempo`]). The length rule uses the
/// part of the audio that the clip plays.
pub(super) fn clip_warp_tempo(
    name: &str,
    audio: &AudioTimelineClip,
    project_tempo: f64,
) -> crate::sample_info::WarpTempo {
    let params = &audio.clip.params;
    let frames = params.source_end.saturating_sub(params.source_start);
    let seconds = frames as f64 / f64::from(audio.clip.sample_rate.max(1));
    let buffer = match &audio.clip.source {
        ClipSource::Memory(buffer) => Some(buffer.as_ref()),
        ClipSource::Stream(_) => None,
    };
    crate::sample_info::warp_tempo(name, seconds, buffer, project_tempo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sounder_model::ClipModel;
    use std::thread;
    use std::time::{Duration, Instant};

    use crate::controller::{NewTrack, offline_controller};

    /// Add an audio track with a loop of 2 s in memory, with warp at 120 BPM.
    /// Give the clip.
    fn warped_loop(controller: &mut Controller) -> ClipId {
        let buffer = AudioBuffer::new(48_000, vec![vec![0.1; 96_000]]);
        let clip = ClipModel {
            source: ClipSource::Memory(Arc::new(buffer)),
            sample_rate: 48_000,
            params: sounder_model::ClipParams::full(96_000, 0.0, 48_000.0),
        };
        let track = controller.project.add_audio_track("loop", None, clip);
        let id = controller.project.track(track).unwrap().clips[0].id;
        controller.set_warp(id, Some(120.0)).unwrap();
        id
    }

    #[test]
    fn slots_copy_to_the_arrangement_at_the_play_head_in_one_undo_step() {
        use crate::controller::InstrumentChoice;
        use sounder_model::InstrumentKind;
        let mut c = offline_controller();
        let scene = c.add_scene("A");
        let synth = Some(InstrumentChoice::Builtin(InstrumentKind::Synth2));
        let a = c.add_track(NewTrack::Midi(synth.clone()), None).unwrap();
        let b = c.add_track(NewTrack::Midi(synth), None).unwrap();
        c.insert_midi_clip(a, scene, Some(1)).unwrap();
        c.insert_midi_clip(b, scene, Some(1)).unwrap();
        let at = 4.0 * f64::from(sounder_core::time::TICKS_PER_QUARTER);
        let ids = c
            .copy_slots_to_arrangement(&[(a, scene), (b, scene)], at)
            .unwrap();
        assert_eq!(ids.len(), 2);
        for (track, id) in [(a, ids[0]), (b, ids[1])] {
            let (owner, clip) = c.project().clip(id).unwrap();
            assert_eq!(owner, track);
            assert_eq!(clip.start(), at);
        }
        c.undo().unwrap();
        assert!(c.project().tracks().iter().all(|t| t.clips.is_empty()));
        assert!(c.copy_slots_to_arrangement(&[(a, scene + 1)], at).is_err());
    }

    /// Wait until no warp render is in progress.
    fn wait_for_warp(controller: &mut Controller) {
        let start = Instant::now();
        loop {
            controller.handle_warp_results();
            if controller.timeline.warp_pending.is_empty() {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "the render hangs"
            );
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Import a demo file into a new track. Give the audio of its clip.
    fn import_demo(controller: &mut Controller, name: &str) -> AudioTimelineClip {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("demo/audio")
            .join(name);
        controller
            .importer
            .start(path, ImportKind::NewTrack, 48_000);
        let start = Instant::now();
        let done = loop {
            if let Some(done) = controller.importer.poll() {
                break done;
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "the import hangs"
            );
            thread::sleep(Duration::from_millis(5));
        };
        controller.handle_import(done);
        let clip = &controller.project.tracks().last().unwrap().clips[0];
        let TimelineContent::Audio(audio) = &clip.content else {
            panic!("an audio clip");
        };
        audio.clone()
    }

    #[test]
    fn imported_loop_gets_warp() {
        use sounder_core::warp::WarpMode;
        let mut controller = offline_controller();
        let drums = import_demo(&mut controller, "drums_main_120.wav");
        assert_eq!(
            (drums.warp, drums.warp_mode),
            (Some(120.0), WarpMode::Beats)
        );
        let bass = import_demo(&mut controller, "bass_sounder_120.wav");
        assert_eq!(
            (bass.warp, bass.warp_mode),
            (Some(120.0), WarpMode::Complex)
        );
        // A one-shot keeps its own speed.
        let shot = import_demo(&mut controller, "vocal_check_this_out.wav");
        assert_eq!(shot.warp, None);
        // A count-in and an FX sound also keep it. Before phase 73 they got
        // 163.33 and 114.29 BPM and played slow.
        assert_eq!(
            import_demo(&mut controller, "vocal_count_in.wav").warp,
            None
        );
        assert_eq!(import_demo(&mut controller, "fx_alien_shot.wav").warp, None);
        // The setting "Warp new loops" is off.
        controller.set_warp_new_loops(false);
        assert_eq!(
            import_demo(&mut controller, "beat_funky_120.wav").warp,
            None
        );
    }

    #[test]
    fn turn_warp_on_uses_the_tempo_of_the_audio() {
        let mut controller = offline_controller();
        controller.set_warp_new_loops(false);
        controller.set_tempo(140.0);
        import_demo(&mut controller, "drums_main_120.wav");
        let clip = controller.project.tracks()[0].clips[0].id;
        // Not the project tempo: the loop then plays at 120 BPM marked as 140 BPM.
        assert_eq!(controller.turn_warp_on(clip), Ok(120.0));
        let warped = warped_loop(&mut controller);
        controller.set_warp(warped, None).unwrap();
        // A clip with no tempo in its name and no clear beat gets the length
        // rule: 2 s is 4 beats at 120 BPM, nearer to 140 BPM than 8 beats at 240.
        // Before phase 73 it got the project tempo and played as before.
        assert_eq!(controller.turn_warp_on(warped), Ok(120.0));
        assert!(
            controller
                .notices
                .last()
                .unwrap()
                .text
                .contains("1 bar at 120.0 BPM")
        );
    }

    #[test]
    fn warp_on_a_pad_with_no_beat_gives_two_bars_at_the_project_tempo() {
        let mut controller = offline_controller();
        controller.set_tempo(128.0);
        // A pad of 3.75 s: 2 bars at 128 BPM.
        let frames = 180_000;
        let buffer = AudioBuffer::new(48_000, vec![vec![0.1; frames as usize]]);
        let clip = ClipModel {
            source: ClipSource::Memory(Arc::new(buffer)),
            sample_rate: 48_000,
            params: sounder_model::ClipParams::full(frames, 0.0, 48_000.0),
        };
        let track = controller.project.add_audio_track("pad", None, clip);
        let id = controller.project.track(track).unwrap().clips[0].id;
        assert_eq!(controller.turn_warp_on(id), Ok(128.0));
        assert!(
            controller
                .notices
                .last()
                .unwrap()
                .text
                .contains("2 bars at 128.0 BPM")
        );
        let scene = controller.project.add_scene("A");
        let pad = AudioBuffer::new(48_000, vec![vec![0.1; frames as usize]]);
        let clip = ClipModel {
            source: ClipSource::Memory(Arc::new(pad)),
            sample_rate: 48_000,
            params: sounder_model::ClipParams::full(frames, 0.0, 48_000.0),
        };
        let slot = sounder_model::SlotModel::new("pad", None, SlotClip::Audio(clip.into()));
        controller
            .project
            .set_slot(track, scene, Some(slot))
            .unwrap();
        assert_eq!(controller.turn_slot_warp_on(track, scene), Ok(128.0));
    }

    #[test]
    fn a_clip_that_streams_from_disk_gets_warp() {
        let mut controller = offline_controller();
        // Each file streams: the demo loop is 8 s long.
        controller.importer.set_stream_threshold(1.0);
        let drums = import_demo(&mut controller, "drums_main_120.wav");
        assert!(matches!(drums.clip.source, ClipSource::Stream(_)));
        // The tempo of the name. Before phase 73 a streamed clip got no warp.
        assert_eq!(drums.warp, Some(120.0));
        let clip = controller.project.tracks().last().unwrap().clips[0].id;
        // Before phase 73: "Warp needs a clip in memory."
        assert_eq!(controller.set_warp(clip, Some(96.0)), Ok(()));
        assert_eq!(controller.set_warp(clip, None), Ok(()));
        assert_eq!(controller.turn_warp_on(clip), Ok(120.0));
        // The engine stretches it in real time: no render waits.
        assert_eq!(controller.warp_renders_pending(), 0);
    }

    #[test]
    fn warp_of_a_bpm_drag_is_one_undo_step() {
        let mut controller = offline_controller();
        let clip = warped_loop(&mut controller);
        // "Warp on" is its own step (D75). The first tempo change of the drag
        // is the next undo step, the drag merges into it.
        let steps = controller.history.len();
        for step in 1..=20 {
            controller
                .set_warp(clip, Some(120.0 + f64::from(step) * 0.1))
                .unwrap();
        }
        // Before phase 73 each change was one step: 20 steps.
        assert_eq!(controller.history.len(), steps + 1);
        assert_eq!(audio_of(&controller, clip).warp, Some(122.0));
    }

    /// "W" on several clips is one undo step and one notice.
    #[test]
    fn warp_of_six_clips_is_one_undo_step_and_one_notice() {
        let mut controller = offline_controller();
        let ids: Vec<ClipId> = (0..6).map(|_| warped_loop(&mut controller)).collect();
        let (steps, notices) = (controller.history.len(), controller.notices.len());
        controller.set_clips_warp(&ids, false).unwrap();
        assert!(
            ids.iter()
                .all(|id| audio_of(&controller, *id).warp.is_none())
        );
        assert_eq!(controller.history.len(), steps + 1);
        assert_eq!(controller.notices.len(), notices + 1);
        controller.set_clips_warp(&ids, true).unwrap();
        assert!(
            ids.iter()
                .all(|id| audio_of(&controller, *id).warp.is_some())
        );
        assert_eq!(controller.history.len(), steps + 2);
        assert_eq!(controller.notices.len(), notices + 2);
    }

    /// D75: "Warp off" after a BPM drag is its own undo step.
    #[test]
    fn warp_off_after_a_bpm_drag_is_its_own_undo_step() {
        let mut controller = offline_controller();
        let clip = warped_loop(&mut controller);
        controller.set_warp(clip, Some(121.0)).unwrap();
        controller.set_warp(clip, None).unwrap();
        controller.undo().unwrap();
        assert_eq!(audio_of(&controller, clip).warp, Some(121.0));
    }

    /// D80: a new loop length keeps the loop offset.
    #[test]
    fn a_new_loop_length_keeps_the_loop_offset() {
        let mut controller = offline_controller();
        let clip = warped_loop(&mut controller);
        controller.set_clip_loop(clip, Some(3_840.0)).unwrap();
        controller
            .edit_clip(clip, "offset", |clip, _| {
                if let TimelineContent::Audio(audio) = &mut clip.content {
                    audio.clip.params.loop_offset = 1_000;
                }
            })
            .unwrap();
        controller.set_clip_loop(clip, Some(7_680.0)).unwrap();
        assert_eq!(audio_of(&controller, clip).clip.params.loop_offset, 1_000);
        controller.set_clip_loop(clip, None).unwrap();
        assert_eq!(audio_of(&controller, clip).clip.params.loop_offset, 0);
    }

    /// D79: a fade of a slot clip keeps its finished render.
    #[test]
    fn a_fade_of_a_slot_clip_keeps_its_render() {
        let mut controller = offline_controller();
        let track = slot_loop(&mut controller);
        controller.set_slot_warp(track, 0, Some(120.0)).unwrap();
        controller.set_tempo(100.0);
        wait_for_warp(&mut controller);
        assert!(slot_audio_of(&controller, track).stretched.is_some());
        controller.set_slot_fades(track, 0, 10.0, 20.0).unwrap();
        assert!(slot_audio_of(&controller, track).stretched.is_some());
    }

    /// D78: transpose and reverse of a slot clip that streams from disk are refused.
    #[test]
    fn transpose_of_a_streamed_slot_clip_is_refused() {
        let mut controller = offline_controller();
        let track = slot_loop(&mut controller);
        if let Some(slot) = controller.project.slot_mut(track, 0)
            && let SlotClip::Audio(audio) = &mut slot.clip
        {
            audio.clip.source = ClipSource::Stream(Arc::new(
                sounder_core::stream::StreamCache::new(1, 96_000, 1),
            ));
        }
        assert!(controller.set_slot_transpose(track, 0, 3.0).is_err());
        assert!(controller.set_slot_reverse(track, 0, true).is_err());
    }

    #[test]
    fn a_drag_of_the_tempo_renders_the_last_tempo() {
        let mut controller = offline_controller();
        let clip = warped_loop(&mut controller);
        wait_for_warp(&mut controller);
        let before = controller.timeline.warp_renders;
        // A drag of the tempo field: one tempo change for each frame.
        for step in 1..=20 {
            controller.set_tempo(120.0 + f64::from(step));
        }
        assert!(controller.timeline.warp_queue.is_holding());
        wait_for_warp(&mut controller);
        // The first change can start a render at once, then the queue holds
        // the jobs until the drag ends.
        let renders = controller.timeline.warp_renders - before;
        assert!((1..=2).contains(&renders), "{renders} renders");
        let (_, clip) = controller.project.clip(clip).unwrap();
        let TimelineContent::Audio(audio) = &clip.content else {
            panic!("an audio clip");
        };
        assert_eq!(audio.playback_tempo(), Some(140.0));
    }

    fn audio_of(controller: &Controller, id: ClipId) -> AudioTimelineClip {
        let (_, clip) = controller.project.clip(id).unwrap();
        let TimelineContent::Audio(audio) = &clip.content else {
            panic!("an audio clip");
        };
        audio.clone()
    }

    #[test]
    fn a_moved_warped_clip_renders_for_its_new_tempo() {
        let mut controller = offline_controller();
        // 90 BPM from bar 3.
        controller
            .add_tempo_point(2.0 * 3_840.0, 90.0, false)
            .unwrap();
        let clip = warped_loop(&mut controller);
        wait_for_warp(&mut controller);
        // Bar 5 is in the part at 90 BPM.
        controller.move_clip(clip, 4.0 * 3_840.0, None).unwrap();
        let audio = audio_of(&controller, clip);
        let tempo = controller.clip_tempo(&audio, 4.0 * 3_840.0);
        assert_eq!(tempo.start, 90.0);
        assert_eq!(controller.warp_renders_pending(), 1);
        wait_for_warp(&mut controller);
        assert!(audio_of(&controller, clip).is_rendered(&tempo));
    }

    #[test]
    fn a_duplicated_clip_renders_for_its_new_tempo() {
        let mut controller = offline_controller();
        controller
            .add_tempo_point(2.0 * 3_840.0, 90.0, false)
            .unwrap();
        let clip = warped_loop(&mut controller);
        // Two bars at 120 BPM: the copy starts in the part at 90 BPM.
        controller.set_clip_loop(clip, Some(2.0 * 3_840.0)).unwrap();
        wait_for_warp(&mut controller);
        let copy = controller.duplicate_clip(clip).unwrap();
        let audio = audio_of(&controller, copy);
        let start = controller.project.clip(copy).unwrap().1.start();
        let tempo = controller.clip_tempo(&audio, start);
        assert_eq!(tempo.start, 90.0);
        assert_eq!(controller.warp_renders_pending(), 1);
        wait_for_warp(&mut controller);
        assert!(audio_of(&controller, copy).is_rendered(&tempo));
    }

    #[test]
    fn a_render_that_panics_leaves_no_pending_render() {
        let mut controller = offline_controller();
        let (tx, rx) = mpsc::channel();
        controller.timeline.warp_queue =
            WarpQueue::with_render(tx, |_| panic!("a defect in the render"));
        controller.timeline.warp_rx = rx;
        let notices = controller.notices.len();
        let clip = warped_loop(&mut controller);
        assert_eq!(controller.warp_renders_pending(), 1);
        assert!(!controller.render_failed(ClipRef::Timeline(clip)));
        // Before phase 74 no result came: the render stayed pending for ever.
        wait_for_warp(&mut controller);
        assert_eq!(controller.warp_renders_pending(), 0);
        assert_eq!(controller.notices.len(), notices + 1);
        // D77: the window tells "render failed", not "render in progress".
        assert!(controller.render_failed(ClipRef::Timeline(clip)));
        // The clip does not ask again for the same render, and no second notice comes.
        controller.refresh_warp();
        assert_eq!(controller.warp_renders_pending(), 0);
        assert_eq!(controller.notices.len(), notices + 1);
    }

    #[test]
    fn a_waiting_render_takes_the_priority_of_a_clip_that_starts_to_play() {
        let mut controller = offline_controller();
        let clip = warped_loop(&mut controller);
        wait_for_warp(&mut controller);
        // Hold the queue (a drag of the tempo), with the play position after the clip.
        controller.settings.position = 8.0 * 3_840.0;
        controller.set_tempo(121.0);
        controller.set_tempo(122.0);
        let target = WarpTarget::Clip(clip);
        assert_eq!(
            controller.timeline.warp_queue.waiting_priority(target),
            Some(TIMELINE)
        );
        // The user plays the clip: its waiting render must come first.
        controller.settings.position = 0.0;
        controller.refresh_warp();
        assert_eq!(
            controller.timeline.warp_queue.waiting_priority(target),
            Some(PLAYING)
        );
        // The status bar tells the renders of the playing clips apart. The
        // render for 121 BPM can still run: it counts for the playing clip too.
        let playing = controller.warp_renders_playing();
        assert!((1..=controller.warp_renders_pending()).contains(&playing));
    }

    #[test]
    fn one_typed_tempo_value_renders_at_once() {
        let mut controller = offline_controller();
        warped_loop(&mut controller);
        wait_for_warp(&mut controller);
        controller.set_tempo(140.0);
        assert!(!controller.timeline.warp_queue.is_holding());
        assert_eq!(controller.warp_renders_pending(), 1);
    }

    #[test]
    fn the_clips_that_play_render_first() {
        let mut controller = offline_controller();
        let later = warped_loop(&mut controller);
        let now = warped_loop(&mut controller);
        // The clip `later` starts at bar 9, the play position is in `now`.
        controller
            .project
            .change_clip(later, |clip| clip.set_start(3_840.0 * 8.0));
        controller.settings.position = 960.0;
        let track = controller.project.tracks()[0].id;
        controller.project.add_scene("one");
        let mut slot_clip = controller.project.clip(now).unwrap().1.clone();
        let TimelineContent::Audio(audio) = &mut slot_clip.content else {
            panic!("an audio clip");
        };
        audio.stretched = None;
        let slot = sounder_model::SlotModel::new(
            "loop",
            None,
            sounder_model::SlotClip::Audio(audio.clone()),
        );
        controller.project.set_slot(track, 0, Some(slot)).unwrap();
        controller.settings.tempo = 140.0;
        let jobs: Vec<(u8, WarpTarget)> = controller
            .warp_jobs()
            .into_iter()
            .map(|job| (job.0, job.1))
            .collect();
        assert!(jobs.contains(&(PLAYING, WarpTarget::Clip(now))), "{jobs:?}");
        assert!(
            jobs.contains(&(TIMELINE, WarpTarget::Clip(later))),
            "{jobs:?}"
        );
        assert!(
            jobs.contains(&(SLOT, WarpTarget::Slot(track, 0))),
            "{jobs:?}"
        );
    }

    #[test]
    fn a_tempo_drag_is_one_undo_step() {
        let mut controller = offline_controller();
        let start = controller.history_depth();
        // A drag of the tempo field: one tempo change for each frame.
        for step in 1..=20 {
            controller.set_tempo(120.0 + f64::from(step));
        }
        assert_eq!(controller.history_depth(), start + 1);
        assert_eq!(controller.undo_label(), Some("Tempo"));
        controller.undo().unwrap();
        assert_eq!(controller.settings().tempo, 120.0);
        controller.redo().unwrap();
        assert_eq!(controller.settings().tempo, 140.0);
        // The same tempo again makes no step.
        controller.set_tempo(140.0);
        assert_eq!(controller.history_depth(), start + 1);
    }

    #[test]
    fn signature_and_loop_are_in_the_undo_history_and_other_undos_keep_them() {
        let mut controller = offline_controller();
        let signature = sounder_core::time::TimeSignature::new(3, 4).unwrap();
        controller.set_signature(signature);
        controller.set_loop_bars(2, 4).unwrap();
        controller.set_tempo(90.0);
        let track = controller.add_track(NewTrack::Audio, None).unwrap();
        // The undo of the new track keeps the transport.
        controller.undo().unwrap();
        assert!(controller.project().track(track).is_none());
        assert_eq!(controller.settings().tempo, 90.0);
        controller.undo().unwrap();
        assert_eq!(controller.settings().tempo, 120.0);
        let loop_start = controller.settings().loop_range.start();
        controller.undo().unwrap();
        assert_ne!(controller.settings().loop_range.start(), loop_start);
        controller.undo().unwrap();
        assert_eq!(
            controller.settings().time_signature,
            sounder_core::time::TimeSignature::default()
        );
        // The external clock and a project load make no undo step.
        let depth = controller.history_depth();
        controller.apply_tempo(100.0);
        assert_eq!(controller.history_depth(), depth);
    }

    /// Put a loop of 2 s in memory into slot 1 of a new audio track. Give the track.
    fn slot_loop(controller: &mut Controller) -> TrackId {
        let track = controller.add_track(NewTrack::Audio, None).unwrap();
        controller.add_scene("1");
        let buffer = AudioBuffer::new(48_000, vec![vec![0.1; 96_000]]);
        let clip = ClipModel {
            source: ClipSource::Memory(Arc::new(buffer)),
            sample_rate: 48_000,
            params: sounder_model::ClipParams {
                looped: true,
                ..sounder_model::ClipParams::full(96_000, 0.0, 48_000.0)
            },
        };
        let slot = sounder_model::SlotModel::new("loop", None, SlotClip::Audio(clip.into()));
        controller.project.set_slot(track, 0, Some(slot)).unwrap();
        track
    }

    fn slot_audio_of(controller: &Controller, track: TrackId) -> AudioTimelineClip {
        controller
            .project
            .slot(track, 0)
            .and_then(|s| s.clip.audio())
            .cloned()
            .expect("an audio slot")
    }

    #[test]
    fn a_warped_slot_clip_renders_for_the_tempo() {
        let mut controller = offline_controller();
        let track = slot_loop(&mut controller);
        controller.set_slot_warp(track, 0, Some(120.0)).unwrap();
        wait_for_warp(&mut controller);
        let audio = slot_audio_of(&controller, track);
        assert_eq!(audio.playback_tempo(), Some(120.0));
        assert_eq!(audio.playback().source.frames(), 96_000);
        controller.set_tempo(140.0);
        wait_for_warp(&mut controller);
        let audio = slot_audio_of(&controller, track);
        assert_eq!(audio.playback_tempo(), Some(140.0));
        // One bar at 140 BPM: 6/7 of the frames.
        let frames = audio.playback().source.frames();
        assert!(frames.abs_diff(82_286) <= 2, "{frames}");
        // Warp off and undo.
        controller.set_slot_warp(track, 0, None).unwrap();
        assert_eq!(slot_audio_of(&controller, track).warp, None);
        controller.undo().unwrap();
        assert_eq!(slot_audio_of(&controller, track).warp, Some(120.0));
        assert!(controller.set_slot_warp(track, 0, Some(5.0)).is_err());
    }

    /// Phase 83: slots with the same loop share one render, so a big
    /// project keeps one copy of the audio for each tempo.
    #[test]
    fn slots_with_the_same_loop_share_one_render() {
        let mut controller = offline_controller();
        let track = slot_loop(&mut controller);
        controller.add_scene("2");
        controller.add_scene("3");
        let slot = controller.project.slot(track, 0).cloned();
        for scene in 1..3 {
            controller
                .project
                .set_slot(track, scene, slot.clone())
                .unwrap();
        }
        for scene in 0..3 {
            controller.set_slot_warp(track, scene, Some(120.0)).unwrap();
        }
        wait_for_warp(&mut controller);
        let before = controller.timeline.warp_renders;
        controller.set_tempo(140.0);
        wait_for_warp(&mut controller);
        assert_eq!(
            controller.timeline.warp_renders - before,
            1,
            "one render for three slots"
        );
        let renders: Vec<_> = (0..3)
            .map(|scene| {
                let audio = controller
                    .project
                    .slot(track, scene)
                    .and_then(|s| s.clip.audio())
                    .cloned()
                    .unwrap();
                assert_eq!(audio.playback_tempo(), Some(140.0));
                audio.playback().source.clone()
            })
            .collect();
        assert!(renders.iter().all(|r| r.same_data(&renders[0])));
    }

    #[test]
    fn the_sound_settings_of_a_slot_clip_change_in_one_undo_step_each() {
        let mut controller = offline_controller();
        let track = slot_loop(&mut controller);
        controller.set_slot_transpose(track, 0, 3.4).unwrap();
        controller.set_slot_reverse(track, 0, true).unwrap();
        controller.set_slot_fades(track, 0, 10.0, 20.0).unwrap();
        let audio = slot_audio_of(&controller, track);
        assert_eq!(audio.transpose, 3.0);
        assert!(audio.clip.params.reverse);
        assert_eq!(
            (audio.clip.params.fade_in, audio.clip.params.fade_out),
            (480, 960)
        );
        controller.undo().unwrap();
        controller.undo().unwrap();
        let audio = slot_audio_of(&controller, track);
        assert_eq!(audio.transpose, 3.0);
        assert!(!audio.clip.params.reverse);
        // Two seconds of audio: one bar at 120 BPM, two bars at 240 BPM.
        let bpm = controller
            .set_warp_bars(ClipRef::Slot(track, 0), 2.0)
            .unwrap();
        assert_eq!(bpm, 240.0);
        assert_eq!(slot_audio_of(&controller, track).warp, Some(240.0));
    }

    #[test]
    fn a_loop_in_a_slot_gets_warp() {
        use sounder_core::warp::WarpMode;
        let mut controller = offline_controller();
        let track = controller.add_track(NewTrack::Audio, None).unwrap();
        controller.add_scene("1");
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/drums_main_120.wav");
        let kind = ImportKind::Slot {
            track,
            scene: 0,
            looped: true,
        };
        controller.importer.start(path, kind, 48_000);
        let start = Instant::now();
        let done = loop {
            if let Some(done) = controller.importer.poll() {
                break done;
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "the import hangs"
            );
            thread::sleep(Duration::from_millis(5));
        };
        controller.handle_import(done);
        let audio = slot_audio_of(&controller, track);
        assert_eq!(
            (audio.warp, audio.warp_mode),
            (Some(120.0), WarpMode::Beats)
        );
        // The session clip length comes from the warp map: 4 bars at any tempo.
        controller.set_tempo(100.0);
        assert!((audio.content_ticks(100.0) - 4.0 * 3_840.0).abs() < 1.0);
    }

    /// Give the start, the skipped ticks and the length in ticks of each
    /// placement, at one tick per second.    /// Give the start, the skipped ticks and the length in ticks of each
    /// placement, at one tick per second.
    fn parts(take: Take, loop_on: bool, punch: (bool, bool)) -> Vec<(f64, f64, f64)> {
        take_placements(take, (1_920.0, 3_840.0), loop_on, punch, 1.0)
            .iter()
            .map(|p| (p.start, p.skip_seconds, p.max_seconds.unwrap()))
            .collect()
    }

    #[test]
    fn recording_without_loop_is_one_take_after_the_count_in() {
        let take = Take {
            tick: -960.0,
            length: 4_800.0,
            record_start: 0.0,
        };
        assert_eq!(parts(take, false, (false, false)), [(0.0, 960.0, 3_840.0)]);
        // Punch in and out keep the loop range.
        assert_eq!(
            parts(take, false, (true, true)),
            [(1_920.0, 2_880.0, 1_920.0)]
        );
    }

    #[test]
    fn loop_recording_gives_one_take_for_each_pass() {
        let take = Take {
            tick: 960.0,
            length: 960.0 + 1_920.0 * 2.0 + 480.0,
            record_start: 960.0,
        };
        assert_eq!(
            parts(take, true, (false, false)),
            [
                (960.0, 0.0, 2_880.0),
                (1_920.0, 2_880.0, 1_920.0),
                (1_920.0, 4_800.0, 480.0),
            ]
        );
        // Punch in cuts the first pass to the loop start.
        assert_eq!(
            parts(take, true, (true, false))[0],
            (1_920.0, 960.0, 1_920.0)
        );
    }

    /// A block of 512 frames at 48 kHz and 120 BPM (25 samples per tick).
    fn block(time_ms: u64, start: f64, playing: bool) -> BlockStatus {
        BlockStatus {
            peak: 0.0,
            playing,
            position: start + 512.0 / 25.0,
            limiter_gain: 1.0,
            start_position: start,
            time: time_ms * 1_000_000,
            samples_per_tick: 25.0,
            ..BlockStatus::default()
        }
    }

    #[test]
    fn legato_session_clip_keeps_its_content_position_in_arrangement() {
        use sounder_model::{MidiClip, SlotModel};

        let mut controller = super::super::offline_controller();
        let track = controller
            .add_track(super::super::NewTrack::Midi(None), None)
            .unwrap();
        controller.add_scene("");
        controller.add_scene("");
        for (scene, name) in [(0, "a"), (1, "b")] {
            let clip = Arc::new(MidiClip::new(Vec::new(), 3_840.0 * 4.0, true));
            let slot = SlotModel::new(name, None, SlotClip::Midi(clip));
            controller
                .project
                .set_slot(track, scene, Some(slot))
                .unwrap();
        }
        controller.timeline.recording = true;
        let lane = |playing, since, changed_at| LaneStatus {
            playing: Some(playing),
            queued: None,
            arrangement: false,
            recording: None,
            since,
            changed_at,
            ..LaneStatus::default()
        };
        controller.capture_session(track, &lane(0, 0.0, 0.0));
        // A legato launch of "b" at bar 2 keeps the launch position 0.
        controller.capture_session(track, &lane(1, 0.0, 3_840.0));
        controller.settings.position = 7_680.0;
        controller.end_arrangement_recording();

        let clips = &controller.project().track(track).unwrap().clips;
        let parts: Vec<_> = clips
            .iter()
            .map(|clip| match &clip.content {
                TimelineContent::Midi(midi) => {
                    (clip.name.clone(), midi.start, midi.length, midi.offset)
                }
                TimelineContent::Audio(_) => unreachable!("a MIDI track"),
            })
            .collect();
        assert_eq!(
            parts,
            [
                ("a".to_owned(), 0.0, 3_840.0, 0.0),
                ("b".to_owned(), 3_840.0, 3_840.0, 3_840.0)
            ]
        );
    }

    #[test]
    fn session_record_copies_clip_envelopes_for_each_pass() {
        use sounder_model::{AutomationLane, AutomationTarget, Envelope, MidiClip, SlotModel};

        let mut controller = super::super::offline_controller();
        let track = controller
            .add_track(super::super::NewTrack::Midi(None), None)
            .unwrap();
        controller.add_scene("");
        let clip = Arc::new(MidiClip::new(Vec::new(), 960.0, true));
        let mut slot = SlotModel::new("a", None, SlotClip::Midi(clip));
        let mut lane = AutomationLane::new(AutomationTarget::Pan);
        lane.envelope = Envelope::new(vec![
            AutomationPoint::new(0.0, -1.0),
            AutomationPoint::new(480.0, 1.0),
        ]);
        slot.envelopes.push(lane);
        controller.project.set_slot(track, 0, Some(slot)).unwrap();
        controller.timeline.recording = true;
        let status = LaneStatus {
            playing: Some(0),
            queued: None,
            arrangement: false,
            recording: None,
            since: 3_840.0,
            changed_at: 3_840.0,
            ..LaneStatus::default()
        };
        controller.capture_session(track, &status);
        controller.settings.position = 3_840.0 + 1_920.0;
        controller.end_arrangement_recording();

        let lanes = controller
            .project()
            .lanes(AutomationOwner::Track(track))
            .unwrap();
        let ticks: Vec<f64> = lanes[0].envelope.points().iter().map(|p| p.tick).collect();
        assert_eq!(ticks, [3_840.0, 4_320.0, 4_800.0, 5_280.0]);
    }

    #[test]
    fn audible_tick_uses_latency_and_block_position() {
        let timings: VecDeque<BlockStatus> = [block(0, 0.0, true), block(10, 1_000.0, true)].into();
        // 20 ms latency: block 2 is audible from 30 ms. At 40 ms, 10 ms (480
        // frames, 19.2 ticks) of block 2 played.
        let tick = tick_at(&timings, 20_000_000, 48_000, 40_000_000).unwrap();
        assert!((tick - 1_019.2).abs() < 1e-9, "tick {tick}");
        // At 25 ms, 5 ms (240 frames, 9.6 ticks) of block 1 played.
        let tick = tick_at(&timings, 20_000_000, 48_000, 25_000_000).unwrap();
        assert!((tick - 9.6).abs() < 1e-9, "tick {tick}");
    }

    #[test]
    fn audible_tick_before_the_first_block_extrapolates() {
        let timings: VecDeque<BlockStatus> = [block(0, 0.0, false), block(10, 0.0, true)].into();
        // 5 ms before the first playing block: a negative position, which the import cuts away.
        let tick = tick_at(&timings, 0, 48_000, 5_000_000).unwrap();
        assert!((tick + 9.6).abs() < 1e-9, "tick {tick}");
        assert!(tick_at(&VecDeque::new(), 0, 48_000, 0).is_none());
    }

    #[test]
    fn take_names_differ_by_number() {
        assert_ne!(take_name(1, "a"), take_name(2, "a"));
        assert!(take_name(3, "Vox 1").ends_with("-3-Vox_1.wav"));
    }

    #[test]
    fn an_audio_copy_has_the_fades_of_its_clip() {
        let mut controller = offline_controller();
        import_demo(&mut controller, "vocal_count_in.wav");
        let id = controller.project.tracks().last().unwrap().clips[0].id;
        let clip = controller.project.clips_mut().find(|c| c.id == id).unwrap();
        if let TimelineContent::Audio(audio) = &mut clip.content {
            (audio.clip.params.fade_in, audio.clip.params.fade_out) = (100, 200);
        }
        let copy = controller.copy_clips_by(&[id], 3_840.0, 0).unwrap()[0];
        let params = |id| match &controller.project.clip(id).unwrap().1.content {
            TimelineContent::Audio(audio) => audio.clip.params,
            TimelineContent::Midi(_) => panic!("an audio clip"),
        };
        let mut expected = params(id);
        expected.start += 3_840.0;
        assert_eq!(params(copy), expected);
        assert_eq!((params(copy).fade_in, params(copy).fade_out), (100, 200));
    }
}
