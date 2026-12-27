//! The envelope follower: the level of the input as an output from 0 to 1.
//!
//! The way of the input: the side-chain, the low cut and the high cut, the gain, the floor (what is
//! under it counts as silence), and the attack and the release.

use super::initial;
use crate::device::Device;
use crate::effects::detector::{HIGH_OFF, LOW_OFF, SideCut};
use crate::param::{ParamInfo, Unit};
use crate::trace::{ModulatorTrace, Movement, TracePoint};

/// The parameter index of the input gain.
pub const GAIN: usize = 0;
/// The parameter index of the attack time.
pub const ATTACK: usize = 1;
/// The parameter index of the release time.
pub const RELEASE: usize = 2;
/// The parameter index of the level that gives the output 0.
pub const FLOOR: usize = 3;
/// The parameter index of the low cut of the input. Its lowest value is off.
pub const LOW_CUT: usize = 4;
/// The parameter index of the high cut of the input. Its highest value is off.
pub const HIGH_CUT: usize = 5;

/// The number of parameters.
const COUNT: usize = 6;

/// The parameters of the envelope follower.
pub static PARAMS: [ParamInfo; COUNT] = [
    ParamInfo::linear("Gain", -24.0, 24.0, 0.0, Unit::Decibels),
    ParamInfo::log("Attack", 0.000_1, 0.5, 0.005, Unit::Seconds),
    ParamInfo::log("Release", 0.005, 2.0, 0.15, Unit::Seconds),
    ParamInfo::linear("Floor", 0.0, 0.9, 0.0, Unit::Percent),
    ParamInfo::log("Low cut", LOW_OFF, 2_000.0, LOW_OFF, Unit::Hertz),
    ParamInfo::log("High cut", 200.0, HIGH_OFF, HIGH_OFF, Unit::Hertz),
];

/// Give the level that the output goes to at an input `level` after the gain: 0 at the
/// `floor` and under it, 1 at full level.
#[inline]
pub fn over_floor(level: f32, floor: f32) -> f32 {
    // A NaN of a broken input is 1 here and not a NaN, which would stay in the level.
    let part = ((level - floor) / (1.0 - floor)).min(1.0);
    if part > 0.0 { part } else { 0.0 }
}

/// An envelope follower: the level of the input, or of the side-chain input
/// when the device has one. The output goes from 0 to 1.
#[derive(Debug, Clone)]
pub struct EnvelopeFollower {
    sample_rate: f32,
    values: [f32; COUNT],
    /// The gain of the input as a factor.
    gain: f32,
    /// The coefficients of the attack and the release (one-pole).
    attack: f32,
    release: f32,
    /// Tells if a cut is on.
    is_filtered: bool,
    cuts: [SideCut; 2],
    /// The side-chain frame of the next process call, if the device has a side-chain input.
    side: Option<(f32, f32)>,
    level: f32,
    is_traced: bool,
    /// The input and the output since the last point for the window.
    seen: Option<ModulatorTrace>,
}

impl EnvelopeFollower {
    /// Make an envelope follower for a sample rate in Hz with the parameter values `params`.
    pub fn new(sample_rate: f32, params: &[f32]) -> Self {
        let mut follower = Self {
            sample_rate,
            values: std::array::from_fn(|i| initial(&PARAMS, params, i)),
            gain: 1.0,
            attack: 0.0,
            release: 0.0,
            is_filtered: false,
            cuts: [
                SideCut::new(true, LOW_OFF, sample_rate),
                SideCut::new(false, HIGH_OFF, sample_rate),
            ],
            side: None,
            level: 0.0,
            is_traced: false,
            seen: None,
        };
        follower.update();
        follower
    }

    /// Make the coefficients from the parameter values.
    fn update(&mut self) {
        let coefficient = |seconds: f32| (-1.0 / (seconds * self.sample_rate)).exp();
        self.gain = sounder_core::level::db_to_gain(self.values[GAIN]);
        self.attack = coefficient(self.values[ATTACK]);
        self.release = coefficient(self.values[RELEASE]);
        self.is_filtered = [self.values[LOW_CUT], self.values[HIGH_CUT]] != [LOW_OFF, HIGH_OFF];
        if !self.is_filtered {
            self.cuts.iter_mut().for_each(SideCut::rest);
        }
    }

    /// Filter a frame of the input.
    fn filter(&mut self, mut frame: (f32, f32)) -> (f32, f32) {
        for (cut, index) in self.cuts.iter_mut().zip([LOW_CUT, HIGH_CUT]) {
            frame = cut.process(frame, self.values[index], self.sample_rate);
        }
        frame
    }
}

impl Device for EnvelopeFollower {
    fn set_param(&mut self, index: usize, value: f32) {
        if let Some(info) = PARAMS.get(index) {
            self.values[index] = info.clamp(value);
            self.update();
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut input = self.side.take().unwrap_or((left, right));
        if self.is_filtered {
            input = self.filter(input);
        }
        let input = input.0.abs().max(input.1.abs()) * self.gain;
        let target = over_floor(input, self.values[FLOOR]);
        let coefficient = if target > self.level {
            self.attack
        } else {
            self.release
        };
        self.level = target + (self.level - target) * coefficient;
        if self.is_traced {
            let now = ModulatorTrace::of(self.level, input);
            self.seen = Some(self.seen.map_or(now, |seen| seen.joined(now)));
        }
        (left, right)
    }

    fn set_sidechain(&mut self, left: f32, right: f32) {
        self.side = Some((left, right));
    }

    fn reset(&mut self) {
        self.level = 0.0;
        self.cuts.iter_mut().for_each(SideCut::rest);
    }

    fn set_traced(&mut self, on: bool) {
        (self.is_traced, self.seen) = (on, None);
    }

    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        self.is_traced.then(|| TracePoint {
            seconds,
            movement: Movement {
                envelope: self.level,
                ..Movement::NONE
            },
            modulator: self.seen.take(),
            ..TracePoint::SILENCE
        })
    }

    fn display_value(&self) -> f32 {
        self.level
    }

    fn modulation(&self) -> Option<f32> {
        Some(self.level)
    }

    fn modulation_is_bipolar(&self) -> bool {
        false
    }
}
