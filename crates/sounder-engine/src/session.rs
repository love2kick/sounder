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
use sounder_model::{SlotClip, TrackModel};

use crate::clip::{ClipPlayer, TransportFrame};
use crate::midi::NoteBuffer;
use crate::midi_player::MidiPlayer;
use follow::Follow;
use pending::Pending;
use recording::Recording;
use rounds::Rounds;
use slot_player::{SlotNode, SlotPlayer, VoiceState};

mod follow;
mod launch;
mod pending;
mod presses;
mod recording;
mod rounds;
mod slot_player;
mod take_state;

pub(crate) use pending::next_step;
pub use recording::FinishedRecording;
pub(crate) use recording::RecordSpan;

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

    /// Give the status if it changed since the last call. `report` gives `false`
    /// if it cannot take the status now: then the next call tries again.
    pub(crate) fn report_change(&mut self, report: impl FnOnce(LaneStatus) -> bool) {
        if self.dirty && report(self.status()) {
            self.dirty = false;
        }
    }

    /// Follow the order mode of the lines. The follow actions rest in it.
    pub(crate) fn set_in_order(&mut self, on: bool) {
        self.in_order = on;
        if on {
            self.follow_at = None;
        }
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
}

#[cfg(test)]
mod tests;
