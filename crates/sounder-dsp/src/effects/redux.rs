//! Redux: a bit depth reduction and a sample rate reduction (sample and hold).
//!
//! The rate reduction holds one input frame for each period of the new rate,
//! with an optional random jitter of the period. The bit reduction rounds
//! each sample to the steps of the bit depth. No filter removes the aliasing:
//! the aliasing is the sound of the effect.

use super::{Ramps, mix};
use crate::device::Device;
use crate::param::{ParamInfo, Unit};
use crate::silence::is_silence;

/// The parameter index of the bit depth.
pub const BITS: usize = 0;
/// The parameter index of the new sample rate.
pub const RATE: usize = 1;
/// The parameter index of the jitter of the sample period.
pub const JITTER: usize = 2;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 3;

/// The parameters of the redux effect.
pub static PARAMS: [ParamInfo; 4] = [
    ParamInfo::linear("Bits", 1.0, 16.0, 8.0, Unit::None),
    ParamInfo::log("Rate", 200.0, 48_000.0, 11_025.0, Unit::Hertz),
    ParamInfo::linear("Jitter", 0.0, 1.0, 0.0, Unit::Percent),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
];

/// The redux effect.
#[derive(Debug, Clone)]
pub struct Redux {
    rate: f32,
    ramps: Ramps<4>,
    /// The part of the current hold period that has passed.
    phase: f32,
    held: (f32, f32),
    seed: u32,
}

impl Redux {
    /// Make a redux effect for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            phase: 1.0,
            held: (0.0, 0.0),
            seed: 0x9E37_79B9,
        }
    }

    /// Move the hold clock one frame. A new period holds the input.
    fn hold(&mut self, left: f32, right: f32) {
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            self.held = (left, right);
            let jitter = self.ramps.get(JITTER);
            if jitter > 0.0 {
                self.phase -= jitter * self.random() * 0.5;
            }
        }
        self.phase += (self.ramps.get(RATE) / self.rate).min(1.0);
    }

    /// Give a random value from 0 to 1 (xorshift).
    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32
    }
}

/// Round a sample to the steps of a bit depth. 16 bits and more change nearly nothing.
fn quantize(x: f32, bits: f32) -> f32 {
    let steps = 2.0_f32.powf(bits - 1.0);
    (x * steps).round() / steps
}

impl Device for Redux {
    fn skip_silence(&mut self, frames: usize) -> bool {
        let silent = self.ramps.is_idle() && is_silence(&[self.held]);
        if silent {
            // The hold clock and its jitter run on.
            for _ in 0..frames {
                self.hold(0.0, 0.0);
            }
        }
        silent
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        self.hold(left, right);
        let bits = self.ramps.get(BITS);
        let wet = (quantize(self.held.0, bits), quantize(self.held.1, bits));
        mix((left, right), wet, self.ramps.get(MIX))
    }

    fn reset(&mut self) {
        self.phase = 1.0;
        self.held = (0.0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::defaults;

    fn redux(changes: &[(usize, f32)]) -> Redux {
        let mut params = defaults(&PARAMS);
        for (index, value) in changes {
            params[*index] = *value;
        }
        Redux::new(48_000.0, &params)
    }

    #[test]
    fn rate_reduction_holds_each_frame_for_one_period() {
        let mut device = redux(&[(BITS, 16.0), (RATE, 1_000.0)]);
        let out: Vec<f32> = (0..480)
            .map(|n| device.process(n as f32 / 1_000.0, 0.0).0)
            .collect();
        // 48 frames for each held value at 1 kHz.
        let changes = out.windows(2).filter(|w| w[0] != w[1]).count();
        assert_eq!(changes, 9);
        assert!((out[47] - out[0]).abs() < 1e-4);
    }

    #[test]
    fn one_bit_gives_three_levels() {
        let mut device = redux(&[(BITS, 1.0), (RATE, 48_000.0)]);
        for n in 0..1_000 {
            let x = (n as f32 * 0.01).sin() * 0.9;
            let y = device.process(x, x).0;
            assert!([-1.0, 0.0, 1.0].contains(&y), "{y}");
        }
    }

    #[test]
    fn full_rate_and_16_bits_change_nearly_nothing() {
        let mut device = redux(&[(BITS, 16.0), (RATE, 48_000.0)]);
        for n in 0..1_000 {
            let x = (n as f32 * 0.01).sin() * 0.5;
            assert!((device.process(x, x).0 - x).abs() < 1e-4);
        }
    }
}
