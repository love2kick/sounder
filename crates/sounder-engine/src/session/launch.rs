//! The launch and the stop of clips in a lane.

use sounder_core::time::TimeSignature;
use sounder_model::Quantization;

use super::follow::Follow;
use super::pending::{FireAt, Pending};
use super::recording::Recording;
use super::slot_player::VoiceState;
use super::{FULL_VELOCITY, GRID_EPSILON, Queued, SessionLane};
use crate::clip::TransportFrame;

impl SessionLane {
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

    pub(super) fn request(&mut self, action: Queued, now: bool) {
        self.request_with(action, now, None);
    }

    /// Make a pending action. `quantization` is the launch grid of the clip,
    /// or `None` for the global launch grid.
    pub(super) fn request_with(
        &mut self,
        action: Queued,
        now: bool,
        quantization: Option<Quantization>,
    ) {
        let at = if now { FireAt::Now } else { FireAt::NextStep };
        self.pending = Some(Pending {
            quantization,
            ..Pending::new(action, at)
        });
        self.dirty = true;
    }

    /// Calculate the fire tick of the pending action and fire it when it is due.
    pub(super) fn update_pending(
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
    pub(super) fn stop_clip(&mut self, tick: f64) {
        self.repeat = None;
        self.follow_at = None;
        self.end_recording(tick);
        if let Some(playing) = self.playing.take() {
            self.changed_at = tick;
            self.release_slot(playing);
        }
    }

    /// Start the clip of a slot. A repeat slot also gets its next launch.
    ///
    /// With legato (allowed by `launch.legato` and on in the clip), the clip
    /// keeps the launch position of the clip that plays: it continues at the
    /// same play position.
    pub(super) fn fire_launch(&mut self, launch: Launch) {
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
    pub(super) fn stop_now(&mut self) {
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

/// A launch that fires now.
#[derive(Debug, Clone, Copy)]
pub(super) struct Launch {
    /// The slot (scene index).
    pub(super) slot: usize,
    /// The launch tick.
    pub(super) tick: f64,
    /// The transport generation of the tick.
    pub(super) generation: u64,
    /// The grid step of a repeat slot, or `None`.
    pub(super) grid: Option<f64>,
    /// Tells if the legato setting of the clip can act.
    pub(super) legato: bool,
    /// The launch velocity from 1 to 127.
    pub(super) velocity: u8,
}
