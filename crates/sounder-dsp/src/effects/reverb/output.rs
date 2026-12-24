//! The parts after the tail: the cut filters and the ducking.

use sounder_core::level::db_to_gain;

use super::Stereo;
use crate::effects::{level_db, time_coefficient};
use crate::filter::{Svf, SvfCoefficients};
use crate::oversample::PART;
use crate::smoothed::{Glide, Switch};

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

/// The largest factor of the frequency of a cut for each part: 10 octaves in 20 ms at 48 kHz.
const SWEEP: f32 = 1.26;

/// Give the filter of a cut at a frequency in Hz (12 dB per octave, flat in
/// its pass band). A biquad clicks when its frequency moves far.
pub(super) fn cut_filter(hz: f32, rate: f32) -> SvfCoefficients {
    SvfCoefficients::new(hz, std::f32::consts::SQRT_2, rate)
}

/// A low cut or a high cut that is off at the end of its range.
#[derive(Debug, Clone)]
pub(super) struct Cut {
    /// Tells if it removes the low frequencies.
    is_low: bool,
    /// The frequency in Hz that turns the cut off.
    off_at: f32,
    on: Switch,
    /// The part of the filtered sound.
    level: Glide,
    states: [Svf; 2],
    filter: SvfCoefficients,
    /// The frequency in Hz of the filter now.
    hz: f32,
}

impl Cut {
    pub(super) fn new(is_low: bool, off_at: f32, hz: f32, rate: f32) -> Self {
        let on = hz != off_at;
        Self {
            is_low,
            off_at,
            on: Switch::new(on, rate),
            level: Glide::at(if on { 1.0 } else { 0.0 }),
            states: [Svf::new(); 2],
            filter: cut_filter(hz, rate),
            hz,
        }
    }

    /// Start again at a frequency, without a sound and without a fade.
    pub(super) fn restart(&mut self, hz: f32, rate: f32) {
        *self = Self::new(self.is_low, self.off_at, hz, rate);
    }

    /// Go one part towards the frequency `target` in Hz. A cut goes on and off
    /// at one frequency, not in a sweep from the end of the range.
    pub(super) fn plan(&mut self, target: f32, rate: f32) {
        self.level.settle();
        let was_off = self.on.is_off();
        self.on.set(target != self.off_at);
        if self.on.is_off() {
            self.reset();
            return;
        }
        if target != self.off_at && target != self.hz {
            self.hz = if was_off {
                target
            } else {
                target.clamp(self.hz / SWEEP, self.hz * SWEEP)
            };
            self.filter = cut_filter(self.hz, rate);
        }
        self.level.to = self.on.skip(PART);
    }

    /// Tell if no fade and no sweep to `target` runs.
    pub(super) fn is_idle(&self, target: f32) -> bool {
        self.on.is_off() || self.on.is_full() && self.hz == target
    }

    /// Tell if no sound is in the filter.
    pub(super) fn is_clear(&self) -> bool {
        self.states.iter().all(Svf::is_clear)
    }

    pub(super) fn reset(&mut self) {
        self.states = [Svf::new(); 2];
    }

    /// Filter the first `count` frames in place.
    pub(super) fn process(&mut self, start: usize, count: usize, sides: &mut Stereo) {
        if self.level.is_zero() {
            return;
        }
        let level = self.level.line(start);
        for (state, side) in self.states.iter_mut().zip(sides) {
            for (x, level) in side[..count].iter_mut().zip(level) {
                let out = state.process_with(*x, &self.filter);
                let out = if self.is_low { out.high } else { out.low };
                *x += (out - *x) * level;
            }
        }
    }
}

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
