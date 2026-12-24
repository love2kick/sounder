//! The utility effect: gain, pan and stereo width.

use sounder_core::level::db_to_gain;

use super::Ramps;
use crate::device::Device;
use crate::pan::constant_power_pan;
use crate::param::{ParamInfo, Unit};

/// The parameter index of the gain.
pub const GAIN: usize = 0;
/// The parameter index of the pan.
pub const PAN: usize = 1;
/// The parameter index of the stereo width.
pub const WIDTH: usize = 2;

/// The parameters of the utility effect.
pub static PARAMS: [ParamInfo; 3] = [
    ParamInfo::linear("Gain", -36.0, 24.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Pan", -1.0, 1.0, 0.0, Unit::Percent),
    ParamInfo::linear("Width", 0.0, 2.0, 1.0, Unit::Percent),
];

/// The utility effect.
#[derive(Debug, Clone)]
pub struct Utility {
    ramps: Ramps<3>,
}

impl Utility {
    /// Make a utility for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        Self {
            ramps: Ramps::new(&PARAMS, params, rate),
        }
    }
}

impl Device for Utility {
    fn at_rest(&self) -> bool {
        // The filters decay to silence: the engine skips blocks only after
        // silence longer than the latency of the device.
        true
    }

    fn skip_silence(&mut self, _frames: usize) -> bool {
        self.ramps.is_idle()
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        // Width: 0 is mono, 1 changes nothing, 2 doubles the side signal.
        let mid = 0.5 * (left + right);
        let side = 0.5 * (left - right) * self.ramps.get(WIDTH);
        let gain = db_to_gain(self.ramps.get(GAIN));
        let (pan_left, pan_right) = constant_power_pan(self.ramps.get(PAN));
        (
            (mid + side) * gain * pan_left,
            (mid - side) * gain * pan_right,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::defaults;

    fn utility(changes: &[(usize, f32)]) -> Utility {
        let mut values = defaults(&PARAMS);
        for (index, value) in changes {
            values[*index] = *value;
        }
        Utility::new(48_000.0, &values)
    }

    #[test]
    fn defaults_change_nothing() {
        let mut u = utility(&[]);
        let (l, r) = u.process(0.5, -0.25);
        assert!((l - 0.5).abs() < 1e-6 && (r + 0.25).abs() < 1e-6);
    }

    #[test]
    fn zero_width_gives_mono() {
        let mut u = utility(&[(WIDTH, 0.0)]);
        assert_eq!(u.process(1.0, 0.0), (0.5, 0.5));
    }

    #[test]
    fn gain_and_pan_apply() {
        let mut u = utility(&[(GAIN, -6.0206)]);
        assert!((u.process(1.0, 1.0).0 - 0.5).abs() < 1e-4);
        let mut u = utility(&[(PAN, -1.0)]);
        assert_eq!(u.process(1.0, 1.0).1, 0.0);
    }
}
