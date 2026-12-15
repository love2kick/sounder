//! The Session view in the audio thread: clip slots, launches and stops.
//!
//! Each track has one [`SessionLane`]. A press, a release or a stop makes a
//! pending action. The action waits for the next step of the launch grid and
//! fires at the first sample at or after that tick, the same rule as the
//! metronome beats. Thus a launch is exact to the sample.
//!
//! Rules (as in Ableton Live):
//!
//! - One session clip plays on each track at a time. A launch stops the clip
//!   that plays on the track.
//! - A launch takes the track away from the arrangement: the arrangement clip
//!   fades out. "Back to arrangement" stops the session clips and fades the
//!   arrangement clips in again.
//! - A press on an empty slot stops the track.
//! - A launch with the transport stopped starts the transport and the clip at once.
//! - A transport stop stops all session clips and clears the pending actions.
//! - A transport jump (locate, loop wrap, tempo change) moves a pending action
//!   to the next grid step after the new position.
//!
//! A slot holds an audio clip or a MIDI clip. A MIDI clip gives note events to
//! the instrument of the track. Recording into an empty slot of a MIDI track
//! starts and ends at grid steps too. The engine sends the recorded notes to
//! the UI thread, which makes the clip (see [`FinishedRecording`]).

use sounder_dsp::SmoothedValue;
use sounder_model::{ClipParams, LaunchMode, SlotClip, TrackModel};

use crate::clip::{ClipPlayer, TransportFrame};
use crate::midi::NoteBuffer;
use crate::midi_player::MidiPlayer;
use crate::mixer::continued;

/// The fade of the arrangement clip when a session clip takes the track, in seconds.
const ARRANGEMENT_FADE_SECONDS: f32 = 0.004;

/// The tolerance in ticks for float errors in grid positions.
const GRID_EPSILON: f64 = 1e-6;

/// An action that waits for the launch grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Queued {
    /// Launch the clip in this slot (scene index).
    Launch(usize),
    /// Stop the session clip of the track.
    Stop,
    /// Start to record into this slot (scene index).
    Record(usize),
    /// End the recording.
    EndRecord,
}

/// The session state of a track, for the user.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaneStatus {
    /// The slot (scene index) that plays, or `None`.
    pub playing: Option<usize>,
    /// The action that waits for the launch grid, or `None`.
    pub queued: Option<Queued>,
    /// Tells if the track plays its arrangement clip.
    pub arrangement: bool,
    /// The slot (scene index) that records, or `None`.
    pub recording: Option<usize>,
    /// The launch position of the slot that plays, in ticks.
    pub since: f64,
    /// The transport position of the last start or stop of a slot clip, in ticks.
    pub changed_at: f64,
}

/// A recording that ended. The UI thread makes the clip from the recorded notes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FinishedRecording {
    /// The slot (scene index).
    pub slot: usize,
    /// The transport position of the recording start in ticks.
    pub start: f64,
    /// The transport position of the recording end in ticks.
    pub end: f64,
}

/// A recording in progress.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Recording {
    slot: usize,
    start: f64,
}

/// When a pending action fires.
#[derive(Debug, Clone, Copy, PartialEq)]
enum FireAt {
    /// At the next frame.
    Now,
    /// At the next grid step. The lane calculates it at the next frame.
    NextStep,
    /// At this tick. The value is valid for one transport generation.
    Tick(f64, u64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Pending {
    action: Queued,
    at: FireAt,
}

/// The play state of one slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VoiceState {
    Idle,
    Playing,
    /// The clip fades out after a stop.
    Releasing,
}

/// The player of a slot clip.
#[expect(
    clippy::large_enum_variant,
    reason = "a track has few slots, and a box would add an allocation for each slot"
)]
enum SlotPlayer {
    /// An audio clip with its settings from the model. A launch sets the start.
    Audio {
        player: ClipPlayer,
        base: ClipParams,
    },
    /// A MIDI clip.
    Midi(MidiPlayer),
}

impl SlotPlayer {
    /// Tell if both players use the same clip data.
    fn same_data(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Audio { player: a, .. }, Self::Audio { player: b, .. }) => {
                a.source().same_data(b.source())
            }
            (Self::Midi(a), Self::Midi(b)) => a.same_clip(b),
            _ => false,
        }
    }

    /// Start the clip at `tick`. A looped clip repeats until a stop.
    fn launch(&mut self, tick: f64) {
        match self {
            Self::Audio { player, base } => player.set_params(ClipParams {
                start: tick,
                loop_length: if base.looped { f64::INFINITY } else { 0.0 },
                ..*base
            }),
            Self::Midi(player) => player.launch(tick, f64::INFINITY),
        }
    }

    fn release(&mut self) {
        match self {
            Self::Audio { player, .. } => player.release(),
            Self::Midi(player) => player.release(),
        }
    }

    /// Give the content length in ticks at `samples_per_tick`, and tell if the content repeats.
    fn length(&self, samples_per_tick: f64) -> (f64, bool) {
        match self {
            Self::Audio { base, .. } => {
                (base.content_frames() as f64 / samples_per_tick, base.looped)
            }
            Self::Midi(player) => (player.clip().length(), player.clip().looped),
        }
    }

    /// Tell if the fade or the note ends after a release are complete.
    fn is_silent(&self) -> bool {
        match self {
            Self::Audio { player, .. } => player.is_silent(),
            Self::Midi(player) => player.is_quiet(),
        }
    }

    /// Tell if a clip that is not looped played to its end.
    fn has_ended(&self, transport: &TransportFrame) -> bool {
        match self {
            Self::Audio { player, .. } => player.has_ended(transport.samples_per_tick),
            Self::Midi(player) => player.has_ended(transport.position) && player.is_quiet(),
        }
    }

    /// Give the audio of the frame. A MIDI clip adds its note events to `notes`.
    fn next_frame(&mut self, transport: &TransportFrame, notes: &mut NoteBuffer) -> (f32, f32) {
        match self {
            Self::Audio { player, .. } => player.next_frame(transport),
            Self::Midi(player) => {
                player.next_frame(transport, notes);
                (0.0, 0.0)
            }
        }
    }

    /// Continue the full play state of `old`, with its launch position. Give
    /// `false` if `old` plays MIDI notes that this player cannot continue.
    fn take_play_state_from(&mut self, old: &Self) -> bool {
        match (self, old) {
            (Self::Audio { player, .. }, Self::Audio { player: old, .. }) => {
                player.take_play_state_from(old);
                true
            }
            (Self::Midi(player), Self::Midi(old)) => player.take_full_state_from(old),
            (_, Self::Midi(old)) => old.is_quiet(),
            _ => true,
        }
    }
}

/// One clip slot in the audio thread.
struct SlotNode {
    player: SlotPlayer,
    mode: LaunchMode,
    state: VoiceState,
}

/// The session clips of one track.
pub(crate) struct SessionLane {
    /// One entry for each scene.
    slots: Vec<Option<SlotNode>>,
    playing: Option<usize>,
    pending: Option<Pending>,
    /// The slot that the user holds in repeat mode.
    repeat: Option<usize>,
    recording: Option<Recording>,
    /// The last recording that ended, until the engine reports it.
    finished: Option<FinishedRecording>,
    arrangement: bool,
    arrangement_level: SmoothedValue,
    transport_playing: bool,
    /// The launch position of the slot that plays, in ticks.
    since: f64,
    /// The transport position of the last start or stop of a slot clip, in ticks.
    changed_at: f64,
    /// The transport position of the last frame, in ticks.
    position: f64,
    /// Tells if the status changed since the last report.
    dirty: bool,
}

impl SessionLane {
    /// Make the lane of a track. Call this in the UI thread: it allocates.
    ///
    /// An audio slot clip with a different sample rate is not in the lane.
    pub(crate) fn new(track: &TrackModel, sample_rate: u32) -> Self {
        let rate = sample_rate as f32;
        let slots = track
            .slots
            .iter()
            .map(|slot| {
                let slot = slot.as_ref()?;
                let player = match &slot.clip {
                    SlotClip::Audio(clip) => {
                        (clip.sample_rate == sample_rate).then(|| SlotPlayer::Audio {
                            player: ClipPlayer::new(clip.source.clone(), clip.params, rate),
                            base: clip.params,
                        })?
                    }
                    SlotClip::Midi(clip) => {
                        SlotPlayer::Midi(MidiPlayer::new(clip.clone(), 0.0, f64::INFINITY))
                    }
                };
                Some(SlotNode {
                    player,
                    mode: slot.mode,
                    state: VoiceState::Idle,
                })
            })
            .collect();
        let fade = SmoothedValue::ramp_samples_for(ARRANGEMENT_FADE_SECONDS, rate);
        Self {
            slots,
            playing: None,
            pending: None,
            repeat: None,
            recording: None,
            finished: None,
            arrangement: true,
            arrangement_level: SmoothedValue::new(1.0, fade),
            transport_playing: false,
            since: 0.0,
            changed_at: 0.0,
            position: 0.0,
            dirty: true,
        }
    }

    /// The state for the user.
    pub(crate) fn status(&self) -> LaneStatus {
        LaneStatus {
            playing: self.playing,
            queued: self.pending.map(|p| p.action),
            arrangement: self.arrangement,
            recording: self.recording.map(|r| r.slot),
            since: self.since,
            changed_at: self.changed_at,
        }
    }

    /// Give the recording that ended since the last call, or `None`.
    pub(crate) fn take_finished(&mut self) -> Option<FinishedRecording> {
        self.finished.take()
    }

    /// Keep a finished recording for the next report.
    pub(crate) fn keep_finished(&mut self, finished: FinishedRecording) {
        self.finished = Some(finished);
    }

    /// The slot (scene index) that records now, or `None`.
    pub(crate) fn recording_slot(&self) -> Option<usize> {
        self.recording.map(|r| r.slot)
    }

    /// Give the slot that plays and the position in its content in ticks, or `None`.
    ///
    /// The position counts from the launch. A looped clip starts again at its
    /// content length. The clip envelopes of the slot use this position.
    pub(crate) fn playing_phase(
        &self,
        position: f64,
        samples_per_tick: f64,
    ) -> Option<(usize, f64)> {
        let slot = self.playing?;
        let node = self.slots.get(slot)?.as_ref()?;
        let elapsed = position - self.since;
        if node.state != VoiceState::Playing || elapsed < 0.0 {
            return None;
        }
        let (length, looped) = node.player.length(samples_per_tick);
        let phase = if looped && length > 0.0 {
            elapsed % length
        } else {
            elapsed
        };
        Some((slot, phase))
    }

    /// Tell if the track plays its arrangement clip.
    pub(crate) fn is_arrangement(&self) -> bool {
        self.arrangement
    }

    /// Give the status if it changed since the last call. `report` gives `false`
    /// if it cannot take the status now: then the next call tries again.
    pub(crate) fn report_change(&mut self, report: impl FnOnce(LaneStatus) -> bool) {
        if self.dirty && report(self.status()) {
            self.dirty = false;
        }
    }

    /// Continue the play state of `old` after a graph swap. Does not allocate.
    ///
    /// The slots match by their clip data, so a new or removed scene does not
    /// stop a clip that plays. Give `false` if `old` played MIDI notes that
    /// this lane cannot continue: then the caller must end the notes in the
    /// instrument.
    pub(crate) fn take_state_from(&mut self, old: &SessionLane) -> bool {
        self.arrangement = old.arrangement;
        self.arrangement_level = continued(
            old.arrangement_level,
            if old.arrangement { 1.0 } else { 0.0 },
        );
        self.transport_playing = old.transport_playing;
        self.since = old.since;
        self.changed_at = old.changed_at;
        self.position = old.position;
        self.dirty = true;

        let map = |index: Option<usize>| index.and_then(|i| self.matching_slot(old, i));
        let playing = map(old.playing);
        let repeat = map(old.repeat);
        let pending = old.pending.and_then(|p| match p.action {
            Queued::Stop | Queued::EndRecord | Queued::Record(_) => Some(p),
            Queued::Launch(i) => map(Some(i)).map(|j| Pending {
                action: Queued::Launch(j),
                ..p
            }),
        });

        let mut kept_notes = true;
        for (index, old_slot) in old.slots.iter().enumerate() {
            let Some(old_node) = old_slot.as_ref().filter(|n| n.state != VoiceState::Idle) else {
                continue;
            };
            match self
                .matching_slot(old, index)
                .and_then(|j| self.slots[j].as_mut())
            {
                Some(node) => {
                    kept_notes &= node.player.take_play_state_from(&old_node.player);
                    node.state = old_node.state;
                }
                None => {
                    if let SlotPlayer::Midi(player) = &old_node.player {
                        kept_notes &= player.is_quiet();
                    }
                }
            }
        }
        self.playing = playing;
        self.repeat = repeat;
        self.pending = pending;
        self.recording = old.recording;
        self.finished = old.finished;
        kept_notes
    }

    /// Give the index of the slot in this lane with the same audio data as slot `index` of `old`.
    fn matching_slot(&self, old: &SessionLane, index: usize) -> Option<usize> {
        let player = &old.slots.get(index)?.as_ref()?.player;
        // The same index first: two slots can use the same data.
        let same = |j: usize| {
            self.slots
                .get(j)
                .and_then(Option::as_ref)
                .is_some_and(|n| n.player.same_data(player))
        };
        if same(index) {
            return Some(index);
        }
        (0..self.slots.len()).find(|&j| same(j))
    }

    /// Change the launch mode of a slot. Give `false` if the slot is empty.
    pub(crate) fn set_mode(&mut self, slot: usize, mode: LaunchMode) -> bool {
        match self.slots.get_mut(slot).and_then(Option::as_mut) {
            Some(node) => {
                node.mode = mode;
                true
            }
            None => false,
        }
    }

    /// Handle a press on a slot. `now` fires the action at the next frame.
    ///
    /// A press on the slot that records ends the recording. A press on a slot
    /// that waits to record cancels the recording.
    pub(crate) fn press(&mut self, slot: usize, now: bool) {
        if self.recording_slot() == Some(slot) {
            self.request(Queued::EndRecord, now);
            return;
        }
        if self.pending.map(|p| p.action) == Some(Queued::Record(slot)) {
            self.pending = None;
            self.dirty = true;
            return;
        }
        let Some(mode) = self
            .slots
            .get(slot)
            .and_then(Option::as_ref)
            .map(|n| n.mode)
        else {
            self.request(Queued::Stop, now);
            return;
        };
        match mode {
            LaunchMode::Trigger | LaunchMode::Gate => self.request(Queued::Launch(slot), now),
            LaunchMode::Toggle => {
                if self.pending.map(|p| p.action) == Some(Queued::Launch(slot)) {
                    self.pending = None;
                    self.dirty = true;
                } else if self.playing == Some(slot) {
                    self.request(Queued::Stop, now);
                } else {
                    self.request(Queued::Launch(slot), now);
                }
            }
            LaunchMode::Repeat => {
                self.repeat = Some(slot);
                self.request(Queued::Launch(slot), now);
            }
        }
    }

    /// Handle the release of a slot.
    pub(crate) fn release(&mut self, slot: usize, now: bool) {
        let Some(mode) = self
            .slots
            .get(slot)
            .and_then(Option::as_ref)
            .map(|n| n.mode)
        else {
            return;
        };
        let active = self.playing == Some(slot)
            || self.pending.map(|p| p.action) == Some(Queued::Launch(slot));
        match mode {
            LaunchMode::Gate if active => self.request(Queued::Stop, now),
            LaunchMode::Repeat if self.repeat == Some(slot) => {
                self.repeat = None;
                self.request(Queued::Stop, now);
            }
            _ => {}
        }
    }

    /// Launch a slot with trigger behavior (a scene launch). An empty slot stops the track.
    pub(crate) fn launch(&mut self, slot: usize, now: bool) {
        self.repeat = None;
        let action = if self.slots.get(slot).is_some_and(Option::is_some) {
            Queued::Launch(slot)
        } else {
            Queued::Stop
        };
        self.request(action, now);
    }

    /// Stop the session clip (or the recording) at the next grid step.
    pub(crate) fn stop(&mut self, now: bool) {
        self.repeat = None;
        self.request(Queued::Stop, now);
    }

    /// Start to record into a slot at the next grid step. The UI thread checks
    /// that the slot is empty and the track is a MIDI track.
    pub(crate) fn record(&mut self, slot: usize, now: bool) {
        self.repeat = None;
        self.request(Queued::Record(slot), now);
    }

    /// Play a slot clip at once, as if it started at `tick`. The UI thread uses
    /// this after a recording: the new clip continues at the recording end.
    pub(crate) fn play_from(&mut self, slot: usize, tick: f64) {
        self.pending = None;
        self.fire_launch(slot, tick, 0, None);
    }

    /// Stop the session clip now and play the arrangement clip again.
    pub(crate) fn back_to_arrangement(&mut self) {
        self.stop_now();
        self.arrangement = true;
        self.arrangement_level.set_target(1.0);
        self.dirty = true;
    }

    /// Give the next level of the arrangement clip: 1 when the arrangement plays, 0 when not.
    pub(crate) fn next_arrangement_level(&mut self) -> f32 {
        self.arrangement_level.next_value()
    }

    /// Process one frame: fire a pending action that is due and mix the slot clips.
    ///
    /// MIDI clips add their note events to `notes`.
    pub(crate) fn process(
        &mut self,
        transport: &TransportFrame,
        grid: Option<f64>,
        notes: &mut NoteBuffer,
    ) -> (f32, f32) {
        self.position = transport.position;
        if self.transport_playing && !transport.playing {
            self.end_recording(transport.position);
            self.stop_now();
        }
        self.transport_playing = transport.playing;
        if transport.playing {
            self.update_pending(transport, grid);
        }

        let mut out = (0.0, 0.0);
        for (index, slot) in self.slots.iter_mut().enumerate() {
            let Some(node) = slot.as_mut().filter(|n| n.state != VoiceState::Idle) else {
                continue;
            };
            let (left, right) = node.player.next_frame(transport, notes);
            out.0 += left;
            out.1 += right;
            let ended = match node.state {
                VoiceState::Releasing => node.player.is_silent(),
                _ => node.player.has_ended(transport),
            };
            if ended {
                node.state = VoiceState::Idle;
                if self.playing == Some(index) {
                    self.playing = None;
                    self.changed_at = transport.position;
                    self.dirty = true;
                }
            }
        }
        out
    }

    fn request(&mut self, action: Queued, now: bool) {
        let at = if now { FireAt::Now } else { FireAt::NextStep };
        self.pending = Some(Pending { action, at });
        self.dirty = true;
    }

    /// Calculate the fire tick of the pending action and fire it when it is due.
    fn update_pending(&mut self, transport: &TransportFrame, grid: Option<f64>) {
        let Some(pending) = self.pending.as_mut() else {
            return;
        };
        let position = transport.position;
        let tick = match pending.at {
            FireAt::Now => position,
            FireAt::Tick(tick, generation) if generation == transport.generation => tick,
            // A new step, or the position jumped: use the next step after the position.
            FireAt::NextStep | FireAt::Tick(..) => {
                let tick = next_step(position, grid);
                pending.at = FireAt::Tick(tick, transport.generation);
                tick
            }
        };
        if position + GRID_EPSILON >= tick {
            let action = pending.action;
            self.fire(action, tick, transport.generation, grid);
        }
    }

    fn fire(&mut self, action: Queued, tick: f64, generation: u64, grid: Option<f64>) {
        self.pending = None;
        self.dirty = true;
        match action {
            Queued::Stop => {
                self.repeat = None;
                self.end_recording(tick);
                if let Some(playing) = self.playing.take() {
                    self.changed_at = tick;
                    self.release_slot(playing);
                }
            }
            Queued::EndRecord => self.end_recording(tick),
            Queued::Record(slot) => {
                self.end_recording(tick);
                if let Some(playing) = self.playing.take() {
                    self.changed_at = tick;
                    self.release_slot(playing);
                }
                self.recording = Some(Recording { slot, start: tick });
                self.arrangement = false;
                self.arrangement_level.set_target(0.0);
            }
            Queued::Launch(slot) => {
                self.end_recording(tick);
                self.fire_launch(slot, tick, generation, grid);
            }
        }
    }

    /// End the recording at `tick`, if a recording runs.
    fn end_recording(&mut self, tick: f64) {
        if let Some(recording) = self.recording.take() {
            self.finished = Some(FinishedRecording {
                slot: recording.slot,
                start: recording.start,
                end: tick,
            });
            self.dirty = true;
        }
    }

    /// Start the clip of a slot at `tick`. A repeat slot also gets its next launch.
    fn fire_launch(&mut self, slot: usize, tick: f64, generation: u64, grid: Option<f64>) {
        self.dirty = true;
        let Some(node) = self.slots.get_mut(slot).and_then(Option::as_mut) else {
            return;
        };
        node.player.launch(tick);
        node.state = VoiceState::Playing;
        self.since = tick;
        self.changed_at = tick;
        if let Some(previous) = self.playing.replace(slot)
            && previous != slot
        {
            self.release_slot(previous);
        }
        self.arrangement = false;
        self.arrangement_level.set_target(0.0);
        if self.repeat == Some(slot)
            && let Some(step) = grid
        {
            self.pending = Some(Pending {
                action: Queued::Launch(slot),
                at: FireAt::Tick(tick + step, generation),
            });
        }
    }

    /// Stop now: fade out the session clip and clear the pending action.
    fn stop_now(&mut self) {
        if let Some(playing) = self.playing.take() {
            self.changed_at = self.position;
            self.release_slot(playing);
        }
        self.pending = None;
        self.repeat = None;
        self.dirty = true;
    }

    fn release_slot(&mut self, slot: usize) {
        if let Some(node) = self.slots.get_mut(slot).and_then(Option::as_mut) {
            node.player.release();
            node.state = VoiceState::Releasing;
        }
    }
}

/// Give the first grid step at or after `position`. No grid gives `position`.
fn next_step(position: f64, grid: Option<f64>) -> f64 {
    match grid {
        Some(step) => ((position - GRID_EPSILON) / step).ceil().max(0.0) * step,
        None => position,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use sounder_core::buffer::AudioBuffer;
    use sounder_core::time::{TempoMap, TimeSignature};
    use sounder_model::{ClipModel, ClipSource, Project, SlotModel};

    use super::*;
    use crate::transport::{LoopRange, Transport};

    /// At 48 kHz and 120 BPM, one tick is 25 samples and one bar is 96000 samples.
    const RATE: u32 = 48_000;
    const BAR: usize = 96_000;
    const BAR_TICKS: f64 = 3_840.0;

    /// A slot with `frames` frames of `value`, without fades.
    fn slot(value: f32, frames: usize, looped: bool, mode: LaunchMode) -> SlotModel {
        slot_with(vec![value; frames], looped, mode)
    }

    fn slot_with(samples: Vec<f32>, looped: bool, mode: LaunchMode) -> SlotModel {
        let frames = samples.len() as u64;
        let buffer = Arc::new(AudioBuffer::new(RATE, vec![samples]));
        SlotModel {
            name: "clip".into(),
            file: None,
            clip: SlotClip::Audio(ClipModel {
                source: ClipSource::Memory(buffer),
                sample_rate: RATE,
                params: ClipParams {
                    looped,
                    fade_in: 0,
                    fade_out: 0,
                    ..ClipParams::full(frames, 0.0, RATE as f32)
                },
            }),
            mode,
            envelopes: Vec::new(),
        }
    }

    /// A slot with a looped MIDI clip of one bar: note 60 at tick 0, 100 ticks long.
    fn midi_slot() -> SlotModel {
        let note = sounder_model::Note {
            start: 0.0,
            length: 100.0,
            pitch: 60,
            velocity: 90,
        };
        SlotModel {
            name: "midi".into(),
            file: None,
            clip: SlotClip::Midi(Arc::new(sounder_model::MidiClip::new(
                vec![note],
                BAR_TICKS,
                true,
            ))),
            mode: LaunchMode::Trigger,
            envelopes: Vec::new(),
        }
    }

    /// Run `samples` samples. Give the note events with their sample numbers.
    fn run_notes(
        lane: &mut SessionLane,
        t: &mut Transport,
        samples: usize,
        grid: Option<f64>,
    ) -> Vec<(usize, u8, u8)> {
        let mut events = Vec::new();
        for n in 0..samples {
            let mut notes = NoteBuffer::default();
            lane.process(&frame_of(t), grid, &mut notes);
            events.extend(notes.events().iter().map(|e| (n, e.pitch, e.velocity)));
            t.step();
        }
        events
    }

    fn lane(slots: Vec<Option<SlotModel>>) -> SessionLane {
        let mut project = Project::new();
        for _ in &slots {
            project.add_scene("scene");
        }
        let track = project.add_track("t");
        for (scene, slot) in slots.into_iter().enumerate() {
            project.set_slot(track, scene, slot).unwrap();
        }
        SessionLane::new(project.track(track).unwrap(), RATE)
    }

    fn transport() -> Transport {
        Transport::new(
            TempoMap::new(f64::from(RATE), 120.0),
            TimeSignature::default(),
            LoopRange::new(0.0, BAR_TICKS * 4.0).unwrap(),
            false,
        )
    }

    fn frame_of(t: &Transport) -> TransportFrame {
        TransportFrame {
            playing: t.is_playing(),
            position: t.position(),
            generation: t.generation(),
            samples_per_tick: t.samples_per_tick(),
            loop_start: t.active_loop_start(),
            read_ahead: 0.0,
        }
    }

    /// Run `samples` samples. Give the left channel.
    fn run(
        lane: &mut SessionLane,
        t: &mut Transport,
        samples: usize,
        grid: Option<f64>,
    ) -> Vec<f32> {
        (0..samples)
            .map(|_| {
                let out = lane.process(&frame_of(t), grid, &mut NoteBuffer::default());
                t.step();
                out.0
            })
            .collect()
    }

    fn first_sound(samples: &[f32]) -> Option<usize> {
        samples.iter().position(|&s| s != 0.0)
    }

    #[test]
    fn launch_starts_at_next_bar_exactly() {
        let mut lane = lane(vec![Some(slot(0.5, 1_000, true, LaunchMode::Trigger))]);
        let mut t = transport();
        t.play();
        run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
        lane.press(0, false);
        assert_eq!(lane.status().queued, Some(Queued::Launch(0)));
        let out = run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
        // The run started at sample 1000. The next bar is sample 96000.
        assert_eq!(first_sound(&out), Some(BAR - 1_000));
        assert_eq!(lane.status().playing, Some(0));
        assert_eq!(lane.status().queued, None);
        assert_eq!(out[out.len() - 1], 0.5);
    }

    #[test]
    fn status_gives_launch_and_stop_positions() {
        let mut lane = lane(vec![Some(slot(0.5, 1_000, true, LaunchMode::Trigger))]);
        let mut t = transport();
        t.play();
        run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
        lane.press(0, false);
        run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
        assert_eq!(lane.status().since, BAR_TICKS);
        assert_eq!(lane.status().changed_at, BAR_TICKS);
        lane.stop(false);
        run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
        assert_eq!(lane.status().playing, None);
        assert_eq!(lane.status().changed_at, BAR_TICKS * 2.0);
    }

    #[test]
    fn launch_without_grid_starts_at_once() {
        let mut lane = lane(vec![Some(slot(0.5, 1_000, true, LaunchMode::Trigger))]);
        let mut t = transport();
        t.play();
        run(&mut lane, &mut t, 1_000, None);
        lane.press(0, false);
        assert_eq!(first_sound(&run(&mut lane, &mut t, 100, None)), Some(0));
    }

    #[test]
    fn looped_clip_repeats_and_one_shot_ends() {
        let mut looped = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
        let mut t = transport();
        t.play();
        looped.press(0, true);
        let out = run(&mut looped, &mut t, 1_000, None);
        assert_eq!(out[999], 0.5);
        assert_eq!(looped.status().playing, Some(0));

        let mut one_shot = lane(vec![Some(slot(0.5, 100, false, LaunchMode::Trigger))]);
        one_shot.press(0, true);
        let out = run(&mut one_shot, &mut t, 1_000, None);
        assert_eq!(out[999], 0.0);
        assert_eq!(one_shot.status().playing, None);
    }

    #[test]
    fn one_clip_plays_on_each_track() {
        let mut lane = lane(vec![
            Some(slot(0.5, 100, true, LaunchMode::Trigger)),
            Some(slot(0.25, 100, true, LaunchMode::Trigger)),
        ]);
        let mut t = transport();
        t.play();
        lane.press(0, true);
        run(&mut lane, &mut t, 1_000, None);
        lane.press(1, true);
        let out = run(&mut lane, &mut t, 1_000, None);
        assert_eq!(out[999], 0.25);
        assert_eq!(lane.status().playing, Some(1));
    }

    #[test]
    fn stop_waits_for_grid_and_fades_out() {
        let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
        let mut t = transport();
        t.play();
        lane.press(0, true);
        run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
        lane.stop(false);
        assert_eq!(lane.status().queued, Some(Queued::Stop));
        let out = run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
        assert_eq!(out[BAR - 1_000 - 1], 0.5);
        // The 4 ms fade is 192 samples.
        assert!(out[BAR - 1_000 + 200..].iter().all(|&s| s == 0.0));
        assert_eq!(lane.status().playing, None);
    }

    #[test]
    fn gate_stops_on_release() {
        let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Gate))]);
        let mut t = transport();
        t.play();
        lane.press(0, true);
        run(&mut lane, &mut t, 1_000, None);
        lane.release(0, false);
        let out = run(&mut lane, &mut t, 1_000, None);
        assert_eq!(out[999], 0.0);
        assert_eq!(lane.status().playing, None);
    }

    #[test]
    fn trigger_ignores_release() {
        let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
        let mut t = transport();
        t.play();
        lane.press(0, true);
        lane.release(0, false);
        let out = run(&mut lane, &mut t, 1_000, None);
        assert_eq!(out[999], 0.5);
    }

    #[test]
    fn toggle_starts_and_stops() {
        let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Toggle))]);
        let mut t = transport();
        t.play();
        lane.press(0, false);
        run(&mut lane, &mut t, 10, None);
        assert_eq!(lane.status().playing, Some(0));
        lane.press(0, false);
        run(&mut lane, &mut t, 1_000, None);
        assert_eq!(lane.status().playing, None);
        // A second press before the launch cancels it.
        lane.press(0, false);
        lane.press(0, false);
        assert_eq!(lane.status().queued, None);
    }

    #[test]
    fn repeat_launches_again_at_each_step_until_release() {
        // A ramp: the output shows the play position in the clip.
        let ramp: Vec<f32> = (0..50_000).map(|n| n as f32 / 50_000.0).collect();
        let mut lane = lane(vec![Some(slot_with(
            ramp.clone(),
            true,
            LaunchMode::Repeat,
        ))]);
        let mut t = transport();
        t.play();
        let quarter = 960.0;
        lane.press(0, false);
        // One quarter note is 24000 samples. The launch is at sample 0.
        let out = run(&mut lane, &mut t, 24_000 + 1_000, Some(quarter));
        // After the second launch and its 192-sample crossfade, the clip is at frame 1000 again.
        assert!((out[24_000 + 999] - ramp[999]).abs() < 1e-6);
        lane.release(0, false);
        assert_eq!(lane.status().queued, Some(Queued::Stop));
        let out = run(&mut lane, &mut t, 24_000, Some(quarter));
        assert_eq!(out[out.len() - 1], 0.0);
    }

    #[test]
    fn empty_slot_stops_the_track() {
        let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger)), None]);
        let mut t = transport();
        t.play();
        lane.press(0, true);
        run(&mut lane, &mut t, 100, None);
        lane.press(1, false);
        run(&mut lane, &mut t, 1_000, None);
        assert_eq!(lane.status().playing, None);
    }

    #[test]
    fn transport_stop_stops_clips_and_clears_pending() {
        let mut lane = lane(vec![
            Some(slot(0.5, 100, true, LaunchMode::Trigger)),
            Some(slot(0.25, 100, true, LaunchMode::Trigger)),
        ]);
        let mut t = transport();
        t.play();
        lane.press(0, true);
        run(&mut lane, &mut t, 100, Some(BAR_TICKS));
        lane.press(1, false);
        t.stop();
        let out = run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
        assert_eq!(out[999], 0.0);
        assert_eq!(lane.status().playing, None);
        assert_eq!(lane.status().queued, None);
    }

    #[test]
    fn jump_moves_pending_launch_to_next_step_after_new_position() {
        let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
        let mut t = transport();
        t.play();
        run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
        lane.press(0, false);
        run(&mut lane, &mut t, 10, Some(BAR_TICKS));
        // Jump to bar 5 and a half: the launch moves to the start of bar 6.
        t.locate(BAR_TICKS * 4.5);
        let out = run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
        assert_eq!(first_sound(&out), Some(BAR / 2));
    }

    #[test]
    fn launch_takes_track_from_arrangement() {
        let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
        let mut t = transport();
        t.play();
        assert!(lane.status().arrangement);
        lane.press(0, true);
        run(&mut lane, &mut t, 1, None);
        assert!(!lane.status().arrangement);
        for _ in 0..500 {
            lane.next_arrangement_level();
        }
        assert_eq!(lane.next_arrangement_level(), 0.0);

        lane.back_to_arrangement();
        assert!(lane.status().arrangement);
        assert_eq!(lane.status().playing, None);
        for _ in 0..500 {
            lane.next_arrangement_level();
        }
        assert_eq!(lane.next_arrangement_level(), 1.0);
    }

    #[test]
    fn report_change_sends_once_after_each_change() {
        let mut lane = lane(vec![Some(slot(0.5, 100, true, LaunchMode::Trigger))]);
        let mut reports = 0;
        lane.report_change(|_| {
            reports += 1;
            true
        });
        lane.report_change(|_| {
            reports += 1;
            true
        });
        assert_eq!(reports, 1);
        lane.press(0, false);
        // A full status queue: the lane tries again at the next call.
        lane.report_change(|_| false);
        lane.report_change(|status| {
            reports += 1;
            status.queued == Some(Queued::Launch(0))
        });
        assert_eq!(reports, 2);
    }

    #[test]
    fn graph_swap_keeps_playing_clip_in_moved_slot() {
        let clip = slot(0.5, 100, true, LaunchMode::Trigger);
        let mut old = lane(vec![Some(clip.clone()), None]);
        let mut t = transport();
        t.play();
        old.press(0, true);
        run(&mut old, &mut t, 1_000, None);

        // A new scene at the top moves the clip to slot 1.
        let mut new = lane(vec![None, Some(clip)]);
        new.take_state_from(&old);
        assert_eq!(new.status().playing, Some(1));
        assert!(!new.status().arrangement);
        let out = run(&mut new, &mut t, 10, None);
        assert!(out.iter().all(|&s| s == 0.5));
    }

    #[test]
    fn next_step_rounds_up_to_grid() {
        assert_eq!(next_step(0.0, Some(960.0)), 0.0);
        assert_eq!(next_step(1.0, Some(960.0)), 960.0);
        assert_eq!(next_step(960.0 - 1e-9, Some(960.0)), 960.0);
        assert_eq!(next_step(123.4, None), 123.4);
    }

    #[test]
    fn midi_slot_plays_notes_from_launch_and_loops() {
        let mut lane = lane(vec![Some(midi_slot())]);
        let mut t = transport();
        t.play();
        run_notes(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
        lane.press(0, false);
        let events = run_notes(&mut lane, &mut t, BAR * 2, Some(BAR_TICKS));
        // The run started at sample 1000. Bars start at 96000 and 192000.
        let starts: Vec<usize> = events
            .iter()
            .filter(|(_, _, velocity)| *velocity > 0)
            .map(|(n, ..)| *n + 1_000)
            .collect();
        assert_eq!(starts, [BAR, BAR * 2]);
        // 100 ticks are 2500 samples.
        assert!(events.contains(&(BAR + 2_500 - 1_000, 60, 0)));
    }

    #[test]
    fn stop_ends_midi_notes() {
        let mut lane = lane(vec![Some(midi_slot())]);
        let mut t = transport();
        t.play();
        lane.press(0, true);
        run_notes(&mut lane, &mut t, 100, None);
        lane.stop(true);
        let events = run_notes(&mut lane, &mut t, 100, None);
        assert_eq!(events, [(0, 60, 0)]);
        assert_eq!(lane.status().playing, None);
    }

    #[test]
    fn recording_starts_and_ends_on_grid() {
        let mut lane = lane(vec![None]);
        let mut t = transport();
        t.play();
        run(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
        lane.record(0, false);
        assert_eq!(lane.status().queued, Some(Queued::Record(0)));
        run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
        assert_eq!(lane.status().recording, Some(0));
        assert_eq!(lane.recording_slot(), Some(0));
        assert!(!lane.status().arrangement);

        lane.press(0, false);
        assert_eq!(lane.status().queued, Some(Queued::EndRecord));
        run(&mut lane, &mut t, BAR, Some(BAR_TICKS));
        assert_eq!(lane.status().recording, None);
        assert_eq!(
            lane.take_finished(),
            Some(FinishedRecording {
                slot: 0,
                start: BAR_TICKS,
                end: BAR_TICKS * 2.0
            })
        );
        assert_eq!(lane.take_finished(), None);
    }

    #[test]
    fn transport_stop_ends_recording() {
        let mut lane = lane(vec![None]);
        let mut t = transport();
        t.play();
        lane.record(0, true);
        run(&mut lane, &mut t, 2_500, None);
        t.stop();
        run(&mut lane, &mut t, 10, None);
        let finished = lane.take_finished().unwrap();
        assert_eq!(finished.start, 0.0);
        assert!((finished.end - 100.0).abs() < 1e-6);
    }

    #[test]
    fn press_on_waiting_record_slot_cancels() {
        let mut lane = lane(vec![None]);
        let mut t = transport();
        t.play();
        lane.record(0, false);
        lane.press(0, false);
        assert_eq!(lane.status().queued, None);
        run(&mut lane, &mut t, BAR + 10, Some(BAR_TICKS));
        assert_eq!(lane.status().recording, None);
    }

    #[test]
    fn play_from_starts_clip_at_once_at_given_start() {
        let mut lane = lane(vec![Some(midi_slot())]);
        let mut t = transport();
        t.play();
        run_notes(&mut lane, &mut t, 1_000, Some(BAR_TICKS));
        // The clip starts at tick 0: its first note is in the past, the next one is at bar 2.
        lane.play_from(0, 0.0);
        assert_eq!(lane.status().playing, Some(0));
        let events = run_notes(&mut lane, &mut t, BAR, Some(BAR_TICKS));
        let starts: Vec<usize> = events
            .iter()
            .filter(|(_, _, velocity)| *velocity > 0)
            .map(|(n, ..)| *n + 1_000)
            .collect();
        assert_eq!(starts, [BAR]);
    }
}
