//! The Session view in the audio thread: clip slots, launches and stops.
//!
//! Each track has one [`SessionLane`]. A press, a release or a stop makes a
//! pending action. The action waits for the next step of the launch grid and
//! fires at the first sample at or after that tick, the same rule as the
//! metronome beats. Thus a launch is exact to the sample.
//!
//! Rules:
//!
//! - One session clip plays on each track at a time. A launch stops the clip
//!   that plays on the track.
//! - One [`Source`] plays: the arrangement or the grid. A launch, a slot
//!   recording and a stop of all clips give all tracks to the grid at their
//!   tick (see [`crate::RenderGraph`]): the arrangement clips fade out, and a
//!   track with no clip in the grid is silent. "Back to the Arrangement" stops
//!   the session clips and fades the arrangement clips in again.
//! - The stop of one track and an arrangement recording change only one track:
//!   it is "taken" from the arrangement, and the other tracks play on.
//! - A press on an empty slot stops the track.
//! - A launch with the transport stopped starts the transport and the clip at once.
//! - A transport stop stops all session clips and clears the pending actions.
//! - A transport jump (locate, loop wrap, tempo change) moves a pending action
//!   to the next grid step after the new position.
//!
//! Each slot can have its own launch grid, legato (the new clip continues at
//! the play position of the old clip), a velocity amount (the launch velocity
//! sets the clip volume) and a follow action. A follow action fires at its
//! tick from the launch, exact to the sample, and launches a clip of the same
//! group: the filled slots next to each other without an empty slot between them.
//!
//! A slot holds an audio clip or a MIDI clip. A MIDI clip gives note events to
//! the instrument of the track. Recording into an empty slot of a MIDI track
//! starts and ends at grid steps too. The engine sends the recorded notes to
//! the UI thread, which makes the clip (see [`FinishedRecording`]).
//!
//! A recording with a length ([`RecordSpan`]) ends by itself. Shortly before the
//! end, the UI thread puts the clip of the notes until then into the slot of a new
//! graph: the lane launches it at the end tick, so the loop has no gap. The
//! final clip then replaces it while it plays. The lane reads ahead by the
//! latency, so a recording gets the notes until the heard position is at its end.

use sounder_core::time::TimeSignature;
use sounder_model::{
    ClipLaunch, ClipParams, ClipSource, FollowKind, LaunchMode, Quantization, SlotClip, TrackModel,
};

use crate::clip::{ClipPlayer, TransportFrame};
use crate::midi::NoteBuffer;
use crate::midi_player::MidiPlayer;
use rounds::Rounds;

mod rounds;

/// The tolerance in ticks for float errors in grid positions.
pub(crate) const GRID_EPSILON: f64 = 1e-6;

/// The launch velocity of a mouse click and of a follow action.
pub const FULL_VELOCITY: u8 = 127;

/// What the tracks play.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Source {
    /// The clips, the automation, the tempo map and the loop of the timeline.
    #[default]
    Arrangement,
    /// Only the clip slots of the Session view, with the values of the knobs.
    Grid,
}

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
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LaneStatus {
    /// The slot (scene index) that plays, or `None`.
    pub playing: Option<usize>,
    /// The action that waits for the launch grid, or `None`.
    pub queued: Option<Queued>,
    /// The transport position where the action started to wait, in ticks. It
    /// is valid while `queued` has an action.
    pub queued_at: f64,
    /// The transport position where the action fires, in ticks. It is valid
    /// while `queued` has an action.
    pub fires_at: f64,
    /// Tells if the track plays the arrangement: the [`Source`] is the
    /// arrangement, and no stop and no launch took this track from it.
    pub arrangement: bool,
    /// The slot (scene index) that records, or `None`.
    pub recording: Option<usize>,
    /// The transport position of the recording start in ticks. It is valid
    /// while `recording` has a slot.
    pub record_start: f64,
    /// The length in ticks of the recording that runs or waits, or `None`
    /// without a length.
    pub record_length: Option<f64>,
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
    /// The transport position of the recording end in ticks. Notes that are
    /// held end here.
    pub end: f64,
    /// The length of the clip in ticks. It is longer than the recording if the
    /// user stopped a recording with a length.
    pub length: f64,
}

/// The length of a recording that ends by itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RecordSpan {
    /// The length in ticks.
    pub length: f64,
    /// The ticks of one bar: a press ends the recording at the next bar.
    pub bar: f64,
}

/// A recording in progress.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Recording {
    slot: usize,
    start: f64,
    /// The length, or `None` for a recording until a press.
    span: Option<RecordSpan>,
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
    /// The launch grid of the clip, or `None` for the global launch grid.
    quantization: Option<Quantization>,
    /// The launch velocity from 1 to 127.
    velocity: u8,
    /// Tells if the action belongs to all tracks: a line launch or a stop of all clips.
    all: bool,
    /// The ticks where the action started to wait and where it fires, or
    /// `None` before the first frame.
    wait: Option<(f64, f64)>,
    /// The length of a recording, or `None`.
    span: Option<RecordSpan>,
    /// The length and the start of the line that plays: the action waits for
    /// its next pass and not for the launch grid.
    pass: Option<(f64, f64)>,
}

impl Pending {
    fn new(action: Queued, at: FireAt) -> Self {
        Self {
            action,
            at,
            quantization: None,
            velocity: FULL_VELOCITY,
            all: false,
            wait: None,
            span: None,
            pass: None,
        }
    }

    /// Give the launch grid of the action. `grid` is the global launch grid.
    fn grid(&self, grid: Option<f64>, signature: TimeSignature) -> Option<f64> {
        self.quantization
            .map_or(grid, |quantization| quantization.ticks(signature))
    }

    /// Give the tick where the action fires. After a jump of the transport it
    /// is the next grid step after the position.
    fn tick(
        &self,
        transport: &TransportFrame,
        (grid, origin): (Option<f64>, f64),
        signature: TimeSignature,
    ) -> f64 {
        match self.at {
            FireAt::Now => transport.position,
            FireAt::Tick(tick, generation) if generation == transport.generation => tick,
            FireAt::NextStep | FireAt::Tick(..) if let Some((length, start)) = self.pass => {
                next_step(transport.position, Some(length), start)
            }
            FireAt::NextStep | FireAt::Tick(..) => {
                next_step(transport.position, self.grid(grid, signature), origin)
            }
        }
    }

    /// Tell if the action gives all tracks to the grid.
    fn takes_all(&self) -> bool {
        self.all || matches!(self.action, Queued::Launch(_) | Queued::Record(_))
    }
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
    ///
    /// `origin` is the original audio of the clip: a warped clip plays a
    /// render, and a new render is the same clip.
    Audio {
        player: ClipPlayer,
        base: ClipParams,
        origin: ClipSource,
    },
    /// A MIDI clip.
    Midi(MidiPlayer),
}

impl SlotPlayer {
    /// Tell if both players use the same clip data.
    fn same_data(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Audio { origin: a, .. }, Self::Audio { origin: b, .. }) => a.same_data(b),
            (Self::Midi(a), Self::Midi(b)) => a.same_clip(b),
            _ => false,
        }
    }

    /// Start the clip at `tick` with a gain. A looped clip repeats until a stop.
    ///
    /// A MIDI clip ignores the gain: the lane scales the note velocities.
    fn launch(&mut self, tick: f64, gain: f32) {
        match self {
            Self::Audio { player, base, .. } => player.set_params(ClipParams {
                start: tick,
                loop_length: if base.looped { f64::INFINITY } else { 0.0 },
                gain: base.gain * gain,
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

    /// Move the launch by `shift` ticks without a jump: the player continues
    /// in the transport generation `generation`.
    fn shift_launch(&mut self, shift: f64, generation: u64) {
        match self {
            Self::Audio { player, .. } => player.shift_start(shift, generation),
            Self::Midi(player) => player.shift_start(shift, generation),
        }
    }

    /// Give the content length in ticks at `samples_per_tick`, and tell if the content repeats.
    fn length(&self, samples_per_tick: f64) -> (f64, bool) {
        match self {
            Self::Audio { player, base, .. } => (
                base.content_frames() as f64 / player.content_samples_per_tick(samples_per_tick),
                base.looped,
            ),
            Self::Midi(player) => (player.clip().length(), player.clip().looped),
        }
    }

    /// Give the content position in ticks `elapsed` ticks after the launch.
    /// A looped MIDI clip repeats from its loop start.
    fn phase(&self, elapsed: f64, samples_per_tick: f64) -> f64 {
        match self {
            Self::Midi(player) => player.clip().loop_position(elapsed).1,
            Self::Audio { .. } => {
                let (length, looped) = self.length(samples_per_tick);
                if looped && length > 0.0 {
                    elapsed % length
                } else {
                    elapsed
                }
            }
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
                if player.source().same_data(old.source()) {
                    player.take_play_state_from(old);
                } else {
                    // A new warp render of the same clip.
                    player.take_launch_from(old);
                }
                true
            }
            (Self::Midi(player), Self::Midi(old)) if player.same_clip(old) => {
                player.take_full_state_from(old)
            }
            (Self::Midi(player), Self::Midi(old)) => {
                // Only an edited slot matches with other data: continue the edited clip.
                player.take_edited_state_from(old);
                true
            }
            (_, Self::Midi(old)) => old.is_quiet(),
            _ => true,
        }
    }
}

/// One clip slot in the audio thread.
struct SlotNode {
    player: SlotPlayer,
    mode: LaunchMode,
    launch: ClipLaunch,
    state: VoiceState,
    /// The gain of the last launch from the launch velocity.
    gain: f32,
    /// Tells if the clip starts again at each pass of its line in the order
    /// mode: it is no loop that fits into the line.
    restarts: bool,
    /// The repeats on the grid of the line.
    rounds: Rounds,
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
    /// The transport generation of the end of `finished`.
    finished_in: Option<u64>,
    /// The last tick where a recording ended by itself and its clip started
    /// in the same frame. [`SessionLane::play_from`] has nothing to do there.
    looped_at: Option<f64>,
    /// Tells if a recording ended and the UI thread did not answer yet: it
    /// makes the clip and lets it play.
    awaits_clip: bool,
    /// What the tracks play. The graph sets it for all lanes at the same frame.
    source: Source,
    /// Tells if this track left the arrangement alone: a stop of the track, or
    /// a launch during an arrangement recording. [`Source::Grid`] ends it.
    taken: bool,
    transport_playing: bool,
    /// The launch position of the slot that plays, in ticks.
    since: f64,
    /// The transport position of the last start or stop of a slot clip, in ticks.
    changed_at: f64,
    /// The transport position of the last frame, in ticks.
    position: f64,
    /// The read-ahead of the last frame in ticks: the position that a person
    /// hears is behind `position` by this time.
    read_ahead: f64,
    /// The transport generation of the last frame.
    generation: Option<u64>,
    /// The number of samples in one tick at the last frame.
    samples_per_tick: f64,
    /// The tick of the follow action of the clip that plays, or `None`.
    follow_at: Option<Follow>,
    /// Tells if the lines play in order: the follow actions and legato rest.
    in_order: bool,
    /// The state of the random numbers for follow actions.
    random: u32,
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
                    SlotClip::Audio(audio) => {
                        // A warped clip plays its render and reads it at the tempo ratio.
                        let clip = audio.playback();
                        (clip.sample_rate == sample_rate).then(|| {
                            let mut player = ClipPlayer::new(clip.source, clip.params, rate);
                            player.set_render_tempo(
                                audio.playback_tempo(),
                                audio.warp_mode == sounder_core::warp::WarpMode::RePitch,
                            );
                            SlotPlayer::Audio {
                                player,
                                base: clip.params,
                                origin: audio.clip.source.clone(),
                            }
                        })?
                    }
                    SlotClip::Midi(clip) => {
                        SlotPlayer::Midi(MidiPlayer::new(clip.played(), 0.0, f64::INFINITY))
                    }
                };
                Some(SlotNode {
                    player,
                    mode: slot.mode,
                    launch: slot.launch,
                    state: VoiceState::Idle,
                    gain: 1.0,
                    restarts: false,
                    rounds: Rounds::new(slot.line, slot.clip.can_join()),
                })
            })
            .collect();
        Self {
            slots,
            playing: None,
            pending: None,
            repeat: None,
            recording: None,
            finished: None,
            finished_in: None,
            looped_at: None,
            awaits_clip: false,
            source: Source::Arrangement,
            taken: false,
            transport_playing: false,
            since: 0.0,
            changed_at: 0.0,
            position: 0.0,
            read_ahead: 0.0,
            generation: None,
            samples_per_tick: 1.0,
            follow_at: None,
            in_order: false,
            // Any odd value works. Each track gets its own sequence from its ID.
            random: track.id.0.wrapping_mul(0x9E37_79B9) | 1,
            dirty: true,
        }
    }

    /// The state for the user.
    pub(crate) fn status(&self) -> LaneStatus {
        let wait = self.pending.and_then(|p| p.wait);
        let (queued_at, fires_at) = wait.unwrap_or((self.position, self.position));
        LaneStatus {
            playing: self.playing,
            queued: self.pending.map(|p| p.action),
            queued_at,
            fires_at,
            arrangement: self.is_arrangement(),
            recording: self.recording.map(|r| r.slot),
            record_start: self.recording.map_or(0.0, |r| r.start),
            record_length: match self.recording {
                Some(recording) => recording.span,
                None => self.pending.and_then(|p| p.span),
            }
            .map(|span| span.length),
            since: self.since,
            changed_at: self.changed_at,
        }
    }

    /// Give the recording that ended since the last call, or `None`. A
    /// recording waits until the heard position is at its end: the notes until
    /// then belong to it.
    pub(crate) fn take_finished(&mut self) -> Option<FinishedRecording> {
        let heard = self.position - self.read_ahead;
        let waits = |f: &FinishedRecording| {
            self.transport_playing
                && self.finished_in == self.generation
                && heard + GRID_EPSILON < f.end
        };
        if self.finished.as_ref().is_some_and(waits) {
            return None;
        }
        self.finished.take()
    }

    /// Tell if a recording waits for its start.
    pub(crate) fn waits_record(&self) -> bool {
        (self.pending).is_some_and(|p| matches!(p.action, Queued::Record(_)))
    }

    /// Tell if the lane records into a slot, also the notes of the read-ahead
    /// at the end, or waits for the start of a recording.
    pub(crate) fn takes_record(&self) -> bool {
        self.recording.is_some() || self.finished.is_some() || self.waits_record()
    }

    /// Tell if a live event at `tick` belongs to a recording that runs or that
    /// ended ahead of the heard position.
    pub(crate) fn records_at(&self, tick: f64) -> bool {
        self.recording.is_some() || self.finished.is_some_and(|f| tick < f.end)
    }

    /// Give the start tick of the clip or the recording of this lane in the line
    /// `slot`. Give `None` if it has none, or if it ended.
    pub(crate) fn line_start(&self, slot: usize) -> Option<f64> {
        match self.recording {
            Some(recording) if recording.slot == slot => Some(recording.start),
            _ => (self.playing == Some(slot)).then_some(self.since),
        }
    }

    /// Tell if the lane has a clip of another line than `slot`, or if an action
    /// waits: then the line does not play alone.
    pub(crate) fn leaves_line(&self, slot: usize) -> bool {
        let other = |index: Option<usize>| index.is_some_and(|i| i != slot);
        self.pending.is_some() || other(self.playing) || other(self.recording_slot())
    }

    /// Tell if the clip in the slot repeats.
    pub(crate) fn loops(&self, slot: usize) -> bool {
        let node = self.slots.get(slot).and_then(Option::as_ref);
        node.is_some_and(|n| n.rounds.repeat.is_some() || n.player.length(self.samples_per_tick).1)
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
    /// content length. The clip envelopes of the slot use this position. There is
    /// none in the silence between two repeats on the grid of the line.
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
        Some((slot, node.position(elapsed, samples_per_tick)?))
    }

    /// Give the content length of a slot clip in ticks at `samples_per_tick`, or `None` for an empty slot.
    pub(crate) fn slot_length(&self, slot: usize, samples_per_tick: f64) -> Option<f64> {
        let node = self.slots.get(slot)?.as_ref()?;
        Some(node.player.length(samples_per_tick).0)
    }

    /// Tell if the track plays the arrangement.
    pub(crate) fn is_arrangement(&self) -> bool {
        self.source == Source::Arrangement && !self.taken
    }

    /// Follow a change of the source. It is the same frame for all lanes.
    pub(crate) fn set_source(&mut self, source: Source) {
        self.source = source;
        self.taken = false;
        self.dirty = true;
    }

    /// Give the tick where the waiting action gives all tracks to the grid,
    /// or `None`. `transport` is the frame that the lane processes next.
    pub(crate) fn takeover_tick(
        &self,
        transport: &TransportFrame,
        grid: (Option<f64>, f64),
        signature: TimeSignature,
    ) -> Option<f64> {
        let pending = self.pending.as_ref().filter(|p| p.takes_all())?;
        Some(pending.tick(transport, grid, signature))
    }

    /// Tell if an action waits.
    pub(crate) fn waits(&self) -> bool {
        self.pending.is_some()
    }

    /// Tell if the slot has a clip.
    pub(crate) fn has_clip(&self, slot: usize) -> bool {
        self.slots.get(slot).is_some_and(Option::is_some)
    }

    /// Tell if the grid still needs the transport for this track: a clip
    /// plays or fades out, an action waits, a recording runs, or the clip of a
    /// recording comes soon.
    pub(crate) fn works(&self) -> bool {
        !self.is_idle() || self.finished.is_some() || self.awaits_clip
    }

    /// The UI thread used the last recording: no clip comes any more.
    pub(crate) fn recording_taken(&mut self) {
        self.awaits_clip = false;
    }

    /// Forget the action that waits.
    pub(crate) fn cancel_waiting(&mut self) {
        self.repeat = None;
        if self.pending.take().is_some() {
            self.dirty = true;
        }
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
    /// `scene_map` gives the new index of each old slot (see
    /// [`crate::RenderGraph::set_scene_map`]). Without it, the slots match by
    /// their clip data, so a new or removed scene does not stop a clip that
    /// plays. The slots in `edited` have a new version of their MIDI clip:
    /// they match the slot at the same index. Give `false` if `old` played
    /// MIDI notes that this lane cannot continue: then the caller must end
    /// the notes in the instrument.
    pub(crate) fn take_state_from(
        &mut self,
        old: &SessionLane,
        scene_map: Option<&[Option<usize>]>,
        edited: impl Iterator<Item = usize> + Clone,
    ) -> bool {
        self.source = old.source;
        self.taken = old.taken;
        self.awaits_clip = old.awaits_clip;
        self.transport_playing = old.transport_playing;
        self.since = old.since;
        self.changed_at = old.changed_at;
        self.position = old.position;
        self.read_ahead = old.read_ahead;
        self.generation = old.generation;
        self.finished_in = old.finished_in;
        self.looped_at = old.looped_at;
        self.samples_per_tick = old.samples_per_tick;
        self.random = old.random;
        self.in_order = old.in_order;
        self.dirty = true;

        let map = |index: Option<usize>| {
            index.and_then(|i| self.matching_slot(old, i, scene_map, edited.clone()))
        };
        let playing = map(old.playing);
        let follow = |f: Follow| map(Some(f.slot)).map(|slot| Follow { slot, ..f });
        let follow_at = old.follow_at.and_then(follow);
        let repeat = map(old.repeat);
        let pending = old.pending.and_then(|p| match p.action {
            Queued::Stop | Queued::EndRecord => Some(p),
            Queued::Record(i) => match scene_map {
                Some(map) => map.get(i).copied().flatten().map(|j| Pending {
                    action: Queued::Record(j),
                    ..p
                }),
                None => Some(p),
            },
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
                .matching_slot(old, index, scene_map, edited.clone())
                .and_then(|j| self.slots[j].as_mut())
            {
                Some(node) => {
                    kept_notes &= node.player.take_play_state_from(&old_node.player);
                    node.state = old_node.state;
                    node.gain = old_node.gain;
                    let elapsed = old.position - old.since;
                    node.follow_rounds(old_node, old.since, elapsed, old.samples_per_tick);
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
        self.follow_at = follow_at;
        self.pending = pending;
        self.recording = match scene_map {
            Some(map) => old.recording.and_then(|r| {
                let slot = map.get(r.slot).copied().flatten()?;
                Some(Recording { slot, ..r })
            }),
            None => old.recording,
        };
        self.finished = match scene_map {
            Some(map) => old.finished.and_then(|f| {
                let slot = map.get(f.slot).copied().flatten()?;
                Some(FinishedRecording { slot, ..f })
            }),
            None => old.finished,
        };
        kept_notes
    }

    /// Give the index of the slot in this lane with the same clip data as slot
    /// `index` of `old`. With a scene map, only the mapped slot can match.
    fn matching_slot(
        &self,
        old: &SessionLane,
        index: usize,
        scene_map: Option<&[Option<usize>]>,
        mut edited: impl Iterator<Item = usize>,
    ) -> Option<usize> {
        let player = &old.slots.get(index)?.as_ref()?.player;
        if edited.any(|slot| slot == index)
            && matches!(player, SlotPlayer::Midi(_))
            && matches!(
                self.slots
                    .get(index)
                    .and_then(Option::as_ref)
                    .map(|n| &n.player),
                Some(SlotPlayer::Midi(_))
            )
        {
            return Some(index);
        }
        if let Some(map) = scene_map {
            let new = map.get(index).copied().flatten()?;
            let node = self.slots.get(new)?.as_ref()?;
            return node.player.same_data(player).then_some(new);
        }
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
    /// that waits to record cancels the recording. A recording with a length ends
    /// at its next bar. In toggle mode, a press also cancels the start or the
    /// stop that waits.
    pub(crate) fn press(&mut self, slot: usize, now: bool) {
        let position = self.position;
        match &mut self.recording {
            Some(Recording {
                slot: records,
                start,
                span: Some(span),
            }) if *records == slot => {
                let bars = ((position - *start - GRID_EPSILON) / span.bar)
                    .ceil()
                    .max(1.0);
                span.length = span.length.min(bars * span.bar);
                self.dirty = true;
                return;
            }
            Some(recording) if recording.slot == slot => {
                self.request(Queued::EndRecord, now);
                return;
            }
            _ => {}
        }
        if self.pending.map(|p| p.action) == Some(Queued::Record(slot)) {
            self.pending = None;
            self.dirty = true;
            return;
        }
        let Some((mode, quantization)) = self
            .slots
            .get(slot)
            .and_then(Option::as_ref)
            .map(|n| (n.mode, n.launch.quantization))
        else {
            self.request(Queued::Stop, now);
            return;
        };
        let launch = |lane: &mut Self| lane.request_with(Queued::Launch(slot), now, quantization);
        match mode {
            LaunchMode::Trigger | LaunchMode::Gate => launch(self),
            LaunchMode::Toggle => {
                let queued = self.pending.map(|p| p.action) == Some(Queued::Launch(slot));
                let plays = self.playing == Some(slot);
                if queued || plays && self.pending.is_some() {
                    self.pending = None;
                    self.dirty = true;
                } else if plays {
                    self.request(Queued::Stop, now);
                } else {
                    launch(self);
                }
            }
            LaunchMode::Repeat => {
                self.repeat = Some(slot);
                launch(self);
            }
        }
    }

    /// Handle the release of a slot. `stopped` tells that the transport does
    /// not play: then a launch that waits for the play does not start.
    pub(crate) fn release(&mut self, slot: usize, stopped: bool) {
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
        let ends = match mode {
            LaunchMode::Gate => active,
            LaunchMode::Repeat => self.repeat == Some(slot),
            LaunchMode::Trigger | LaunchMode::Toggle => false,
        };
        if ends && stopped {
            self.cancel_waiting();
        } else if ends {
            self.repeat = None;
            self.request(Queued::Stop, false);
        }
    }

    /// Launch a slot with trigger behavior at `tick` (a scene launch), or with
    /// the next frame that plays (`None`). An empty slot stops the track. The
    /// tick is valid for the transport generation `generation`. A jump moves
    /// the launch to the next grid step.
    pub(crate) fn launch_at(
        &mut self,
        slot: usize,
        tick: Option<f64>,
        generation: u64,
        velocity: u8,
    ) {
        self.repeat = None;
        if let Some(pending) = &mut self.pending
            && pending.action == Queued::Record(slot)
        {
            // The recording of this cell starts with its line.
            pending.at = tick.map_or(FireAt::Now, |tick| FireAt::Tick(tick, generation));
            pending.pass = None;
            pending.all = true;
            self.dirty = true;
            return;
        }
        let action = if self.has_clip(slot) {
            Queued::Launch(slot)
        } else {
            Queued::Stop
        };
        let at = tick.map_or(FireAt::Now, |tick| FireAt::Tick(tick, generation));
        self.pending = Some(Pending {
            velocity,
            all: true,
            ..Pending::new(action, at)
        });
        self.dirty = true;
    }

    /// Follow the order mode of the lines. The follow actions rest in it.
    pub(crate) fn set_in_order(&mut self, on: bool) {
        self.in_order = on;
        if on {
            self.follow_at = None;
        }
    }

    /// The line `slot` starts its next pass at `tick`: a clip that does not
    /// loop into it starts again. A clip of another line and an action of the
    /// user that waits do not change.
    pub(crate) fn repeat_at(&mut self, slot: usize, tick: f64, generation: u64) {
        let node = self.slots.get(slot).and_then(Option::as_ref);
        if node.is_some_and(|n| n.restarts)
            && self.playing.is_none_or(|playing| playing == slot)
            && self.pending.is_none()
            && self.recording.is_none()
        {
            self.launch_at(slot, Some(tick), generation, FULL_VELOCITY);
        }
    }

    /// The scene launch that [`SessionLane::launch_at`] queued fires at `tick`:
    /// a lane that still waits for it fires now. A lane that fired already
    /// (it reads ahead by the latency), or whose launch the user cancelled or
    /// replaced, changes nothing.
    pub(crate) fn confirm_launch(&mut self, slot: usize, tick: f64, generation: u64, velocity: u8) {
        if self.pending.is_some_and(|p| p.all) {
            self.launch_at(slot, Some(tick), generation, velocity);
        }
    }

    /// Stop the session clip (or the recording) at the next grid step. `all`
    /// tells that all tracks stop.
    pub(crate) fn stop(&mut self, all: bool) {
        self.repeat = None;
        self.pending = Some(Pending {
            all,
            ..Pending::new(Queued::Stop, FireAt::NextStep)
        });
        self.dirty = true;
    }

    /// Stop the session clip (or the recording) at `tick` of the transport generation `generation`.
    pub(crate) fn stop_at(&mut self, tick: f64, generation: u64) {
        self.repeat = None;
        self.pending = Some(Pending {
            all: true,
            ..Pending::new(Queued::Stop, FireAt::Tick(tick, generation))
        });
        self.dirty = true;
    }

    /// Queue the launch of a slot for the next start of the transport.
    pub(crate) fn prepare(&mut self, slot: usize) {
        if self.has_clip(slot) {
            self.request(Queued::Launch(slot), true);
        }
    }

    /// Start to record into a slot at the next grid step. The UI thread checks
    /// that the slot is empty and the track is a MIDI track.
    pub(crate) fn record(&mut self, slot: usize, now: bool) {
        self.repeat = None;
        self.request(Queued::Record(slot), now);
    }

    /// Record into a slot for the length of `span`. With `pass` (the length and
    /// the start of the line that plays), the recording starts at the next pass
    /// of the line. Without it, [`SessionLane::launch_at`] of the line gives the start.
    pub(crate) fn record_span(&mut self, slot: usize, span: RecordSpan, pass: Option<(f64, f64)>) {
        self.repeat = None;
        self.pending = Some(Pending {
            span: Some(span),
            pass,
            ..Pending::new(Queued::Record(slot), FireAt::NextStep)
        });
        self.dirty = true;
    }

    /// Cancel a recording that waits for the grid or runs. The recording
    /// gives no [`FinishedRecording`].
    pub(crate) fn cancel_record(&mut self) {
        if self
            .pending
            .is_some_and(|p| matches!(p.action, Queued::Record(_)))
        {
            self.pending = None;
            self.dirty = true;
        }
        if self.recording.take().is_some() {
            self.dirty = true;
        }
    }

    /// Play a slot clip at once, as if it started at `tick`. The UI thread uses
    /// this after a recording: the new clip continues at the recording end.
    /// Nothing starts if the track went back to the arrangement in the meantime,
    /// or if the lane launched the clip itself at the recording end.
    pub(crate) fn play_from(&mut self, slot: usize, tick: f64) {
        if self.is_arrangement() || self.looped_at == Some(tick) {
            return;
        }
        self.pending = None;
        let launch = Launch {
            slot,
            tick,
            generation: 0,
            grid: None,
            legato: false,
            velocity: FULL_VELOCITY,
        };
        self.fire_launch(launch);
    }

    /// Stop the session clip now and play the arrangement clip again.
    pub(crate) fn back_to_arrangement(&mut self) {
        self.end_recording(self.position);
        self.stop_now();
        self.set_source(Source::Arrangement);
    }

    /// The transport stops at `position`: end the recording and the session clip.
    pub(crate) fn halt(&mut self, position: f64) {
        self.position = position;
        self.end_recording(position);
        self.stop_now();
        self.transport_playing = false;
    }

    /// Tell if the lane has nothing to do: no clip plays, waits, records or
    /// fades out, and no follow action waits.
    pub(crate) fn is_idle(&self) -> bool {
        self.playing.is_none()
            && self.pending.is_none()
            && self.recording.is_none()
            && self.finished.is_none()
            && self.follow_at.is_none()
            && self
                .slots
                .iter()
                .all(|slot| slot.as_ref().is_none_or(|n| n.state == VoiceState::Idle))
    }

    /// Start one frame: fire a follow action or a pending action that is due.
    /// Call it before the arrangement clips of the frame: a launch at a tick
    /// takes the track before an arrangement note of the same tick starts.
    ///
    /// `grid` is the global launch grid: the step in ticks and the bar line
    /// that the steps count from. `signature` gives the grid of a clip with
    /// its own launch grid.
    pub(crate) fn advance(
        &mut self,
        transport: &TransportFrame,
        (grid, origin): (Option<f64>, f64),
        signature: TimeSignature,
    ) {
        if let Some(shift) = self.loop_wrap_shift(transport) {
            self.shift_session(shift, transport.generation);
        }
        self.generation = Some(transport.generation);
        self.position = transport.position;
        self.read_ahead = transport.read_ahead;
        self.samples_per_tick = transport.samples_per_tick;
        if self.transport_playing && !transport.playing {
            self.end_recording(transport.position);
            self.stop_now();
        }
        self.transport_playing = transport.playing;
        if transport.playing {
            self.update_recording(transport);
            self.update_follow(transport, grid);
            self.update_pending(transport, (grid, origin), signature);
            self.update_rounds(transport);
        }
    }

    /// Mix the slot clips of one frame, after [`SessionLane::advance`]. MIDI
    /// clips add their note events to `notes`.
    pub(crate) fn mix(&mut self, transport: &TransportFrame, notes: &mut NoteBuffer) -> (f32, f32) {
        let mut out = (0.0, 0.0);
        for (index, slot) in self.slots.iter_mut().enumerate() {
            let Some(node) = slot.as_mut().filter(|n| n.state != VoiceState::Idle) else {
                continue;
            };
            let first_note = notes.events().len();
            let (left, right) = node.player.next_frame(transport, notes);
            if node.gain < 1.0 {
                notes.scale_velocities(first_note, node.gain);
            }
            out.0 += left;
            out.1 += right;
            let ended = match node.state {
                VoiceState::Releasing => node.player.is_silent(),
                _ => node.rounds.repeat.is_none() && node.player.has_ended(transport),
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

    /// Give the shift in ticks of a loop wrap of the transport at this frame, or `None`.
    ///
    /// Session clips do not follow the arrangement loop: at a wrap they keep
    /// their time, so the launch positions move back by the loop length.
    fn loop_wrap_shift(&self, transport: &TransportFrame) -> Option<f64> {
        let wrapped = self.transport_playing
            && transport.playing
            && self.generation.is_some_and(|g| g != transport.generation)
            && transport.position < self.position
            && transport
                .loop_start
                .is_some_and(|start| (transport.position - start).abs() < 1e-6);
        let expected = self.position + 1.0 / self.samples_per_tick;
        wrapped.then_some(transport.position - expected)
    }

    /// Move the launch positions of the session by `shift` ticks without a jump.
    fn shift_session(&mut self, shift: f64, generation: u64) {
        if self.playing.is_none() && self.recording.is_none() && self.follow_at.is_none() {
            return;
        }
        self.since += shift;
        self.changed_at += shift;
        if let Some(follow) = &mut self.follow_at {
            follow.tick += shift;
        }
        if let Some(recording) = &mut self.recording {
            recording.start += shift;
        }
        for node in self.slots.iter_mut().flatten() {
            if node.state != VoiceState::Idle {
                node.player.shift_launch(shift, generation);
            }
        }
    }

    fn request(&mut self, action: Queued, now: bool) {
        self.request_with(action, now, None);
    }

    /// Make a pending action. `quantization` is the launch grid of the clip,
    /// or `None` for the global launch grid.
    fn request_with(&mut self, action: Queued, now: bool, quantization: Option<Quantization>) {
        let at = if now { FireAt::Now } else { FireAt::NextStep };
        self.pending = Some(Pending {
            quantization,
            ..Pending::new(action, at)
        });
        self.dirty = true;
    }

    /// Give the next random value in `0.0..1.0` (xorshift).
    fn next_random(&mut self) -> f32 {
        let mut x = self.random;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.random = x;
        (x >> 8) as f32 / (1 << 24) as f32
    }

    /// Give the first slot and the slot count of the group of `slot`: the
    /// filled slots next to it without an empty slot between them.
    fn group(&self, slot: usize) -> (usize, usize) {
        let filled = |i: usize| self.slots.get(i).is_some_and(Option::is_some);
        let mut first = slot;
        while first > 0 && filled(first - 1) {
            first -= 1;
        }
        let mut end = slot + 1;
        while filled(end) {
            end += 1;
        }
        (first, end - first)
    }

    /// Fire the follow action of the clip that plays when its tick is due.
    fn update_follow(&mut self, transport: &TransportFrame, grid: Option<f64>) {
        let Some(Follow { slot, tick: at }) = self.follow_at else {
            return;
        };
        if transport.position + GRID_EPSILON < at {
            return;
        }
        self.follow_at = None;
        let Some(follow) = self.slots[slot].as_ref().and_then(|n| n.launch.follow) else {
            return;
        };
        let random = self.next_random();
        let kind = follow.choose(random);
        if kind == FollowKind::Stop {
            self.stop_clip(at);
            self.dirty = true;
            return;
        }
        let (first, count) = self.group(slot);
        let random = self.next_random();
        if let Some(index) = kind.target(slot - first, count, random) {
            self.fire_launch(Launch {
                slot: first + index,
                tick: at,
                generation: transport.generation,
                grid,
                legato: kind != FollowKind::Again,
                velocity: FULL_VELOCITY,
            });
        }
    }

    /// End a recording with a length at its end tick and launch the clip that
    /// the UI thread prepared, if it is there.
    fn update_recording(&mut self, transport: &TransportFrame) {
        let Some(Recording {
            slot,
            start,
            span: Some(span),
        }) = self.recording
        else {
            return;
        };
        let tick = start + span.length;
        if transport.position + GRID_EPSILON < tick {
            return;
        }
        self.end_recording(tick);
        if self.has_clip(slot) {
            self.looped_at = Some(tick);
            self.fire_launch(Launch {
                slot,
                tick,
                generation: transport.generation,
                grid: None,
                legato: false,
                velocity: FULL_VELOCITY,
            });
        }
    }

    /// Calculate the fire tick of the pending action and fire it when it is due.
    fn update_pending(
        &mut self,
        transport: &TransportFrame,
        (grid, origin): (Option<f64>, f64),
        signature: TimeSignature,
    ) {
        let Some(pending) = self.pending.as_mut() else {
            return;
        };
        let position = transport.position;
        let tick = pending.tick(transport, (grid, origin), signature);
        let grid = pending.grid(grid, signature);
        pending.at = FireAt::Tick(tick, transport.generation);
        if pending.wait.is_none_or(|(_, fires)| fires != tick) {
            // A new action, or the position jumped.
            pending.wait = Some((position, tick));
            self.dirty = true;
        }
        if position + GRID_EPSILON >= tick {
            let pending = *pending;
            self.fire(pending, tick, transport.generation, grid);
        }
    }

    fn fire(
        &mut self,
        Pending {
            action,
            velocity,
            span,
            ..
        }: Pending,
        tick: f64,
        generation: u64,
        grid: Option<f64>,
    ) {
        self.pending = None;
        self.dirty = true;
        if action != Queued::EndRecord {
            // A launch and a stop silence the arrangement clips of the track.
            self.taken = true;
        }
        match action {
            Queued::Stop => self.stop_clip(tick),
            Queued::EndRecord => self.end_recording(tick),
            Queued::Record(slot) => {
                self.end_recording(tick);
                self.follow_at = None;
                if let Some(playing) = self.playing.take() {
                    self.changed_at = tick;
                    self.release_slot(playing);
                }
                self.recording = Some(Recording {
                    slot,
                    start: tick,
                    span,
                });
                self.awaits_clip = false;
            }
            Queued::Launch(slot) => {
                self.end_recording(tick);
                self.fire_launch(Launch {
                    slot,
                    tick,
                    generation,
                    grid,
                    legato: true,
                    velocity,
                });
            }
        }
    }

    /// Stop the session clip and the recording at `tick`.
    fn stop_clip(&mut self, tick: f64) {
        self.repeat = None;
        self.follow_at = None;
        self.end_recording(tick);
        if let Some(playing) = self.playing.take() {
            self.changed_at = tick;
            self.release_slot(playing);
        }
    }

    /// End the recording at `tick`, if a recording runs.
    fn end_recording(&mut self, tick: f64) {
        if let Some(recording) = self.recording.take() {
            let end = match recording.span {
                Some(span) => tick.min(recording.start + span.length),
                None => tick,
            };
            self.finished = Some(FinishedRecording {
                slot: recording.slot,
                start: recording.start,
                end,
                length: recording.span.map_or(end - recording.start, |s| s.length),
            });
            self.finished_in = self.generation;
            self.awaits_clip = true;
            self.dirty = true;
        }
    }

    /// Start the clip of a slot. A repeat slot also gets its next launch.
    ///
    /// With legato (allowed by `launch.legato` and on in the clip), the clip
    /// keeps the launch position of the clip that plays: it continues at the
    /// same play position.
    fn fire_launch(&mut self, launch: Launch) {
        let Launch {
            slot,
            tick,
            generation,
            grid,
            ..
        } = launch;
        self.dirty = true;
        let others_play = self
            .playing
            .and_then(|i| self.slots.get(i)?.as_ref())
            .is_some_and(|n| n.state == VoiceState::Playing);
        let (since, in_order) = (self.since, self.in_order);
        let samples_per_tick = self.samples_per_tick;
        let Some(node) = self.slots.get_mut(slot).and_then(Option::as_mut) else {
            return;
        };
        let start = if launch.legato && node.launch.legato && others_play && !in_order {
            since
        } else {
            tick
        };
        node.gain = node.launch.velocity_gain(launch.velocity);
        node.launch_clip(start, tick - start, samples_per_tick);
        node.state = VoiceState::Playing;
        self.follow_at = node.launch.follow.filter(|_| !in_order).and_then(|follow| {
            let time = if follow.linked {
                node.player.length(samples_per_tick).0
            } else {
                follow.time
            };
            // At least one tick, as for a scene: see `ScenePlayer::started`.
            let tick = tick + time.max(1.0);
            (time > 0.0).then_some(Follow { slot, tick })
        });
        self.since = start;
        self.changed_at = tick;
        if let Some(previous) = self.playing.replace(slot)
            && previous != slot
        {
            self.release_slot(previous);
        }
        self.awaits_clip = false;
        if self.repeat == Some(slot)
            && let Some(step) = grid
        {
            self.pending = Some(Pending {
                velocity: launch.velocity,
                ..Pending::new(Queued::Launch(slot), FireAt::Tick(tick + step, generation))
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
        self.follow_at = None;
        self.awaits_clip = false;
        self.dirty = true;
    }

    fn release_slot(&mut self, slot: usize) {
        if let Some(node) = self.slots.get_mut(slot).and_then(Option::as_mut) {
            node.player.release();
            node.state = VoiceState::Releasing;
        }
    }
}

/// A follow action that waits. It fires also after the end of a clip that
/// does not loop.
#[derive(Debug, Clone, Copy)]
struct Follow {
    /// The slot with the follow action.
    slot: usize,
    /// The tick where it fires.
    tick: f64,
}

/// A launch that fires now.
#[derive(Debug, Clone, Copy)]
struct Launch {
    /// The slot (scene index).
    slot: usize,
    /// The launch tick.
    tick: f64,
    /// The transport generation of the tick.
    generation: u64,
    /// The grid step of a repeat slot, or `None`.
    grid: Option<f64>,
    /// Tells if the legato setting of the clip can act.
    legato: bool,
    /// The launch velocity from 1 to 127.
    velocity: u8,
}

/// Give the first grid step at or after `position`. No grid gives `position`.
pub(crate) fn next_step(position: f64, grid: Option<f64>, origin: f64) -> f64 {
    match grid {
        Some(step) => origin + ((position - origin - GRID_EPSILON) / step).ceil().max(0.0) * step,
        None => position,
    }
}

#[cfg(test)]
mod tests;
