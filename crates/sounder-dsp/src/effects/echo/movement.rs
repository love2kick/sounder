//! The modulation of the read positions: a sine, or the wow, the flutter and
//! the drift of a tape.

use super::shape::{SWING_CENTS, SWING_PART, SWING_SECONDS};
use crate::approx;
use crate::oversample::PART;
use crate::smoothed::{Glide, approach};

/// The time in seconds in which the amount, the shape and the rate go over
/// their range. A faster change is a bend of the pitch.
const MOVE_SECONDS: f32 = 0.5;

/// The parts of the pitch change of a tape: the slow sine, the fast sine and the drift.
const WOW: f32 = 0.6;
const FLUTTER: f32 = 0.15;
const DRIFT: f32 = 0.25;

/// The rate in Hz of the fast sine of a tape.
const FLUTTER_HZ: f32 = 6.3;
/// The time in seconds between two random places of the drift.
const DRIFT_SECONDS: f32 = 2.5;

/// The first number of the drift. It is fixed, so each render is the same.
const SEED: u32 = 0x2545_f491;

/// The random places of the drift, with a smooth way between them.
#[derive(Debug, Clone, Copy)]
struct Drift {
    seed: u32,
    from: f32,
    to: f32,
    /// The part of the way that is done.
    place: f32,
}

impl Drift {
    const START: Self = Self {
        seed: SEED,
        from: 0.0,
        to: 0.0,
        place: 1.0,
    };

    /// Go on by a part of the way and give the place from -1 to 1.
    fn next(&mut self, step: f32) -> f32 {
        self.place += step;
        if self.place >= 1.0 {
            self.place = (self.place - 1.0).min(1.0);
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 17;
            self.seed ^= self.seed << 5;
            self.from = self.to;
            self.to = self.seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
        }
        let place = self.place;
        self.from + (self.to - self.from) * place * place * (3.0 - 2.0 * place)
    }
}

/// The values that the movement follows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Target {
    /// The modulation from 0 to 1.
    pub(super) amount: f32,
    /// The shape: 0 is a tape, 1 is a sine.
    pub(super) shape: f32,
    /// The rate in Hz.
    pub(super) hz: f32,
}

/// The movement of the read positions.
#[derive(Debug, Clone)]
pub(super) struct Movement {
    rate: f32,
    now: Target,
    phase: f32,
    flutter: f32,
    drift: Drift,
    /// The way in frames of each side, for the old and the new times.
    pub(super) ways: [[Glide; 2]; 2],
}

impl Movement {
    pub(super) fn new(rate: f32) -> Self {
        Self {
            rate,
            now: Target {
                amount: 0.0,
                shape: 0.0,
                hz: 1.0,
            },
            phase: 0.0,
            flutter: 0.0,
            drift: Drift::START,
            ways: [[Glide::at(0.0); 2]; 2],
        }
    }

    /// Start from the first place with the values of `target`: a sound comes
    /// into an empty line.
    pub(super) fn start(&mut self, target: Target) {
        *self = Self {
            now: target,
            ..Self::new(self.rate)
        };
    }

    /// Set the values that have no sound now: the movement is off.
    pub(super) fn prepare(&mut self, target: Target) {
        if self.now.amount == 0.0 {
            (self.now.shape, self.now.hz) = (target.shape, target.hz);
        }
    }

    /// Tell if nothing moves the positions.
    pub(super) fn is_off(&self) -> bool {
        self.now.amount == 0.0 && self.ways.as_flattened().iter().all(Glide::is_zero)
    }

    /// Tell if the values are the ones of `target`.
    pub(super) fn is_at(&self, target: Target) -> bool {
        self.now == target || target.amount == 0.0 && self.is_off()
    }

    /// Move by one part. `times` has the old and the new times in frames.
    pub(super) fn step(&mut self, target: Target, times: [[f32; 2]; 2]) {
        for way in self.ways.as_flattened_mut() {
            way.settle();
        }
        if self.now.amount == 0.0 && target.amount == 0.0 {
            for way in self.ways.as_flattened_mut() {
                way.to = 0.0;
            }
            return;
        }
        self.prepare(target);
        let step = PART as f32 / (MOVE_SECONDS * self.rate);
        let now = &mut self.now;
        now.amount = approach(now.amount, target.amount, step);
        now.shape = approach(now.shape, target.shape, step);
        if now.hz != target.hz {
            // The rate goes over its range (100 times) in the same time.
            let most = 1.0 + 4.6 * step;
            now.hz = target.hz.clamp(now.hz / most, now.hz * most);
        }
        let now = self.now;

        let seconds = PART as f32 / self.rate;
        self.phase = approx::wrap(self.phase + now.hz * seconds);
        self.flutter = approx::wrap(self.flutter + FLUTTER_HZ * seconds);
        let drift = self.drift.next(seconds / DRIFT_SECONDS);
        // The change of the pitch is the change of the delay for each frame.
        let bend = approx::exp2(now.amount * SWING_CENTS / 1_200.0) - 1.0;
        let depth = |hz: f32| bend / (std::f32::consts::TAU * hz);
        let (wow, flutter) = (WOW * depth(now.hz), FLUTTER * depth(FLUTTER_HZ));
        // The steepest point of the way between two places is 3 / DRIFT_SECONDS.
        let wander = DRIFT * bend * DRIFT_SECONDS / 3.0;
        // Both sides are on one tape. The sine is a quarter later on the right side.
        let tape = wow * approx::sin_cycles_positive(self.phase)
            + flutter * approx::sin_cycles_positive(self.flutter)
            + wander * drift;
        let largest = [wow + flutter + wander, depth(now.hz)];
        let largest = largest[0] + (largest[1] - largest[0]) * now.shape;
        for (ways, times) in self.ways.iter_mut().zip(times) {
            for (side, (way, time)) in ways.iter_mut().zip(times).enumerate() {
                let sine = approx::sin_cycles(self.phase - 0.25 * side as f32) * depth(now.hz);
                let seconds = tape + (sine - tape) * now.shape;
                let most = SWING_SECONDS.min(SWING_PART * time / self.rate);
                way.to = seconds * (most / largest.max(most)) * self.rate;
            }
        }
    }

    /// End the line to the places now: there is no sound that could click.
    pub(super) fn settle(&mut self) {
        for way in self.ways.as_flattened_mut() {
            way.settle();
        }
    }
}
