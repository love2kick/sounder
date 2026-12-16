//! Tool devices that show the signal and do not change it: the spectrum analyzer and the tuner.
//!
//! The engine sends the output of the shown device to the spectrum queue
//! (see the device panel). The user interface analyzes it: the spectrum with
//! an FFT, the pitch with [`crate::analysis::detect_pitch`].

use crate::device::Device;
use crate::param::{ParamInfo, Unit};

/// The parameters of the spectrum analyzer: none.
pub static SPECTRUM_PARAMS: [ParamInfo; 0] = [];

/// The parameter index of the reference pitch of the tuner.
pub const REFERENCE: usize = 0;

/// The parameters of the tuner.
pub static TUNER_PARAMS: [ParamInfo; 1] = [ParamInfo::linear(
    "Reference",
    415.0,
    466.0,
    440.0,
    Unit::Hertz,
)];

/// A device that gives its input unchanged: the audio part of the spectrum analyzer and the tuner.
#[derive(Debug, Clone, Copy, Default)]
pub struct PassThrough;

impl Device for PassThrough {
    fn set_param(&mut self, _index: usize, _value: f32) {}

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        (left, right)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pass_through_changes_nothing() {
        let mut device = PassThrough;
        device.set_param(REFERENCE, 432.0);
        assert_eq!(device.process(0.25, -0.5), (0.25, -0.5));
    }
}
