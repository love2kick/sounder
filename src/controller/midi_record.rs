//! MIDI recording: into empty slots, into the arrangement, and overdub into session clips.
//!
//! The engine reports the recorded events of the armed tracks, of the keys
//! track (see [`super::keys`]) and of the tracks that record into a slot
//! ([`sounder_engine::Status::Recorded`]). The controller keeps them:
//!
//! - A slot recording makes a new looped clip when it ends. A recording with a
//!   length ends by itself: shortly before, a provisional clip goes into the
//!   graph (not into the project), so that the loop starts with no gap.
//! - The arrangement recording makes a timeline clip on each armed MIDI
//!   track when it ends. If the transport loop wrapped during the recording,
//!   the clip covers the loop range and has the notes of all passes (loop record).
//! - An overdub adds the notes and controller values to the session clip that
//!   plays, or only to the clip that the user selected, a few times each second. The clip continues to play.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sounder_core::midi::{ControlKind, ControlPoint, MidiEvent};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_engine::{Command, FinishedRecording, Quantization, RecordedEvent, TrackId};
use sounder_model::{
    ClipId, MIN_CLIP_TICKS, MidiArrangementClip, MidiClip, Note, SlotClip, SlotModel,
    TimelineContent, controls_from_recording, early_notes_at_start, notes_from_recording,
};

use super::lines::check_line_bars;
use super::{Controller, NoticeKind};

/// The time between two updates of the clips of an overdub.
const OVERDUB_INTERVAL: Duration = Duration::from_millis(200);

/// The time in seconds before the end of a slot recording when its provisional
/// clip goes into the graph. The engine reads ahead by the latency of the
/// devices: the time is longer than that.
const PREPARE_TIME: f64 = 0.8;

/// A note this many ticks before the start of a slot recording is its first note.
const EARLY_NOTE_TICKS: f64 = 240.0;

/// The new notes and controller values of an overdub for one slot clip.
type OverdubContent = (Vec<Note>, Vec<ControlPoint>);

/// A note of the overdub that did not end yet: slot, clip position and velocity.
type OpenNote = (usize, f64, u8);

/// The length of a new slot recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordLength {
    /// The length of the line.
    Line,
    /// A number of bars.
    Bars(u32),
    /// No length: a press ends the recording, and the line does not start.
    Open,
}

/// The MIDI recording state of the controller.
#[derive(Debug)]
pub(super) struct RecordState {
    /// The grid for the note starts of a recording.
    quantization: Quantization,
    /// The events of the slot recordings in progress, for each track.
    slots: HashMap<TrackId, Vec<RecordedEvent>>,
    /// The provisional clips of the slot recordings that end soon: the scene
    /// index and the clip. The graph has them, the project does not.
    pub(super) prepared: HashMap<TrackId, (usize, SlotModel)>,
    /// The events of the arrangement recording, for each track.
    takes: HashMap<TrackId, Vec<RecordedEvent>>,
    /// The transport position at the start of the arrangement recording.
    take_start: f64,
    /// Tells if the transport loop wrapped during the arrangement recording.
    wrapped: bool,
    /// The last known transport position during the arrangement recording.
    last_position: f64,
    /// Tells if the overdub is on.
    overdub: bool,
    /// The notes of the overdub that did not end yet, by track and pitch.
    open: HashMap<(TrackId, u8), OpenNote>,
    /// The overdub content that waits for the next clip update.
    pending: HashMap<(TrackId, usize), OverdubContent>,
    /// The controller values of the overdub for timeline clips (no session
    /// clip plays on the track), by clip, in content ticks.
    pending_timeline: HashMap<ClipId, Vec<ControlPoint>>,
    last_update: Instant,
    /// The events that the keys track and the armed tracks played with no recording on, for "Capture MIDI".
    captured: HashMap<TrackId, Vec<RecordedEvent>>,
    /// The slots (track, scene index) that got a recorded clip since the last
    /// [`Controller::take_recorded_slots`].
    recorded: Vec<(TrackId, usize)>,
    /// The last events that the keys track and the armed tracks played while the transport stopped,
    /// each with its number, for the step input.
    step_events: VecDeque<(u64, TrackId, MidiEvent)>,
    /// The number of the last step event.
    step_count: u64,
    /// The index of the first event of the last loop pass in the events of
    /// the arrangement recording, for each track.
    pass_start: HashMap<TrackId, usize>,
    /// The beats of the count-in that are left, from the last engine block: 0 for none.
    pub(super) count_in_beats: u32,
    /// The tracks of the slot recordings that started the transport. A
    /// cancel of such a recording stops the transport again.
    pub(super) started_transport: Vec<TrackId>,
}

/// The most step events that the controller keeps.
const STEP_EVENTS: usize = 256;

/// The most events that "Capture MIDI" keeps for each track. Older events go away.
const CAPTURE_EVENTS: usize = 8_192;

impl Default for RecordState {
    fn default() -> Self {
        Self {
            quantization: Quantization::Sixteenth,
            slots: HashMap::new(),
            prepared: HashMap::new(),
            takes: HashMap::new(),
            take_start: 0.0,
            wrapped: false,
            last_position: 0.0,
            overdub: false,
            open: HashMap::new(),
            pending: HashMap::new(),
            pending_timeline: HashMap::new(),
            captured: HashMap::new(),
            step_events: VecDeque::new(),
            step_count: 0,
            recorded: Vec::new(),
            last_update: Instant::now(),
            pass_start: HashMap::new(),
            count_in_beats: 0,
            started_transport: Vec::new(),
        }
    }
}

impl RecordState {
    /// Forget all recordings in progress: a new project is open.
    pub(super) fn clear(&mut self) {
        self.slots.clear();
        self.prepared.clear();
        self.takes.clear();
        self.open.clear();
        self.pending.clear();
        self.pending_timeline.clear();
    }
}

/// The slot of a recorded clip.
fn recorded_slot(scene: usize, clip: MidiClip) -> SlotModel {
    let clip = SlotClip::Midi(Arc::new(clip));
    SlotModel::new(format!("Rec {}", scene + 1), None, clip)
}

impl Controller {
    // --- Settings ---

    /// The grid for the note starts of a recording.
    pub fn record_quantization(&self) -> Quantization {
        self.record.quantization
    }

    /// Set the grid for the note starts of a recording. `None` keeps the played timing.
    pub fn set_record_quantization(&mut self, quantization: Quantization) {
        self.record.quantization = quantization;
    }

    /// Tell if an arrangement loop recording keeps the notes of all passes.
    pub fn loop_record_all_passes(&self) -> bool {
        !self.project.song().last_pass_only
    }

    /// Set if an arrangement loop recording keeps the notes of all passes
    /// (`true`) or only the notes of the last pass (`false`).
    pub fn set_loop_record_all_passes(&mut self, all: bool) {
        // A setting of the project file, not an undo step.
        self.project.song_mut().last_pass_only = !all;
    }

    /// Tell if the device panel shows box `key` collapsed.
    pub fn is_collapsed(&self, key: sounder_model::CollapsedBox) -> bool {
        self.project.song().collapsed.contains(&key)
    }

    /// Show box `key` of the device panel collapsed or open. The state is in
    /// the project file, not an undo step.
    pub fn set_collapsed(&mut self, key: sounder_model::CollapsedBox, collapsed: bool) {
        let list = &mut self.project.song_mut().collapsed;
        list.retain(|k| *k != key);
        if collapsed {
            list.push(key);
        }
    }

    /// Give the grid step of the recording quantization in ticks, or `None`.
    fn record_step(&self) -> Option<f64> {
        self.record.quantization.ticks(self.play_signature())
    }

    // --- Slot recording ---

    /// Record MIDI into an empty clip slot for `length`.
    ///
    /// # Errors
    ///
    /// See [`Controller::record_line`].
    pub fn record_cell(
        &mut self,
        track: TrackId,
        scene: usize,
        length: RecordLength,
    ) -> Result<(), String> {
        match length {
            RecordLength::Line => self.record_line(track, scene, None),
            RecordLength::Bars(bars) => self.record_line(track, scene, Some(bars)),
            RecordLength::Open => self.record_slot(track, scene),
        }
    }

    /// Record MIDI into an empty clip slot, without a length, from the next grid
    /// step. The track gets the keys until the recording ends. The arm of the tracks
    /// does not change. See [`Controller::record_line`] for a recording that ends by itself.
    ///
    /// With the transport stopped, the count-in of the settings comes first
    /// and the recording starts with the play. A press on the slot ends the
    /// recording at the next grid step. Then the new clip plays in a loop.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a MIDI track or the slot is not empty.
    pub fn record_slot(&mut self, track: TrackId, scene: usize) -> Result<(), String> {
        self.start_slot_record(track, scene)?;
        if !self.settings.playing {
            self.record.started_transport.push(track);
            if self.timeline.count_in > 0 {
                self.send(Command::CountIn(self.timeline.count_in));
            }
        }
        self.send(Command::RecordSlot(track, scene));
        Ok(())
    }

    /// Record MIDI into an empty clip slot for `bars` bars, or for the length of
    /// its line (`None`), while the other clips of the line play.
    ///
    /// With the transport stopped, a count-in of at least one bar comes first,
    /// then the line and the recording start together. In a line that plays, the
    /// recording starts at the next pass of the line. The recording ends by itself and the
    /// new clip plays on in a loop. A press on the slot ends it at the next bar.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a MIDI track, the slot is not empty
    /// or the length is out of range.
    pub fn record_line(
        &mut self,
        track: TrackId,
        scene: usize,
        bars: Option<u32>,
    ) -> Result<(), String> {
        let line_bars = self.line_bars(scene);
        let bars = bars.unwrap_or(line_bars);
        check_line_bars(bars)?;
        self.start_slot_record(track, scene)?;
        self.select_scene(scene);
        self.note_play_owner();
        self.expect_play();
        let bar = self.line_bar_ticks(scene);
        self.send(Command::RecordLine {
            track,
            scene,
            length: f64::from(bars) * bar,
            line: f64::from(line_bars) * bar,
            bar,
            count_in: self.timeline.count_in.max(1),
        });
        Ok(())
    }

    /// Check that a slot can record and forget the last recording of the track.
    fn start_slot_record(&mut self, track: TrackId, scene: usize) -> Result<(), String> {
        self.check_slot(track, scene)?;
        if !self.project.track(track).is_some_and(|t| t.is_midi()) {
            return Err(format!("Track {track} is not a MIDI track."));
        }
        if self.project.slot(track, scene).is_some() {
            return Err(format!(
                "The slot of track {track} in scene {} is not empty.",
                scene + 1
            ));
        }
        self.end_clip_overdub();
        self.forget_slot_record(track);
        Ok(())
    }

    /// Cancel the slot recording of a track that waits for the count-in or
    /// the grid, or that runs: no clip comes of it. If the recording started
    /// the transport, the transport stops again.
    pub fn cancel_slot_record(&mut self, track: TrackId) {
        self.send(Command::CancelRecord(track));
        if self.forget_slot_record(track) {
            self.stop();
        }
    }

    /// Forget the events and the provisional clip of the slot recording of a
    /// track. Tell if the recording started the transport.
    fn forget_slot_record(&mut self, track: TrackId) -> bool {
        self.record.slots.remove(&track);
        if self.record.prepared.remove(&track).is_some() {
            self.rebuild_graph();
        }
        let len = self.record.started_transport.len();
        self.record.started_transport.retain(|t| *t != track);
        self.record.started_transport.len() != len
    }

    /// Put the clip of a slot recording that ends soon into the graph: the
    /// engine plays it from the end of the recording with no gap. The notes of the
    /// last moment come with the final clip.
    pub(super) fn prepare_recordings(&mut self) {
        let position = self.play_position();
        let lead = PREPARE_TIME * self.play_tempo() / 60.0 * f64::from(TICKS_PER_QUARTER);
        let mut ready = Vec::new();
        for (&track, lane) in &self.session {
            let (Some(scene), Some(length)) = (lane.recording, lane.record_length) else {
                continue;
            };
            let end = lane.record_start + length;
            if position + lead < end || self.record.prepared.contains_key(&track) {
                continue;
            }
            if let Some(clip) = self.recorded_slot_clip(track, lane.record_start, end, length) {
                ready.push((track, (scene, recorded_slot(scene, clip))));
            }
        }
        if !ready.is_empty() {
            self.record.prepared.extend(ready);
            self.rebuild_graph();
        }
    }

    /// Make the clip of a slot recording from `start` to `end` ticks, `length`
    /// ticks long. Give `None` without a note.
    fn recorded_slot_clip(
        &self,
        track: TrackId,
        start: f64,
        end: f64,
        length: f64,
    ) -> Option<MidiClip> {
        let events = self.record.slots.get(&track)?;
        let events = early_notes_at_start(events, start, EARLY_NOTE_TICKS);
        self.recorded_clip(&events, (start, end), length, true)
            .filter(|clip| !clip.notes().is_empty())
    }

    /// The length in ticks of the slot recording of a track that runs, or
    /// `None` if the track does not record into a slot.
    pub fn slot_record_length(&self, track: TrackId) -> Option<f64> {
        let lane = self.session.get(&track)?;
        lane.recording?;
        Some((self.play_position() - lane.record_start).max(0.0))
    }

    /// The beats of the count-in that are left (3, 2, 1 at the end), or 0
    /// when no count-in runs.
    pub fn count_in_beats(&self) -> u32 {
        self.record.count_in_beats
    }

    /// Keep an event of a recording until the recording ends.
    pub(super) fn add_recorded(&mut self, track: TrackId, event: RecordedEvent) {
        if event.slot {
            // A recording that waits also takes the events: the first note can come early.
            (self.record.slots.entry(track).or_default()).push(event);
        }
        if event.step {
            let record = &mut self.record;
            record.step_count += 1;
            if record.step_events.len() == STEP_EVENTS {
                record.step_events.pop_front();
            }
            record
                .step_events
                .push_back((record.step_count, track, event.event));
            return;
        }
        if event.captured {
            if self.record.overdub
                && self.track_records(track)
                && let MidiEvent::Control { kind, value } = event.event
            {
                self.overdub_timeline_control(track, event.tick, kind, value);
            }
            let events = self.record.captured.entry(track).or_default();
            // A jump back (a loop wrap or a locate) starts a new pass: the old pass goes away.
            if events
                .last()
                .is_some_and(|last| event.tick + 1.0 < last.tick)
            {
                events.clear();
            }
            if events.len() >= CAPTURE_EVENTS {
                events.drain(..CAPTURE_EVENTS / 2);
            }
            events.push(event);
            return;
        }
        if let Some((slot, position)) = event.overdub {
            // The engine can report some events after the end of the overdub.
            if self.record.overdub || self.clip_overdub() == Some((track, slot)) {
                self.overdub_event(track, slot, position, event.event);
            }
            return;
        }
        if !event.slot && self.timeline.recording && self.track_records(track) {
            (self.record.takes.entry(track).or_default()).push(event);
        }
    }

    /// Give the events that the keys track and the armed tracks played while the transport
    /// stopped, with numbers after `after`, oldest first. Each event has its
    /// number: the next call gives the events after it.
    pub fn step_events(&self, after: u64) -> impl Iterator<Item = (u64, TrackId, MidiEvent)> + '_ {
        self.record
            .step_events
            .iter()
            .filter(move |(number, ..)| *number > after)
            .copied()
    }

    /// Give the slots (track, scene index) that got a recorded clip since the
    /// last call, the oldest first. The window opens the last one in the clip editor.
    pub fn take_recorded_slots(&mut self) -> Vec<(TrackId, usize)> {
        std::mem::take(&mut self.record.recorded)
    }

    /// Make the clip of a slot recording that ended, put it into its slot and play it.
    pub(super) fn finish_recording(&mut self, track: TrackId, finished: FinishedRecording) {
        self.use_recording(track, finished);
        // Without a clip, the transport of a silent grid stops now.
        self.send(Command::RecordingTaken(track));
    }

    fn use_recording(&mut self, track: TrackId, finished: FinishedRecording) {
        let clip = self
            .recorded_slot_clip(track, finished.start, finished.end, finished.length)
            .filter(|clip| clip.length() >= 1.0);
        let prepared = self.record.prepared.remove(&track).is_some();
        self.forget_slot_record(track);
        let Some(clip) = clip else {
            self.notice(
                NoticeKind::Info,
                format!(
                    "Track {track}, line {}: no notes came, so there is no new clip.",
                    finished.slot + 1
                ),
            );
            if prepared {
                self.rebuild_graph();
            }
            return;
        };
        let count = clip.notes().len();
        let slot = recorded_slot(finished.slot, clip);
        if self.project.slot(track, finished.slot).is_none() {
            self.checkpoint("Record MIDI", None);
        }
        if self.project.slot(track, finished.slot).is_some()
            || self
                .project
                .set_slot(track, finished.slot, Some(slot))
                .is_none()
        {
            self.notice(
                NoticeKind::Error,
                format!("Track {track}: the slot of the recording is not free."),
            );
            return;
        }
        self.notice(
            NoticeKind::Info,
            format!("Track {track}: recorded {count} notes."),
        );
        self.record.recorded.push((track, finished.slot));
        self.rebuild_graph_with_edits(&[(track, finished.slot)]);
        if self.settings.playing {
            // The clip continues at the recording end: its loop starts there. The
            // engine started it already if the provisional clip was there.
            self.send(Command::PlaySlotFrom(track, finished.slot, finished.end));
        }
    }

    /// Make a clip of `length` ticks from recorded events from `start` to `end`
    /// ticks, with the recording quantization. Give `None` if the range has no notes and no controller values.
    fn recorded_clip(
        &self,
        events: &[RecordedEvent],
        (start, end): (f64, f64),
        length: f64,
        looped: bool,
    ) -> Option<MidiClip> {
        let notes = notes_from_recording(events, start, end);
        let controls = controls_from_recording(events, start, end);
        if notes.is_empty() && controls.is_empty() {
            return None;
        }
        let mut clip = MidiClip::new(notes, length, looped).with_controls(controls);
        if let Some(step) = self.record_step() {
            clip = clip.quantized(step);
        }
        Some(clip)
    }

    // --- Arrangement recording ---

    /// Start to record the MIDI input of the armed MIDI tracks for the
    /// arrangement, or of the keys track with no armed track.
    pub(super) fn start_midi_take(&mut self) {
        self.record.takes.clear();
        self.record.pass_start.clear();
        self.record.take_start = self.play_position();
        self.record.last_position = self.play_position();
        self.record.wrapped = false;
        self.send(Command::SetRecordMidi(true));
    }

    /// Follow the transport position during the arrangement recording: find a loop wrap.
    pub(super) fn follow_take_position(&mut self, position: f64) {
        if !self.timeline.recording {
            return;
        }
        if position + 1e-6 < self.record.last_position {
            self.record.wrapped = true;
            // The events of the new pass can come before the wrap is known:
            // they are the last events with a tick near the new position.
            let before = self.record.last_position;
            for (track, events) in &self.record.takes {
                let new_pass = events
                    .iter()
                    .rev()
                    .take_while(|e| e.tick <= position + 1.0 && e.tick + 1.0 < before)
                    .count();
                self.record
                    .pass_start
                    .insert(*track, events.len() - new_pass);
            }
        }
        self.record.last_position = position;
    }

    /// End the MIDI part of the arrangement recording with no clips.
    pub(super) fn cancel_midi_take(&mut self) {
        self.record.takes.clear();
        self.send(Command::SetRecordMidi(false));
    }

    /// End the MIDI part of the arrangement recording: put a clip on each track with events.
    ///
    /// `end` is the transport position at the end. After a loop wrap, the
    /// clips cover the loop range: the notes of all passes come together, or
    /// only the notes of the last pass (see [`Controller::set_loop_record_all_passes`]).
    pub(super) fn end_midi_take(&mut self, end: f64) {
        self.send(Command::SetRecordMidi(false));
        let takes = std::mem::take(&mut self.record.takes);
        let (start, end) = if self.record.wrapped && self.settings.loop_enabled {
            let range = self.settings.loop_range;
            (range.start(), range.end())
        } else {
            (self.record.take_start, end)
        };
        if end - start < MIN_CLIP_TICKS {
            return;
        }
        let map = self.tempo_timeline_48k();
        let mut ids: Vec<TrackId> = takes.keys().copied().collect();
        ids.sort();
        for track in ids {
            let first = if !self.project.song().last_pass_only {
                0
            } else {
                self.record.pass_start.get(&track).copied().unwrap_or(0)
            };
            let events = &takes[&track][first..];
            let Some(clip) = self.recorded_clip(events, (start, end), end - start, false) else {
                continue;
            };
            let count = clip.notes().len();
            self.checkpoint("Record MIDI", None);
            self.project.clear_range(track, start, end, &map);
            let content = TimelineContent::Midi(MidiArrangementClip {
                clip: Arc::new(clip),
                start,
                length: end - start,
                offset: 0.0,
            });
            if let Some(id) = self.project.add_clip(track, "Rec", None, content)
                && let Some((_, recorded)) = self.project.clip(id)
            {
                // Each recording also keeps its clip in a take lane for comping.
                let recorded = recorded.clone();
                self.project.add_take(track, &[recorded]);
            }
            self.notice(
                NoticeKind::Info,
                format!("Track {track}: recorded {count} notes in the arrangement."),
            );
        }
        self.rebuild_graph();
    }

    // --- Overdub ---

    /// Tell if the overdub is on.
    pub fn overdub(&self) -> bool {
        self.record.overdub
    }

    /// Record the MIDI input of the armed tracks into the session clips that
    /// play, or stop it. With no armed MIDI track, the keys track records.
    pub fn set_overdub(&mut self, on: bool) {
        self.record.overdub = on;
        self.send(Command::SetOverdub(on));
        self.sync_keys();
        if !on {
            self.close_overdub_notes(|_| true);
        }
    }

    /// End the open overdub notes of the tracks that `of` accepts, and put all
    /// waiting content into the clips.
    pub(super) fn close_overdub_notes(&mut self, of: impl Fn(TrackId) -> bool) {
        // Notes that did not end get one grid step, or one sixteenth note.
        let length = self.record_step().unwrap_or(240.0);
        let open: Vec<((TrackId, u8), OpenNote)> = self
            .record
            .open
            .extract_if(|(track, _), _| of(*track))
            .collect();
        for ((track, pitch), (slot, start, velocity)) in open {
            let note = Note {
                start,
                length,
                pitch,
                velocity,
                chance: sounder_model::FULL_CHANCE,
                ..Default::default()
            };
            self.record
                .pending
                .entry((track, slot))
                .or_default()
                .0
                .push(note);
        }
        self.apply_overdub();
    }

    /// Move the slot indices of the overdub content that waits after a change
    /// of the scene rows (see [`super::scenes::scene_map`]).
    pub(super) fn remap_overdub_content(&mut self, map: &[Option<usize>]) {
        let new = |slot: usize| map.get(slot).copied().flatten();
        let record = &mut self.record;
        record.pending = std::mem::take(&mut record.pending)
            .into_iter()
            .filter_map(|((track, slot), content)| Some(((track, new(slot)?), content)))
            .collect();
        record.prepared = std::mem::take(&mut record.prepared)
            .into_iter()
            .filter_map(|(track, (slot, clip))| Some((track, (new(slot)?, clip))))
            .collect();
        record.open = std::mem::take(&mut record.open)
            .into_iter()
            .filter_map(|(key, (slot, at, velocity))| Some((key, (new(slot)?, at, velocity))))
            .collect();
    }

    /// Keep an event of the overdub: a note goes to the clip when it ends.
    fn overdub_event(&mut self, track: TrackId, slot: usize, position: f64, event: MidiEvent) {
        let Some(length) = self
            .project
            .slot(track, slot)
            .and_then(|s| s.clip.midi())
            .map(|clip| clip.length())
        else {
            return;
        };
        match event {
            MidiEvent::NoteOn { pitch, velocity } => {
                self.record
                    .open
                    .insert((track, pitch), (slot, position, velocity));
            }
            MidiEvent::NoteOff { pitch, .. } => {
                let Some((slot, start, velocity)) = self.record.open.remove(&(track, pitch)) else {
                    return;
                };
                // A note over the loop end of the clip: the clip keeps it up to its end.
                let mut end = position;
                if end < start {
                    end += length;
                }
                let note = Note {
                    start,
                    length: (end - start).max(1.0),
                    pitch,
                    velocity,
                    chance: sounder_model::FULL_CHANCE,
                    ..Default::default()
                };
                self.record
                    .pending
                    .entry((track, slot))
                    .or_default()
                    .0
                    .push(note);
            }
            MidiEvent::Control { kind, value } => {
                let point = ControlPoint {
                    tick: position,
                    kind,
                    value,
                };
                self.record
                    .pending
                    .entry((track, slot))
                    .or_default()
                    .1
                    .push(point);
            }
        }
    }

    /// Keep a controller value of the overdub for the timeline MIDI clip of
    /// `track` at `tick`, if one is there. Nothing happens else.
    fn overdub_timeline_control(
        &mut self,
        track: TrackId,
        tick: f64,
        kind: ControlKind,
        value: u16,
    ) {
        let Some(model) = self.project.track(track) else {
            return;
        };
        let Some((id, content)) = model.clips.iter().find_map(|clip| match &clip.content {
            TimelineContent::Midi(midi)
                if tick >= midi.start && tick < midi.start + midi.length =>
            {
                let (_, content) = midi.clip.loop_position(tick - midi.start + midi.offset);
                Some((clip.id, content))
            }
            _ => None,
        }) else {
            return;
        };
        self.record
            .pending_timeline
            .entry(id)
            .or_default()
            .push(ControlPoint {
                tick: content,
                kind,
                value,
            });
    }

    /// Put the overdub content into the clips some times each second.
    pub(super) fn overdub_tick(&mut self) {
        let waiting = !self.record.pending.is_empty() || !self.record.pending_timeline.is_empty();
        if waiting && self.record.last_update.elapsed() >= OVERDUB_INTERVAL {
            self.apply_overdub();
        }
    }

    /// Put the waiting overdub content into the slot clips. The clips continue to play.
    fn apply_overdub(&mut self) {
        self.record.last_update = Instant::now();
        let pending: Vec<((TrackId, usize), OverdubContent)> =
            self.record.pending.drain().collect();
        let timeline: Vec<(ClipId, Vec<ControlPoint>)> =
            self.record.pending_timeline.drain().collect();
        if pending.is_empty() && timeline.is_empty() {
            return;
        }
        self.checkpoint("Overdub", Some("overdub"));
        for (id, controls) in &timeline {
            self.project.change_clip(*id, |clip| {
                if let TimelineContent::Midi(midi) = &mut clip.content {
                    let mut all = midi.clip.controls().to_vec();
                    all.extend_from_slice(controls);
                    midi.clip = Arc::new(midi.clip.with_controls(all));
                }
            });
        }
        if pending.is_empty() {
            self.rebuild_graph();
            return;
        }
        let step = self.record_step();
        let mut edited = Vec::new();
        for ((track, slot), (notes, controls)) in pending {
            let Some(old) = self.project.slot(track, slot).and_then(|s| s.clip.midi()) else {
                continue;
            };
            let length = old.length();
            let added = notes.into_iter().map(|note| {
                let start = match step {
                    Some(step) => (note.start / step).round() * step,
                    None => note.start,
                };
                Note {
                    start: start % length,
                    ..note
                }
            });
            let mut all_notes = old.notes().to_vec();
            all_notes.extend(added);
            let mut all_controls = old.controls().to_vec();
            all_controls.extend(controls);
            let clip = old.with_notes(all_notes).with_controls(all_controls);
            if let Some(model) = self.project.slot_mut(track, slot) {
                model.clip = SlotClip::Midi(Arc::new(clip));
                edited.push((track, slot));
            }
        }
        self.rebuild_graph_with_edits(&edited);
    }

    // --- Capture MIDI ---

    /// Tell if a track has notes for "Capture MIDI".
    pub fn can_capture(&self) -> bool {
        self.record.captured.values().any(|events| {
            events
                .iter()
                .any(|e| matches!(e.event, MidiEvent::NoteOn { .. }))
        })
    }

    /// Give the name of the next capture clip: "Capture 1", "Capture 2" and so on.
    fn next_capture_name(&mut self) -> String {
        let song = self.project.song_mut();
        song.captures += 1;
        format!("Capture {}", song.captures)
    }

    /// Make arrangement clips of the notes that the user played with
    /// no recording on ("Capture MIDI"). The clips start and end on bar lines
    /// of the played range. Give the IDs of the new clips.
    ///
    /// # Errors
    ///
    /// Gives a message if no track played notes.
    pub fn capture_midi(&mut self) -> Result<Vec<ClipId>, String> {
        let captured = std::mem::take(&mut self.record.captured);
        let signature = self.settings.time_signature;
        let bar = f64::from(signature.ticks_per_bar());
        let mut made = Vec::new();
        for (track, events) in captured {
            if self.project.track(track).is_none_or(|t| !t.is_midi()) {
                continue;
            }
            let notes: Vec<f64> = events
                .iter()
                .filter(|e| matches!(e.event, MidiEvent::NoteOn { .. }))
                .map(|e| e.tick)
                .collect();
            let (Some(first), Some(last)) = (notes.first(), events.last()) else {
                continue;
            };
            let start = (first / bar).floor() * bar;
            let end = ((last.tick + 1.0) / bar).ceil().max(start / bar + 1.0) * bar;
            if let Some(clip) = self.recorded_clip(&events, (start, end), end - start, true) {
                made.push((track, start, end, clip));
            }
        }
        if made.is_empty() {
            return Err(
                "No notes to capture: select a MIDI track and play while the transport runs."
                    .into(),
            );
        }
        self.checkpoint("Capture MIDI", None);
        let mut ids = Vec::new();
        let map = self.tempo_timeline_48k();
        for (track, start, end, clip) in made {
            self.project.clear_range(track, start, end, &map);
            let content = TimelineContent::Midi(MidiArrangementClip {
                clip: Arc::new(clip),
                start,
                length: end - start,
                offset: 0.0,
            });
            let name = self.next_capture_name();
            ids.extend(self.project.add_clip(track, name, None, content));
        }
        self.rebuild_graph();
        Ok(ids)
    }

    /// Make a looped clip in a slot of the notes that a track played with
    /// no recording on ("Capture MIDI" into a slot). The clip has whole
    /// bars from the bar of the first note. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot is not empty, the track is not a MIDI
    /// track, or the track played no notes.
    pub fn capture_midi_to_slot(&mut self, track: TrackId, scene: usize) -> Result<(), String> {
        self.check_slot(track, scene)?;
        self.require_midi_track(track)?;
        if self.project.slot(track, scene).is_some() {
            return Err(format!(
                "The slot of track {track} in scene {} is not empty.",
                scene + 1
            ));
        }
        let bar = f64::from(self.play_signature().ticks_per_bar());
        let events = self
            .record
            .captured
            .get(&track)
            .cloned()
            .unwrap_or_default();
        let first = events
            .iter()
            .find(|e| matches!(e.event, MidiEvent::NoteOn { .. }))
            .map(|e| e.tick);
        let (Some(first), Some(last)) = (first, events.last()) else {
            return Err(format!(
                "Track {track} has no notes to capture. Select it and play first."
            ));
        };
        let start = (first / bar).floor() * bar;
        let end = ((last.tick + 1.0) / bar).ceil().max(start / bar + 1.0) * bar;
        let clip = self
            .recorded_clip(&events, (start, end), end - start, true)
            .ok_or_else(|| format!("Track {track} has no notes to capture."))?;
        self.record.captured.remove(&track);
        self.checkpoint("Capture MIDI", None);
        let name = self.next_capture_name();
        let slot = SlotModel::new(name, None, SlotClip::Midi(Arc::new(clip)));
        let _ = self.project.set_slot(track, scene, Some(slot));
        self.rebuild_graph();
        Ok(())
    }

    // --- Timeline ---

    /// Copy the MIDI clip of a slot to the timeline of its track, from the start of a bar.
    ///
    /// The timeline clip plays the content `repeats` times.
    ///
    /// # Errors
    ///
    /// Gives a message if the slot has no MIDI clip.
    pub fn put_on_timeline(
        &mut self,
        track: TrackId,
        scene: usize,
        bar: u64,
        repeats: u32,
    ) -> Result<(), String> {
        let clip = self
            .project
            .slot(track, scene)
            .and_then(|slot| slot.clip.midi())
            .cloned()
            .ok_or_else(|| {
                format!(
                    "The slot of track {track} in scene {} has no MIDI clip.",
                    scene + 1
                )
            })?;
        let start = sounder_core::time::bar_to_ticks(bar, self.settings.time_signature);
        let length = clip.length() * f64::from(repeats.max(1));
        let name = self
            .project
            .slot(track, scene)
            .map_or_else(String::new, |slot| slot.name.clone());
        self.checkpoint("Put on timeline", None);
        let content = TimelineContent::Midi(MidiArrangementClip {
            clip,
            start,
            length,
            offset: 0.0,
        });
        self.notice(
            NoticeKind::Info,
            format!("Put '{name}' on the timeline at bar {bar}."),
        );
        self.project.add_clip(track, name, None, content);
        self.rebuild_graph();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use sounder_engine::{LoopRange, Quantization};
    use sounder_model::{Note, SlotClip, SlotModel};

    use super::*;
    use crate::controller::{NewTrack, offline_controller};

    fn event(tick: f64, event: MidiEvent, overdub: Option<(usize, f64)>) -> RecordedEvent {
        RecordedEvent {
            tick,
            event,
            overdub,
            captured: false,
            step: false,
            slot: false,
        }
    }

    fn on(pitch: u8) -> MidiEvent {
        MidiEvent::NoteOn {
            pitch,
            velocity: 90,
        }
    }

    fn off(pitch: u8) -> MidiEvent {
        MidiEvent::note_off(pitch)
    }

    #[test]
    fn overdub_records_controls_into_the_timeline_clip() {
        let mut controller = offline_controller();
        let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
        let id = controller
            .insert_timeline_midi_clip(track, 3_840.0, 3_840.0)
            .unwrap();
        controller.set_overdub(true);
        let captured = |tick, value| RecordedEvent {
            captured: true,
            ..super::tests::event(
                tick,
                MidiEvent::Control {
                    kind: ControlKind::Cc(1),
                    value,
                },
                None,
            )
        };
        // Before the clip: no clip takes the value.
        controller.add_recorded(track, captured(100.0, 10));
        controller.add_recorded(track, captured(4_000.0, 64));
        controller.set_overdub(false);
        let (_, clip) = controller.project.clip(id).unwrap();
        let TimelineContent::Midi(midi) = &clip.content else {
            panic!("a MIDI clip");
        };
        let controls = midi.clip.controls();
        assert_eq!(controls.len(), 1);
        assert_eq!((controls[0].tick, controls[0].value), (160.0, 64));
    }

    #[test]
    fn step_events_are_numbered_and_capture_goes_to_a_slot() {
        let mut controller = offline_controller();
        let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
        controller.add_scene("one");
        let step = |event| RecordedEvent {
            step: true,
            ..super::tests::event(0.0, event, None)
        };
        controller.add_recorded(track, step(on(60)));
        controller.add_recorded(track, step(off(60)));
        let events: Vec<_> = controller.step_events(0).collect();
        assert_eq!(events, [(1, track, on(60)), (2, track, off(60))]);
        assert_eq!(
            controller.step_events(1).count(),
            1,
            "only the newer events"
        );

        // Notes played while the transport ran go into an empty slot.
        let captured = |tick, event| RecordedEvent {
            captured: true,
            ..super::tests::event(tick, event, None)
        };
        controller.add_recorded(track, captured(4_000.0, on(62)));
        controller.add_recorded(track, captured(4_400.0, off(62)));
        controller.capture_midi_to_slot(track, 0).unwrap();
        let clip = controller
            .project
            .slot(track, 0)
            .unwrap()
            .clip
            .midi()
            .unwrap();
        assert_eq!(clip.length(), 3_840.0, "one bar");
        assert!(clip.looped);
        assert_eq!(clip.notes()[0].pitch, 62);
        assert!(
            controller.capture_midi_to_slot(track, 0).is_err(),
            "the slot is full"
        );
    }

    #[test]
    fn overdub_adds_notes_to_the_slot_clip() {
        let mut controller = offline_controller();
        let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
        controller.add_scene("one");
        let clip = MidiClip::new(Vec::new(), 1_920.0, true);
        let slot = SlotModel::new("loop", None, SlotClip::Midi(Arc::new(clip)));
        controller.project.set_slot(track, 0, Some(slot)).unwrap();
        controller.set_record_quantization(Quantization::None);
        controller.set_overdub(true);
        // A note over the loop end: it starts at clip tick 1800, ends after the
        // wrap at 100, and the clip keeps it up to its end.
        controller.add_recorded(track, event(5_000.0, on(60), Some((0, 1_800.0))));
        controller.add_recorded(track, event(5_220.0, off(60), Some((0, 100.0))));
        // A note that does not end before the overdub stops gets one sixteenth note.
        controller.add_recorded(track, event(5_300.0, on(64), Some((0, 500.0))));
        controller.set_overdub(false);
        let clip = controller
            .project
            .slot(track, 0)
            .unwrap()
            .clip
            .midi()
            .unwrap();
        let notes: Vec<(f64, f64, u8)> = clip
            .notes()
            .iter()
            .map(|n| (n.start, n.length, n.pitch))
            .collect();
        assert_eq!(notes, [(500.0, 240.0, 64), (1_800.0, 120.0, 60)]);
        assert_eq!(controller.undo().unwrap(), "Overdub");
    }

    #[test]
    fn arrangement_take_makes_a_timeline_clip() {
        let mut controller = offline_controller();
        let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
        controller.set_record_quantization(Quantization::None);
        controller.settings.position = 960.0;
        controller.set_armed(track, true).unwrap();
        controller.timeline.recording = true;
        controller.start_midi_take();
        controller.add_recorded(track, event(1_000.0, on(60), None));
        controller.add_recorded(track, event(1_500.0, off(60), None));
        controller.follow_take_position(2_000.0);
        controller.timeline.recording = false;
        controller.end_midi_take(2_880.0);
        let model = controller.project.track(track).unwrap();
        let TimelineContent::Midi(clip) = &model.clips[0].content else {
            panic!("a MIDI clip");
        };
        assert_eq!((clip.start, clip.length), (960.0, 1_920.0));
        assert_eq!(
            clip.clip.notes(),
            [Note {
                start: 40.0,
                length: 500.0,
                pitch: 60,
                velocity: 90,
                chance: sounder_model::FULL_CHANCE,
                ..Default::default()
            }]
        );
    }

    #[test]
    fn loop_record_puts_all_passes_in_the_loop_range() {
        let mut controller = offline_controller();
        let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
        controller.set_record_quantization(Quantization::None);
        controller.settings.loop_enabled = true;
        controller.settings.loop_range = LoopRange::new(0.0, 3_840.0).unwrap();
        controller.settings.position = 0.0;
        controller.set_armed(track, true).unwrap();
        controller.timeline.recording = true;
        controller.start_midi_take();
        controller.add_recorded(track, event(100.0, on(60), None));
        controller.add_recorded(track, event(200.0, off(60), None));
        controller.follow_take_position(3_800.0);
        // The loop wraps: the second pass adds a note.
        controller.follow_take_position(40.0);
        controller.add_recorded(track, event(1_000.0, on(62), None));
        controller.add_recorded(track, event(1_100.0, off(62), None));
        controller.timeline.recording = false;
        controller.end_midi_take(1_200.0);
        let model = controller.project.track(track).unwrap();
        let TimelineContent::Midi(clip) = &model.clips[0].content else {
            panic!("a MIDI clip");
        };
        assert_eq!((clip.start, clip.length), (0.0, 3_840.0));
        let pitches: Vec<u8> = clip.clip.notes().iter().map(|n| n.pitch).collect();
        assert_eq!(pitches, [60, 62]);
    }

    #[test]
    fn cancel_of_a_slot_record_from_stop_stops_again() {
        let mut controller = offline_controller();
        let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
        controller.add_scene("");
        controller.set_count_in(1);
        controller.record_slot(track, 0).unwrap();
        assert!(!controller.project.track(track).unwrap().armed);
        assert_eq!(controller.record.started_transport, [track]);
        controller.cancel_slot_record(track);
        assert!(controller.record.started_transport.is_empty());
        assert_eq!(controller.slot_record_length(track), None);
    }

    #[test]
    fn loop_record_can_keep_only_the_last_pass() {
        let mut controller = offline_controller();
        let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
        controller.set_record_quantization(Quantization::None);
        controller.set_loop_record_all_passes(false);
        controller.settings.loop_enabled = true;
        controller.settings.loop_range = LoopRange::new(0.0, 3_840.0).unwrap();
        controller.set_armed(track, true).unwrap();
        controller.timeline.recording = true;
        controller.start_midi_take();
        controller.add_recorded(track, event(100.0, on(60), None));
        controller.add_recorded(track, event(200.0, off(60), None));
        controller.follow_take_position(3_800.0);
        controller.follow_take_position(40.0);
        controller.add_recorded(track, event(1_000.0, on(62), None));
        controller.add_recorded(track, event(1_100.0, off(62), None));
        controller.timeline.recording = false;
        controller.end_midi_take(1_200.0);
        let model = controller.project.track(track).unwrap();
        let TimelineContent::Midi(clip) = &model.clips[0].content else {
            panic!("a MIDI clip");
        };
        let pitches: Vec<u8> = clip.clip.notes().iter().map(|n| n.pitch).collect();
        assert_eq!(pitches, [62], "only the last pass");
    }

    #[test]
    fn a_stop_in_the_count_in_cancels_the_arrangement_recording() {
        let mut controller = offline_controller();
        let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
        controller.set_armed(track, true).unwrap();
        controller.timeline.recording = true;
        controller.start_midi_take();
        controller.add_recorded(track, event(100.0, on(60), None));
        controller.record.count_in_beats = 3;
        controller.stop();
        assert!(!controller.timeline.recording);
        assert!(controller.record.takes.is_empty());
        assert!(controller.project.track(track).unwrap().clips.is_empty());
        assert_eq!(controller.take_located(), None, "the start marker stays");
    }

    #[test]
    fn jumps_give_their_position_one_time() {
        let mut controller = offline_controller();
        assert_eq!(controller.take_located(), None);
        controller.locate(-5.0);
        assert_eq!(controller.take_located(), Some(0.0));
        controller.locate_bar(3);
        assert_eq!(controller.settings().position, 7_680.0);
        assert_eq!(controller.take_located(), Some(7_680.0));
        assert_eq!(controller.take_located(), None);
        // The first stop keeps the place, the second one goes to the start.
        controller.settings.playing = true;
        controller.stop();
        assert_eq!(controller.take_located(), None);
        controller.settings.playing = false;
        controller.stop();
        assert_eq!(controller.take_located(), Some(0.0));
    }
}
