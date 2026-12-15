//! The oscillator section of Mono: one oscillator with five sources in a mixer.
//!
//! - Saw, with "ultrasaw": two copies of the saw whose phase offsets move at
//!   slow rates, as a thick, moving saw.
//! - Pulse with a variable width (PWM).
//! - Triangle through the "metalizer": a wave folder. The folder runs at
//!   twice the sample rate against aliasing.
//! - Sub oscillator one or two octaves down, square or sine.
//! - White noise.
//!
//! The saw and the pulse use PolyBLEP corrections at their steps.

use std::f32::consts::TAU;

use sounder_dsp::Oversampler2x;
use sounder_dsp::oscillator::poly_blep;

/// The rate of the second ultrasaw copy, as a part of the rate of the first one.
const ULTRA_SECOND_RATE: f32 = 0.73;

/// The largest fold gain of the metalizer at amount 1.
const METAL_GAIN: f32 = 5.0;

/// The mixer levels and the shape settings of one frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct OscSettings {
    /// The saw level from 0 to 1.
    pub saw: f32,
    /// The ultrasaw amount from 0 to 1.
    pub ultra: f32,
    /// The ultrasaw rate in Hz.
    pub ultra_rate: f32,
    /// The pulse level from 0 to 1.
    pub pulse: f32,
    /// The pulse width from 0.05 to 0.95 (0.5 is a square).
    pub width: f32,
    /// The triangle level from 0 to 1.
    pub triangle: f32,
    /// The metalizer amount from 0 to 1.
    pub metal: f32,
    /// The sub oscillator level from 0 to 1.
    pub sub: f32,
    /// The sub oscillator frequency divider: 2 or 4.
    pub sub_divider: f32,
    /// Tells if the sub oscillator is a sine (else a square).
    pub sub_sine: bool,
    /// The noise level from 0 to 1.
    pub noise: f32,
}

/// The oscillator state.
#[derive(Debug, Clone, Copy)]
pub struct Oscillator {
    phase: f32,
    sub_phase: f32,
    /// The phase offsets of the two ultrasaw copies, in cycles.
    ultra: [f32; 2],
    metal: Oversampler2x,
    noise_seed: u32,
}

impl Default for Oscillator {
    fn default() -> Self {
        Self::new()
    }
}

impl Oscillator {
    /// Make an oscillator at phase 0.
    pub fn new() -> Self {
        Self {
            phase: 0.0,
            sub_phase: 0.0,
            ultra: [0.25, 0.6],
            metal: Oversampler2x::new(),
            noise_seed: 0x1234_5678,
        }
    }

    /// Give the next white noise sample from -1 to 1.
    pub fn noise(&mut self) -> f32 {
        // A linear congruential generator: fast and the same on each run.
        self.noise_seed = self
            .noise_seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        (self.noise_seed >> 8) as f32 / (1 << 23) as f32 - 1.0
    }

    /// Give the next mixed sample. `increment` is the frequency divided by the sample rate.
    pub fn next_sample(&mut self, s: &OscSettings, increment: f32, sample_rate: f32) -> f32 {
        let t = self.phase;
        let mut out = 0.0;
        if s.saw > 0.0 {
            let mut saw = saw(t, increment);
            if s.ultra > 0.0 {
                let copies: f32 = self
                    .ultra
                    .iter()
                    .map(|offset| saw_at(t + offset, increment))
                    .sum();
                saw = (saw + s.ultra * copies) / (1.0 + 1.2 * s.ultra);
            }
            out += s.saw * saw;
        }
        if s.pulse > 0.0 {
            out += s.pulse * pulse(t, s.width, increment);
        }
        if s.triangle > 0.0 {
            let triangle = 1.0 - 4.0 * (t - 0.5).abs();
            let shaped = if s.metal > 0.0 {
                let gain = 1.0 + (METAL_GAIN - 1.0) * s.metal;
                self.metal.process(triangle, |x| fold(x * gain))
            } else {
                triangle
            };
            out += s.triangle * shaped;
        }
        if s.sub > 0.0 {
            let sub_increment = increment / s.sub_divider;
            let sub = if s.sub_sine {
                (self.sub_phase * TAU).sin()
            } else {
                pulse(self.sub_phase, 0.5, sub_increment)
            };
            out += s.sub * sub;
            self.sub_phase = wrap(self.sub_phase + sub_increment);
        }
        if s.noise > 0.0 {
            out += s.noise * self.noise();
        }

        self.phase = t + increment;
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        let ultra_step = s.ultra_rate / sample_rate;
        self.ultra[0] = wrap(self.ultra[0] + ultra_step);
        self.ultra[1] = wrap(self.ultra[1] + ultra_step * ULTRA_SECOND_RATE);
        out
    }
}

/// Give a phase in `0.0..1.0`.
fn wrap(phase: f32) -> f32 {
    phase - phase.floor()
}

/// A PolyBLEP saw at phase `t`.
fn saw(t: f32, increment: f32) -> f32 {
    2.0 * t - 1.0 - poly_blep(t, increment)
}

/// A PolyBLEP saw at a phase that can be out of `0.0..1.0`.
fn saw_at(phase: f32, increment: f32) -> f32 {
    saw(wrap(phase), increment)
}

/// A PolyBLEP pulse with the high part from phase 0 to `width`. The mean is 0.
fn pulse(t: f32, width: f32, increment: f32) -> f32 {
    let naive = if t < width { 1.0 } else { -1.0 };
    let corrected = naive + poly_blep(t, increment) - poly_blep(wrap(t - width), increment);
    // The naive pulse has a mean of `2 * width - 1`: remove it, so a width change does not move the level.
    corrected - (2.0 * width - 1.0)
}

/// Fold a signal back into `-1..=1` (a triangle wave folder).
pub fn fold(x: f32) -> f32 {
    let t = wrap((x + 1.0) * 0.25);
    1.0 - 4.0 * (t - 0.5).abs()
}

#[cfg(test)]
mod tests {
    use sounder_dsp::analysis::{peak, rms};

    use super::*;

    #[test]
    fn fold_keeps_small_values_and_folds_large_ones() {
        assert!((fold(0.3) - 0.3).abs() < 1e-6);
        assert!((fold(-1.0) + 1.0).abs() < 1e-6);
        assert!((fold(1.5) - 0.5).abs() < 1e-6);
        assert!((fold(3.0) + 1.0).abs() < 1e-6);
    }

    #[test]
    fn pulse_width_does_not_change_the_mean() {
        let increment = 100.0 / 48_000.0;
        for width in [0.1, 0.5, 0.9] {
            let mut t = 0.0;
            let mut sum = 0.0;
            for _ in 0..4_800 {
                sum += pulse(t, width, increment);
                t = wrap(t + increment);
            }
            assert!((sum / 4_800.0).abs() < 0.01, "{width}: {}", sum / 4_800.0);
        }
    }

    #[test]
    fn each_source_makes_sound_and_stays_in_range() {
        let base = OscSettings {
            ultra_rate: 1.0,
            width: 0.5,
            sub_divider: 2.0,
            ..OscSettings::default()
        };
        let sources = [
            OscSettings { saw: 1.0, ..base },
            OscSettings {
                saw: 1.0,
                ultra: 1.0,
                ..base
            },
            OscSettings {
                pulse: 1.0,
                width: 0.2,
                ..base
            },
            OscSettings {
                triangle: 1.0,
                metal: 1.0,
                ..base
            },
            OscSettings { sub: 1.0, ..base },
            OscSettings {
                sub: 1.0,
                sub_sine: true,
                ..base
            },
            OscSettings { noise: 1.0, ..base },
        ];
        for settings in sources {
            let mut osc = Oscillator::new();
            let out: Vec<f32> = (0..4_800)
                .map(|_| osc.next_sample(&settings, 220.0 / 48_000.0, 48_000.0))
                .collect();
            assert!(rms(&out) > 0.2, "{settings:?}");
            assert!(peak(&out) < 2.0, "{settings:?}");
        }
    }
}
