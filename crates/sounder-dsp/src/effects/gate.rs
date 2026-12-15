//! A stereo noise gate with hold, hysteresis and an optional side-chain.
//!
//! The gate opens when the level of the detector signal goes above the
//! threshold. It closes when the level stays below the threshold minus the
//! hysteresis ("Return") for the hold time. When it is closed, the signal
//! falls by the range. The detector is the louder side of the input, or of the
//! side-chain input if the engine gives one.

use sounder_core::level::db_to_gain;

use super::Ramps;
use crate::device::Device;
use crate::param::{ParamInfo, Unit};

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

/// The parameters of the gate.
pub static PARAMS: [ParamInfo; 6] = [
    ParamInfo::linear("Threshold", -80.0, 0.0, -40.0, Unit::Decibels),
    ParamInfo::linear("Return", 0.0, 24.0, 3.0, Unit::Decibels),
    ParamInfo::linear("Range", -80.0, 0.0, -80.0, Unit::Decibels),
    ParamInfo::log("Attack", 0.000_1, 0.05, 0.001, Unit::Seconds),
    ParamInfo::log("Hold", 0.001, 0.5, 0.02, Unit::Seconds),
    ParamInfo::log("Release", 0.005, 2.0, 0.1, Unit::Seconds),
];

/// The noise gate.
#[derive(Debug, Clone)]
pub struct Gate {
    rate: f32,
    ramps: Ramps<6>,
    /// Tells if the gate is open.
    open: bool,
    /// The frames that the gate stays open after the level fell.
    hold_left: u32,
    /// The current gain as a linear value between the range gain and 1.
    gain: f32,
    attack: f32,
    release: f32,
    /// The side-chain frame for the next frame, if the engine gave one.
    side: Option<(f32, f32)>,
}

impl Gate {
    /// Make a gate for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        let closed = db_to_gain(ramps.get(RANGE));
        let mut gate = Self {
            rate,
            ramps,
            open: false,
            hold_left: 0,
            gain: closed,
            attack: 0.0,
            release: 0.0,
            side: None,
        };
        gate.update_times();
        gate
    }

    fn update_times(&mut self) {
        let coefficient = |seconds: f32| (-1.0 / (seconds * self.rate)).exp();
        self.attack = coefficient(self.ramps.target(ATTACK));
        self.release = coefficient(self.ramps.target(RELEASE));
    }
}

impl Device for Gate {
    fn set_param(&mut self, index: usize, value: f32) {
        if self.ramps.set(index, value) && matches!(index, ATTACK | RELEASE) {
            self.update_times();
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let (side_left, side_right) = self.side.take().unwrap_or((left, right));
        let peak = side_left.abs().max(side_right.abs());
        let level = if peak > 0.0 {
            20.0 * peak.log10()
        } else {
            f32::NEG_INFINITY
        };
        let threshold = self.ramps.get(THRESHOLD);
        if level >= threshold {
            self.open = true;
            self.hold_left = (self.ramps.get(HOLD) * self.rate) as u32;
        } else if level < threshold - self.ramps.get(RETURN) {
            if self.hold_left > 0 {
                self.hold_left -= 1;
            } else {
                self.open = false;
            }
        }
        let (target, coefficient) = if self.open {
            (1.0, self.attack)
        } else {
            (db_to_gain(self.ramps.get(RANGE)), self.release)
        };
        self.gain = target + coefficient * (self.gain - target);
        (left * self.gain, right * self.gain)
    }

    fn set_sidechain(&mut self, left: f32, right: f32) {
        self.side = Some((left, right));
    }

    fn gain_reduction(&self) -> f32 {
        if self.gain > 0.0 {
            (20.0 * self.gain.log10()).min(0.0)
        } else {
            -120.0
        }
    }

    fn reset(&mut self) {
        self.open = false;
        self.hold_left = 0;
        self.gain = db_to_gain(self.ramps.get(RANGE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::defaults;

    fn gate() -> Gate {
        Gate::new(48_000.0, &defaults(&PARAMS))
    }

    fn run(gate: &mut Gate, level: f32, frames: usize) -> f32 {
        let mut out = 0.0;
        for _ in 0..frames {
            out = gate.process(level, level).0;
        }
        out
    }

    #[test]
    fn quiet_signal_is_closed_and_loud_signal_opens() {
        let mut g = gate();
        assert!(run(&mut g, 0.001, 4800).abs() < 0.001 * 0.01);
        let loud = run(&mut g, 0.5, 4800);
        assert!((loud - 0.5).abs() < 1e-3, "{loud}");
    }

    #[test]
    fn gate_closes_after_hold_and_release() {
        let mut g = gate();
        run(&mut g, 0.5, 4800);
        // Inside the hold time (20 ms = 960 frames) the gate stays open.
        let held = run(&mut g, 0.001, 480);
        assert!((held - 0.001).abs() < 1e-5, "{held}");
        let closed = run(&mut g, 0.001, 48_000);
        assert!(closed.abs() < 1e-6, "{closed}");
        assert!(g.gain_reduction() < -60.0);
    }

    #[test]
    fn sidechain_controls_the_gate() {
        let mut g = gate();
        let mut out = 0.0;
        for _ in 0..4800 {
            g.set_sidechain(0.5, 0.5);
            out = g.process(0.001, 0.001).0;
        }
        assert!((out - 0.001).abs() < 1e-5, "{out}");
    }
}
