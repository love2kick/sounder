//! The ducking of a wet sound: a louder input makes it quieter.

use sounder_core::level::db_to_gain;

use super::{level_db, time_coefficient};
use crate::smoothed::Glide;

/// The times in seconds in which the ducking follows a louder and a quieter input.
const ATTACK: f32 = 0.005;
const RELEASE: f32 = 0.25;

/// The level under which an input counts as silence for the ducking (-120 dB).
const DETECTOR_END: f32 = 1e-6;

/// The input level in dB where the ducking starts, the range in which it
/// grows, and the most that it takes away.
const DUCK_FROM: f32 = -36.0;
const DUCK_RANGE: f32 = 24.0;
const DUCK_MOST: f32 = 24.0;

/// The ducking: a louder input makes the wet sound quieter.
#[derive(Debug, Clone)]
pub(super) struct Ducker {
    attack: f32,
    release: f32,
    /// The followed peak of the input.
    level: f32,
    pub(super) gain: Glide,
    /// The change of the wet sound in dB, 0 or less.
    pub(super) reduction: f32,
}

impl Ducker {
    pub(super) fn new(rate: f32) -> Self {
        Self {
            attack: 1.0 - time_coefficient(ATTACK, rate),
            release: 1.0 - time_coefficient(RELEASE, rate),
            level: 0.0,
            gain: Glide::at(1.0),
            reduction: 0.0,
        }
    }

    /// Tell if the ducking has nothing to do.
    pub(super) fn is_clear(&self) -> bool {
        self.level == 0.0 && self.gain.from == 1.0 && self.gain.to == 1.0
    }

    pub(super) fn reset(&mut self) {
        self.level = 0.0;
        self.gain = Glide::at(1.0);
        self.reduction = 0.0;
    }

    /// Set the gain for the end of the next part from the level now.
    pub(super) fn plan(&mut self, amount: f32) {
        self.gain.settle();
        if amount == 0.0 {
            self.level = 0.0;
        }
        self.reduction = if self.level > 0.0 {
            let over = (level_db(self.level) - DUCK_FROM) / DUCK_RANGE;
            -DUCK_MOST * amount * over.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.gain.to = db_to_gain(self.reduction);
    }

    /// Follow the input of the device.
    pub(super) fn follow(&mut self, part: &[(f32, f32)]) {
        let mut level = self.level;
        for (left, right) in part {
            let peak = left.abs().max(right.abs());
            let speed = if peak > level {
                self.attack
            } else {
                self.release
            };
            level += (peak - level) * speed;
            if level < DETECTOR_END && peak < DETECTOR_END {
                level = 0.0;
            }
        }
        self.level = level;
    }
}
