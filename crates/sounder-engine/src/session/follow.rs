//! The follow actions of a lane.

use sounder_model::FollowKind;

use super::launch::Launch;
use super::{FULL_VELOCITY, GRID_EPSILON, SessionLane};
use crate::clip::TransportFrame;

impl SessionLane {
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
    pub(super) fn update_follow(&mut self, transport: &TransportFrame, grid: Option<f64>) {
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
}

/// A follow action that waits. It fires also after the end of a clip that
/// does not loop.
#[derive(Debug, Clone, Copy)]
pub(super) struct Follow {
    /// The slot with the follow action.
    pub(super) slot: usize,
    /// The tick where it fires.
    pub(super) tick: f64,
}
