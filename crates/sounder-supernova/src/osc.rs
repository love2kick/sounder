//! The oscillators of Supernova.
//!
//! Oscillator 1 has six waves. Two controls change each wave:
//!
//! | Wave         | Control 1                  | Control 2                    |
//! |--------------|----------------------------|------------------------------|
//! | Supersaw     | detune of the side saws    | level of the side saws       |
//! | Feedback     | self modulation amount     | not used                     |
//! | Triangle mod | fold amount                | not used                     |
//! | Noise        | color (dark to white)      | not used                     |
//! | Square       | pulse width                | LFO 1 amount on the width    |
//! | Saw          | detune of a second saw     | level of the second saw      |
//!
//! Oscillator 2 has square, saw, triangle and noise. It can follow the cycle
//! of oscillator 1 (hard sync).
//!
//! The supersaw follows the analysis of A. Szabo, "How to Emulate the Super
//! Saw" (2010): seven saws with fixed relative detune offsets, a non-linear
//! detune curve, separate mix curves for the center saw and the side saws,
//! free-running phases that start at random values, and a high-pass filter at
//! the fundamental (here one pole). The saws use PolyBLEP corrections, so the
//! sound has less aliasing than the reference.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use sounder_dsp::oscillator::poly_blep;

/// The relative frequency offsets of the seven supersaw saws at full detune (after Szabo).
pub const SUPERSAW_OFFSETS: [f32; 7] = [
    -0.110_023_13,
    -0.062_884_39,
    -0.019_523_56,
    0.0,
    0.019_912_21,
    0.062_165_38,
    0.107_452_42,
];

/// The index of the center saw in [`SUPERSAW_OFFSETS`].
const CENTER: usize = 3;

/// The coefficients of the detune curve, highest power first (polynomial fit after Szabo).
const DETUNE_CURVE: [f64; 12] = [
    10_028.731_289_163_4,
    -50_818.865_204_592_4,
    111_363.480_872_936_8,
    -138_150.676_108_054_8,
    106_649.667_915_829_2,
    -53_046.964_275_187_5,
    17_019.951_858_008_0,
    -3_425.083_659_131_8,
    404.270_393_838_8,
    -24.187_882_439_1,
    0.671_741_763_4,
    0.003_011_559_6,
];

/// Give the detune amount (0 to 1) of the supersaw for a detune control from 0 to 1.
///
/// The curve rises slowly in the first half and steeply at the end.
pub fn supersaw_detune(control: f32) -> f32 {
    let x = f64::from(control.clamp(0.0, 1.0));
    DETUNE_CURVE.iter().fold(0.0, |sum, c| sum * x + c) as f32
}

/// Give the gains of the center saw and of each side saw for a mix control from 0 to 1.
pub fn supersaw_mix(control: f32) -> (f32, f32) {
    let x = control.clamp(0.0, 1.0);
    let center = -0.553_66 * x + 0.997_85;
    let side = -0.737_64 * x * x + 1.284_1 * x + 0.044_372;
    (center, side)
}

/// The waves of oscillator 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Osc1Wave {
    /// Seven detuned saws.
    Supersaw,
    /// A saw whose output moves its own phase.
    Feedback,
    /// A triangle through a sine fold.
    TriangleMod,
    /// White noise with a color filter.
    Noise,
    /// A pulse with a variable width.
    Square,
    /// One or two saws.
    Saw,
}

impl Osc1Wave {
    /// All waves, in the order of the parameter steps.
    pub const ALL: [Self; 6] = [
        Self::Supersaw,
        Self::Feedback,
        Self::TriangleMod,
        Self::Noise,
        Self::Square,
        Self::Saw,
    ];

    /// The names for a stepped parameter.
    pub const NAMES: [&str; 6] = [
        "Supersaw",
        "Feedback",
        "Triangle mod",
        "Noise",
        "Square",
        "Saw",
    ];

    /// Give the wave for a parameter step. A step out of range gives the supersaw.
    pub fn from_step(step: f32) -> Self {
        Self::ALL
            .get(step.max(0.0).round() as usize)
            .copied()
            .unwrap_or(Self::Supersaw)
    }
}

/// The waves of oscillator 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Osc2Wave {
    /// A square.
    Square,
    /// A saw.
    Saw,
    /// A triangle.
    Triangle,
    /// White noise.
    Noise,
}

impl Osc2Wave {
    /// All waves, in the order of the parameter steps.
    pub const ALL: [Self; 4] = [Self::Square, Self::Saw, Self::Triangle, Self::Noise];

    /// The names for a stepped parameter.
    pub const NAMES: [&str; 4] = ["Square", "Saw", "Triangle", "Noise"];

    /// Give the wave for a parameter step. A step out of range gives the square.
    pub fn from_step(step: f32) -> Self {
        Self::ALL
            .get(step.max(0.0).round() as usize)
            .copied()
            .unwrap_or(Self::Square)
    }
}

/// The supersaw values that follow from the two controls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SupersawShape {
    /// The detune amount from 0 to 1 ([`supersaw_detune`]).
    pub detune: f32,
    /// The gain of the center saw.
    pub center: f32,
    /// The gain of each side saw.
    pub side: f32,
    /// The gain that keeps the level of the sum near the level of one saw.
    pub gain: f32,
    /// The frequency of each saw over the frequency of the center saw.
    ratios: [f32; 7],
}

impl SupersawShape {
    /// Calculate the shape for the detune control and the mix control (0 to 1).
    pub fn new(detune: f32, mix: f32) -> Self {
        let (center, side) = supersaw_mix(mix);
        // The saws have random phases: the level grows with the root of the power sum.
        let level = (center * center + 6.0 * side * side).sqrt();
        let detune = supersaw_detune(detune);
        Self {
            detune,
            center,
            side,
            gain: 1.0 / level.max(0.1),
            ratios: SUPERSAW_OFFSETS.map(|offset| 1.0 + offset * detune),
        }
    }
}

/// The settings of oscillator 1 for one control block.
#[derive(Debug, Clone, Copy)]
pub struct Osc1Settings {
    wave: Osc1Wave,
    control1: f32,
    control2: f32,
    /// The supersaw values for these controls.
    pub supersaw: SupersawShape,
    /// The LFO 1 value of this frame from -1 to 1 (for the pulse width).
    pub lfo: f32,
    /// The value of the wave that needs a slow function: the coefficient of
    /// the noise color or the frequency ratio of the second saw.
    slow: f32,
}

impl Osc1Settings {
    /// Make the settings of `wave` for the controls 1 and 2 (0 to 1) and the
    /// `supersaw` values of these controls. The LFO value is 0.
    pub fn new(
        wave: Osc1Wave,
        control1: f32,
        control2: f32,
        supersaw: SupersawShape,
        sample_rate: f32,
    ) -> Self {
        let slow = match wave {
            Osc1Wave::Noise => {
                // A one-pole low-pass from 200 Hz (dark) to no filter (white).
                let cutoff = 200.0 * (100.0_f32).powf(control1);
                (1.0 - (-2.0 * PI * cutoff / sample_rate).exp()).min(1.0)
            }
            Osc1Wave::Saw => (control1 * SAW_DETUNE_SEMITONES / 12.0).exp2(),
            _ => 0.0,
        };
        Self {
            wave,
            control1,
            control2,
            supersaw,
            lfo: 0.0,
            slow,
        }
    }
}

/// The largest detune of the second saw of the saw wave, in semitones.
const SAW_DETUNE_SEMITONES: f32 = 0.5;

/// The largest fold gain of the triangle mod wave.
const FOLD_GAIN: f32 = 4.0;

/// The largest self modulation of the feedback wave.
const FEEDBACK_GAIN: f32 = 0.9;

/// Move `phase` (in `0.0..=1.0`) by `increment` (in `0.0..=0.45`) and give the old phase.
///
/// The phase stays below 2, so a phase that passes 1 loses exactly 1: the
/// same result as `phase - phase.floor()` without `floor` (a library call
/// without SSE4.1).
fn advance(phase: &mut f32, increment: f32) -> f32 {
    let t = *phase;
    *phase += increment;
    if *phase >= 1.0 {
        *phase -= 1.0;
    }
    t
}

/// Give the next value of a PolyBLEP saw at phase `t` and move the phase.
fn saw(phase: &mut f32, increment: f32) -> f32 {
    let t = advance(phase, increment);
    2.0 * t - 1.0 - poly_blep(t, increment)
}

/// Give the next value of a PolyBLEP pulse with `width` (0.5 is a square) and move the phase.
fn pulse(phase: &mut f32, increment: f32, width: f32) -> f32 {
    let t = advance(phase, increment);
    let naive = if t < width { 1.0 } else { -1.0 };
    // `t - width` is in `-1.0..1.0`: the same value as `rem_euclid(1.0)`.
    let edge = t - width;
    let edge = if edge < 0.0 { edge + 1.0 } else { edge };
    naive + poly_blep(t, increment) - poly_blep(edge, increment)
}

/// Give a triangle from -1 to 1 at phase `t`.
fn triangle(t: f32) -> f32 {
    1.0 - 4.0 * (t - 0.5).abs()
}

/// A white noise source (a linear congruential generator).
#[derive(Debug, Clone, Copy)]
pub struct Noise(u32);

impl Noise {
    /// Make a noise source. `seed` must not be 0.
    pub fn new(seed: u32) -> Self {
        Self(seed.max(1))
    }

    /// Give the next value from -1 to 1.
    pub fn next_value(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1 << 23) as f32 - 1.0
    }

    /// Give the next value from 0 to 1.
    fn next_unit(&mut self) -> f32 {
        0.5 * (self.next_value() + 1.0)
    }
}

/// The state of oscillator 1.
#[derive(Debug, Clone, Copy)]
pub struct Osc1 {
    /// The phases of the seven supersaw saws. The center saw is also the phase of the other waves.
    phases: [f32; 7],
    /// The state of the high-pass filter of the supersaw at the fundamental.
    high_pass: f32,
    /// The coefficient of the high-pass filter ([`Osc1::set_high_pass`]).
    high_pass_coefficient: f32,
    /// The last output of the feedback wave.
    feedback: f32,
    /// The state of the noise color filter.
    color: f32,
    noise: Noise,
}

impl Osc1 {
    /// Make an oscillator. `seed` starts the random phases and the noise.
    pub fn new(seed: u32) -> Self {
        Self {
            phases: [0.0; 7],
            high_pass: 0.0,
            high_pass_coefficient: 0.0,
            feedback: 0.0,
            color: 0.0,
            noise: Noise::new(seed),
        }
    }

    /// Start a note: random phases for the saws (the free-running oscillators of the reference).
    pub fn start(&mut self) {
        for phase in &mut self.phases {
            *phase = self.noise.next_unit();
        }
        self.high_pass = 0.0;
        self.feedback = 0.0;
    }

    /// Set the cutoff of the supersaw high-pass filter to the fundamental. `increment` is the
    /// frequency over the sample rate.
    ///
    /// The voice calls it at a control rate: the calculation needs an `exp`.
    pub fn set_high_pass(&mut self, increment: f32) {
        self.high_pass_coefficient = 1.0 - (-TAU * increment.min(0.45)).exp();
    }

    /// The phase of the main wave in cycles. Oscillator 2 follows it for the hard sync.
    pub fn phase(&self) -> f32 {
        self.phases[CENTER]
    }

    /// Give the next sample (about -1 to 1). `increment` is the frequency over the sample rate.
    pub fn next_sample(&mut self, settings: &Osc1Settings, increment: f32) -> f32 {
        let c1 = settings.control1;
        let c2 = settings.control2;
        match settings.wave {
            Osc1Wave::Supersaw => {
                let shape = &settings.supersaw;
                let mut sum = 0.0;
                for (index, (phase, ratio)) in self.phases.iter_mut().zip(&shape.ratios).enumerate()
                {
                    let gain = if index == CENTER {
                        shape.center
                    } else {
                        shape.side
                    };
                    sum += gain * saw(phase, (increment * ratio).min(0.45));
                }
                // A one-pole high-pass at the fundamental: the input minus its low-pass part.
                self.high_pass += self.high_pass_coefficient * (sum - self.high_pass);
                if self.high_pass.abs() < 1e-20 {
                    self.high_pass = 0.0;
                }
                (sum - self.high_pass) * shape.gain
            }
            Osc1Wave::Feedback => {
                let moved = increment * (1.0 + FEEDBACK_GAIN * c1 * self.feedback);
                self.feedback = saw(&mut self.phases[CENTER], moved.clamp(0.0, 0.45));
                self.feedback
            }
            Osc1Wave::TriangleMod => {
                let t = self.phases[CENTER];
                self.phases[CENTER] = (t + increment).fract();
                (FRAC_PI_2 * triangle(t) * (1.0 + FOLD_GAIN * c1)).sin()
            }
            Osc1Wave::Noise => {
                self.phases[CENTER] = (self.phases[CENTER] + increment).fract();
                self.color += settings.slow * (self.noise.next_value() - self.color);
                self.color
            }
            Osc1Wave::Square => {
                let width = (0.5 - 0.45 * c1 + 0.4 * c2 * settings.lfo).clamp(0.05, 0.95);
                pulse(&mut self.phases[CENTER], increment, width)
            }
            Osc1Wave::Saw => {
                let second = (increment * settings.slow).min(0.45);
                let first = saw(&mut self.phases[CENTER], increment);
                let other = saw(&mut self.phases[CENTER + 1], second);
                (first + c2 * other) / (1.0 + c2)
            }
        }
    }
}

/// The state of oscillator 2.
#[derive(Debug, Clone, Copy)]
pub struct Osc2 {
    phase: f32,
    noise: Noise,
}

impl Osc2 {
    /// Make an oscillator. `seed` starts the noise.
    pub fn new(seed: u32) -> Self {
        Self {
            phase: 0.0,
            noise: Noise::new(seed),
        }
    }

    /// Start a note at phase 0.
    pub fn start(&mut self) {
        self.phase = 0.0;
    }

    /// Start a new cycle at `phase` (in cycles): the hard sync.
    pub fn sync(&mut self, phase: f32) {
        self.phase = phase.rem_euclid(1.0);
    }

    /// Give the next sample from -1 to 1. `increment` is the frequency over the sample rate.
    pub fn next_sample(&mut self, wave: Osc2Wave, increment: f32) -> f32 {
        match wave {
            Osc2Wave::Square => pulse(&mut self.phase, increment, 0.5),
            Osc2Wave::Saw => saw(&mut self.phase, increment),
            Osc2Wave::Triangle => {
                let t = self.phase;
                self.phase = (t + increment).fract();
                triangle(t)
            }
            Osc2Wave::Noise => self.noise.next_value(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detune_curve_rises_from_zero_to_one() {
        assert!(supersaw_detune(0.0) < 0.01);
        assert!((supersaw_detune(1.0) - 1.0).abs() < 0.01);
        let mut last = 0.0;
        for step in 0..=100 {
            let value = supersaw_detune(step as f32 / 100.0);
            assert!(value >= last - 1e-4, "{step}: {value}");
            last = value;
        }
        // The first half of the control gives less than a tenth of the full detune.
        assert!(supersaw_detune(0.5) < 0.1);
    }

    #[test]
    fn mix_curve_moves_from_center_to_sides() {
        let (center, side) = supersaw_mix(0.0);
        assert!(center > 0.99 && side < 0.05);
        let (center, side) = supersaw_mix(1.0);
        assert!(center < 0.45 && side > 0.55);
    }

    #[test]
    fn noise_stays_in_range() {
        let mut noise = Noise::new(7);
        let values: Vec<f32> = (0..10_000).map(|_| noise.next_value()).collect();
        assert!(values.iter().all(|v| (-1.0..=1.0).contains(v)));
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        assert!(mean.abs() < 0.05, "{mean}");
    }
}
