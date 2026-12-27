//! A stereo noise gate with hold, hysteresis and an optional side-chain.
//!
//! The gate opens when the level of the detector signal goes above the
//! threshold. It closes when the level stays below the threshold minus the
//! hysteresis ("Return") for the hold time: each peak over this closing level starts
//! the hold time again. When it is closed, the signal
//! falls by the range. The detector is the louder side of the input, or of the
//! side-chain input if the engine gives one.
//!
//! The detector ([`super::detector`]) can filter the side-chain. While the filter,
//! the listening and the picture are off, the gate runs a plain path without it.

use sounder_core::level::db_to_gain;

use super::detector::{self, Detector, Settings};
use super::{FLOOR_DB, Ramps, level_db, time_coefficient};
use crate::device::Device;
use crate::param::{ParamInfo, Unit};
use crate::trace::{GateState, TracePoint};

/// The parameter index of the threshold.
pub const THRESHOLD: usize = 0;
/// The parameter index of the hysteresis: the gate closes this much below the threshold.
pub const RETURN: usize = 1;
/// The parameter index of the attenuation of the closed gate.
pub const RANGE: usize = 2;
/// The parameter index of the attack time.
pub const ATTACK: usize = 3;
/// The parameter index of the hold time.
pub const HOLD: usize = 4;
/// The parameter index of the release time.
pub const RELEASE: usize = 5;
/// The parameter index of the low cut of the side-chain.
pub const LOW_CUT: usize = 6;
/// The parameter index of the high cut of the side-chain.
pub const HIGH_CUT: usize = 7;

/// The number of parameters.
const COUNT: usize = 8;

/// The index of a value that is no parameter: above 0.5, the output is the
/// side-chain after its filter. The project never has it.
pub const LISTEN: usize = COUNT;

/// The parameters of the gate. The defaults of the last two do not change the sound.
pub static PARAMS: [ParamInfo; COUNT] = [
    ParamInfo::linear("Threshold", -80.0, 0.0, -40.0, Unit::Decibels),
    ParamInfo::linear("Return", 0.0, 24.0, 3.0, Unit::Decibels),
    ParamInfo::linear("Range", -80.0, 0.0, -80.0, Unit::Decibels),
    ParamInfo::log("Attack", 0.000_1, 0.05, 0.001, Unit::Seconds),
    ParamInfo::log("Hold", 0.001, 0.5, 0.02, Unit::Seconds),
    ParamInfo::log("Release", 0.005, 2.0, 0.1, Unit::Seconds),
    detector::LOW_CUT,
    detector::HIGH_CUT,
];

/// The noise gate.
#[derive(Debug, Clone)]
pub struct Gate {
    rate: f32,
    ramps: Ramps<COUNT>,
    /// Tells if the gate is open.
    open: bool,
    /// Tells if the level is under the threshold minus the hysteresis.
    is_under: bool,
    /// The frames that the gate stays open after the level fell.
    hold_left: u32,
    /// The current gain as a linear value between the range gain and 1.
    gain: f32,
    /// The range in dB and its factor: the power function runs only when the range moves.
    closed: (f32, f32),
    attack: f32,
    release: f32,
    detector: Detector,
    /// Tells if the hold time adds up all frames under the closing level, also with
    /// louder ones between them.
    adds_hold: bool,
    /// The most open state since the last point of the trace.
    seen: GateState,
    /// The highest level of the side-chain before its filter since the last point of the trace.
    seen_input: f32,
    /// Tells if the detector runs. Else the plain path runs.
    is_full: bool,
    /// The side-chain frame for the next frame, if the engine gave one.
    side: Option<(f32, f32)>,
}

impl Gate {
    /// Make a gate for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        let range = ramps.get(RANGE);
        let closed = (range, db_to_gain(range));
        let mut gate = Self {
            rate,
            ramps,
            open: false,
            is_under: true,
            hold_left: 0,
            gain: closed.1,
            closed,
            attack: 0.0,
            release: 0.0,
            detector: Detector::new(rate),
            adds_hold: false,
            seen: GateState::Closed,
            seen_input: 0.0,
            is_full: true,
            side: None,
        };
        gate.update_times();
        gate.choose_path();
        gate
    }

    /// Add up the hold time over the peaks if `is_old`: a gate of an older project keeps its
    /// samples. There a sound between the threshold and the closing level closes the gate,
    /// because each wave goes through 0 and uses a part of the hold time.
    pub fn keep_hold(mut self, is_old: bool) -> Self {
        self.adds_hold = is_old;
        self
    }

    fn update_times(&mut self) {
        self.attack = time_coefficient(self.ramps.target(ATTACK), self.rate);
        self.release = time_coefficient(self.ramps.target(RELEASE), self.rate);
    }

    /// The values of the detector at this frame.
    fn settings(&self) -> Settings {
        Settings {
            is_rms: false,
            cuts: [self.ramps.get(LOW_CUT), self.ramps.get(HIGH_CUT)],
        }
    }

    /// Go back to the plain path if no function needs the detector.
    fn choose_path(&mut self) {
        self.is_full = self.detector.is_needed() || !self.settings().is_plain();
        if !self.is_full {
            self.detector.rest();
        }
    }

    /// The state for the window.
    fn state(&self) -> GateState {
        match (self.open, self.is_under) {
            (false, _) => GateState::Closed,
            (true, true) => GateState::Hold,
            (true, false) => GateState::Open,
        }
    }

    /// Process one frame. The plain path (`FULL` is false) gives the same
    /// samples as the full one while the filter and the listening are off.
    #[inline]
    fn step<const FULL: bool>(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let side = self.side.take().unwrap_or((left, right));
        let level = if FULL {
            let settings = self.settings();
            self.detector.level(side, settings)
        } else {
            level_db(side.0.abs().max(side.1.abs()))
        };
        let threshold = self.ramps.get(THRESHOLD);
        self.is_under = level < threshold - self.ramps.get(RETURN);
        self.open |= level >= threshold;
        if level >= threshold || self.open && !self.is_under && !self.adds_hold {
            self.hold_left = (self.ramps.get(HOLD) * self.rate) as u32;
        } else if self.is_under {
            if self.hold_left > 0 {
                self.hold_left -= 1;
            } else {
                self.open = false;
            }
        }
        let (target, coefficient) = if self.open {
            (1.0, self.attack)
        } else {
            let range = self.ramps.get(RANGE);
            if range != self.closed.0 {
                self.closed = (range, db_to_gain(range));
            }
            (self.closed.1, self.release)
        };
        self.gain = target + coefficient * (self.gain - target);
        let out = (left * self.gain, right * self.gain);
        if !FULL {
            return out;
        }
        self.seen = self.seen.max(self.state());
        self.seen_input = self.seen_input.max(side.0.abs()).max(side.1.abs());
        // The gain moves slowly: `take_trace` measures it one time for each point.
        self.detector.finish(out, level, 0.0)
    }
}

impl Device for Gate {
    /// Change parameter `index`, or the listening to the side-chain ([`LISTEN`]).
    fn set_param(&mut self, index: usize, value: f32) {
        if index == LISTEN {
            self.detector.set_listen(value >= 0.5);
        } else if !self.ramps.set(index, value) {
            return;
        }
        match index {
            ATTACK | RELEASE => self.update_times(),
            LOW_CUT.. => self.choose_path(),
            _ => {}
        }
    }

    /// Set all parameters. A new project state ends the listening, if it has
    /// no value for [`LISTEN`].
    fn set_params(&mut self, params: &[f32]) {
        for (index, value) in params.iter().take(COUNT).enumerate() {
            self.set_param(index, *value);
        }
        self.set_param(LISTEN, params.get(LISTEN).copied().unwrap_or(0.0));
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if !self.is_full {
            return self.step::<false>(left, right);
        }
        let out = self.step::<true>(left, right);
        self.choose_path();
        out
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        if self.is_full {
            for frame in &mut *frames {
                *frame = self.step::<true>(frame.0, frame.1);
            }
            self.choose_path();
        } else {
            for frame in &mut *frames {
                *frame = self.step::<false>(frame.0, frame.1);
            }
        }
    }

    fn set_sidechain(&mut self, left: f32, right: f32) {
        self.side = Some((left, right));
    }

    fn gain_reduction(&self) -> f32 {
        if self.gain > 0.0 {
            (20.0 * self.gain.log10()).min(0.0)
        } else {
            FLOOR_DB
        }
    }

    fn set_traced(&mut self, on: bool) {
        self.detector.set_traced(on);
        self.seen = self.state();
        self.seen_input = 0.0;
        self.choose_path();
    }

    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        let point = self.detector.take_trace(seconds, self.gain_reduction())?;
        let now = self.state();
        let gate = std::mem::replace(&mut self.seen, now);
        let output = level_db(std::mem::take(&mut self.seen_input));
        Some(TracePoint {
            gate,
            output,
            ..point
        })
    }

    fn reset(&mut self) {
        self.open = false;
        self.is_under = true;
        self.hold_left = 0;
        self.gain = db_to_gain(self.ramps.get(RANGE));
        self.detector.rest();
    }
}

#[cfg(test)]
mod tests;
