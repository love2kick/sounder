//! Tool devices that show the signal and do not change it: the spectrum
//! analyzer, the tuner and the loudness meter.
//!
//! The engine sends the output of the shown device to the spectrum queue
//! (see the device panel). The user interface analyzes it: the spectrum with
//! an FFT, the pitch with [`crate::analysis::detect_pitch`]. The loudness
//! meter measures on the audio thread and the engine reports its values.

use crate::device::Device;
use crate::loudness::{Loudness, LoudnessMeter};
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

/// The parameter index of the loudness target of the loudness meter.
pub const TARGET: usize = 0;

/// The parameters of the loudness meter: the target that the display marks.
pub static LOUDNESS_PARAMS: [ParamInfo; 1] = [ParamInfo::linear(
    "Target",
    -30.0,
    -5.0,
    -14.0,
    Unit::Suffix("LUFS"),
)];

/// The loudness meter device: it gives its input unchanged and measures it.
#[derive(Debug, Clone)]
pub struct LoudnessDevice {
    meter: LoudnessMeter,
}

impl LoudnessDevice {
    /// Make a loudness meter for a sample rate in Hz.
    pub fn new(sample_rate: f32) -> Self {
        Self {
            meter: LoudnessMeter::new(sample_rate),
        }
    }
}

impl Device for LoudnessDevice {
    fn set_param(&mut self, _index: usize, _value: f32) {}

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.meter.process(left, right);
        (left, right)
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        self.meter.process_block(frames);
    }

    fn reset(&mut self) {
        self.meter.reset();
    }

    fn loudness(&self) -> Option<Loudness> {
        Some(self.meter.loudness())
    }

    fn reset_loudness(&mut self) {
        self.meter.reset();
    }
}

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

    #[test]
    fn loudness_device_passes_the_signal_and_measures_it() {
        let mut device = LoudnessDevice::new(48_000.0);
        assert_eq!(device.loudness(), Some(Loudness::default()));
        for i in 0..48_000 {
            let x = 0.1 * (i as f32 * 0.13).sin();
            assert_eq!(device.process(x, x), (x, x));
        }
        let values = device.loudness().unwrap();
        assert!(values.integrated.is_finite() && values.true_peak < -19.0);
        device.reset_loudness();
        assert_eq!(device.loudness(), Some(Loudness::default()));
    }
}
