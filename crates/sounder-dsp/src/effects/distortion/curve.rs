//! The curves of the distortion: the types, their formulas and the gain that
//! keeps the level.

use std::f32::consts::LOG2_E;

use crate::approx;

/// The names of the types, in the order of [`Kind::ALL`].
pub(super) const KINDS: &[&str] = &[
    "Clean", "Soft", "Tube", "Hard", "Fuzz", "Fold", "Rectify", "Crush", "Cross", "Slew",
];

/// The type of the distortion of a band.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// No distortion: the band is the input.
    Clean,
    /// A soft clip. Shape makes the lower half clip earlier.
    Soft,
    /// A soft clip with an offset, like a tube. Shape sets the offset.
    Tube,
    /// A hard clip. Shape sets the width of the knee.
    Hard,
    /// A steep clip with a dead zone that Shape makes larger.
    Fuzz,
    /// A wave folder, from a sine to a triangle.
    Fold,
    /// A soft clip that turns the lower half up: at full Shape, one octave higher.
    Rectify,
    /// A soft clip into steps. Shape gives fewer steps.
    Crush,
    /// A soft clip with a gap around zero. Shape sets its width.
    Cross,
    /// A hard clip that follows only slow changes. Shape makes it slower.
    Slew,
}

impl Kind {
    /// All types, in the order of the parameter steps.
    pub const ALL: [Self; 10] = [
        Self::Clean,
        Self::Soft,
        Self::Tube,
        Self::Hard,
        Self::Fuzz,
        Self::Fold,
        Self::Rectify,
        Self::Crush,
        Self::Cross,
        Self::Slew,
    ];

    /// Give the type of a parameter value.
    pub fn from_value(value: f32) -> Self {
        let step = (value.max(0.0).round() as usize).min(Self::ALL.len() - 1);
        Self::ALL[step]
    }

    /// Give the parameter value of the type.
    pub const fn value(self) -> f32 {
        self as u8 as f32
    }

    /// Give the name for people.
    pub fn name(self) -> &'static str {
        KINDS[self as usize]
    }
}

/// The peak of the sine that sets the compensation: -12 dB.
const LEVEL: f32 = 0.251_188_64;

/// The number of points of half a period of that sine.
const POINTS: usize = 32;

/// The limits of the compensation as gains: -40 dB and +12 dB.
const LIMITS: (f32, f32) = (0.01, 3.981_071_7);

/// The highest step of [`Kind::Slew`] for each sample at twice 48 kHz.
const SLEW: f32 = 0.5;

/// 1.5 × 2^23: a small number that it goes to and back from has no part
/// after the point. It is faster here than a call to round.
const ROUND: f32 = 12_582_912.0;

/// A curve with the values of its band. The engine and the picture of the
/// window both use it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Curve {
    kind: Kind,
    /// The offset before the curve.
    bias: f32,
    /// The output of the curve for silence. It goes away, so silence stays silence.
    rest: f32,
    /// Two numbers of the formula that depend on the shape.
    a: f32,
    b: f32,
}

impl Curve {
    /// Make the curve of a type for a `shape` from 0 to 1 and a `bias` from -1 to 1.
    pub fn new(kind: Kind, shape: f32, bias: f32) -> Self {
        let s = shape;
        let (a, b) = match kind {
            Kind::Clean => (0.0, 0.0),
            Kind::Soft => (1.0 + 2.0 * s, 1.0 / (1.0 + 2.0 * s)),
            Kind::Tube => {
                let offset = 0.3 + 0.7 * s;
                (offset, approx::tanh_fine(offset))
            }
            // The knee at 0 has no width: a small one keeps the formula finite.
            Kind::Hard => (s, 0.25 / s.max(1e-6)),
            Kind::Fuzz => (0.3 * s, LOG2_E / (1.0 - 0.3 * s)),
            Kind::Fold | Kind::Rectify => (1.0 - s, s),
            Kind::Crush => {
                let steps = (8.0 - 7.0 * s).exp2();
                (steps, 1.0 / steps)
            }
            Kind::Cross => (0.02 + 0.5 * s, 0.0),
            Kind::Slew => (SLEW * (-7.0 * s).exp2(), 0.0),
        };
        let mut curve = Self {
            kind,
            bias,
            rest: 0.0,
            a,
            b,
        };
        curve.rest = curve.at(0.0);
        curve
    }

    /// Give the output for an input after the drive. [`Kind::Slew`] gives the
    /// output for a slow signal.
    pub fn at(&self, x: f32) -> f32 {
        let mut sample = [x];
        self.map(&mut sample);
        sample[0]
    }

    /// Change samples in place (after the drive).
    pub(super) fn map(&self, samples: &mut [f32]) {
        let Self { a, b, .. } = *self;
        match self.kind {
            Kind::Clean => {}
            Kind::Soft => self.each(samples, |x| {
                let (inner, outer) = if x < 0.0 { (a, b) } else { (1.0, 1.0) };
                approx::tanh_fine(inner * x) * outer
            }),
            Kind::Tube => self.each(samples, |x| approx::tanh_fine(x + a) - b),
            Kind::Hard => self.each(samples, |x| {
                let level = x.abs();
                let over = level - 1.0 + a;
                let knee = level - over * over * b;
                let level = if over > 0.0 { knee } else { level };
                let level = if over >= 2.0 * a { 1.0 } else { level };
                level.min(1.0).copysign(x)
            }),
            Kind::Fuzz => self.each(samples, |x| {
                let level = (x.abs() - a).max(0.0) * b;
                (1.0 - approx::exp2(-level)).copysign(x)
            }),
            Kind::Fold => self.each(samples, |x| {
                let phase = 0.25 * x;
                let turn = phase - (phase + 0.5).floor();
                let triangle = if turn.abs() > 0.25 {
                    0.5_f32.copysign(turn) - turn
                } else {
                    turn
                };
                a * approx::sin_cycles(phase) + b * 4.0 * triangle
            }),
            Kind::Rectify => self.each(samples, |x| approx::tanh_fine(a * x + b * x.abs())),
            Kind::Crush => self.each(samples, |x| {
                (((x.clamp(-1.0, 1.0) * a + ROUND) - ROUND) * b).clamp(-1.0, 1.0)
            }),
            Kind::Cross => self.each(samples, |x| {
                approx::tanh_fine((x.abs() - a).max(0.0)).copysign(x)
            }),
            Kind::Slew => self.each(samples, |x| x.clamp(-1.0, 1.0)),
        }
    }

    /// Run one formula on all samples, with the bias and without the offset
    /// that it makes. A loop for each formula, so the compiler can calculate
    /// some samples at a time.
    #[inline(always)]
    fn each(&self, samples: &mut [f32], formula: impl Fn(f32) -> f32) {
        let Self { bias, rest, .. } = *self;
        for x in samples {
            *x = formula(*x + bias) - rest;
        }
    }

    /// Give the highest step from sample to sample at twice the sample rate
    /// `rate` in Hz, or `None` for a type without this limit.
    pub(super) fn slew(&self, rate: f32) -> Option<f32> {
        (self.kind == Kind::Slew).then_some(self.a * 48_000.0 / rate)
    }

    /// Give the gain after the curve that keeps the level of a sine with a
    /// peak of -12 dB for a `drive` as a gain.
    pub(super) fn compensation(&self, drive: f32) -> f32 {
        if self.kind == Kind::Clean {
            return 1.0;
        }
        // From the lowest to the highest point: the way back has the same values.
        let mut wave: [f32; POINTS] = std::array::from_fn(|n| {
            let phase = 0.5 * (n as f32 + 0.5) / POINTS as f32 - 0.25;
            drive * LEVEL * approx::sin_cycles(phase)
        });
        self.map(&mut wave);
        let mean = wave.iter().sum::<f32>() / POINTS as f32;
        // The DC blocker removes the mean.
        let power = wave.iter().map(|y| (y - mean).powi(2)).sum::<f32>() / POINTS as f32;
        let input = LEVEL * std::f32::consts::FRAC_1_SQRT_2;
        (input / power.sqrt().max(1e-9)).clamp(LIMITS.0, LIMITS.1)
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;
    use crate::analysis::magnitude;

    /// Give a driven sine of 1 kHz through a curve.
    fn sine(curve: &Curve, drive: f32) -> Vec<f32> {
        let mut wave: Vec<f32> = (0..4_800)
            .map(|n| drive * (TAU * n as f32 / 48.0).sin())
            .collect();
        curve.map(&mut wave);
        wave
    }

    #[test]
    fn the_kinds_have_their_steps() {
        for (step, kind) in Kind::ALL.into_iter().enumerate() {
            assert_eq!(Kind::from_value(step as f32), kind);
            assert_eq!(kind.value(), step as f32);
            assert_eq!(kind.name(), KINDS[step]);
        }
    }

    #[test]
    fn each_curve_is_finite_and_limited_and_keeps_silence() {
        for kind in Kind::ALL.into_iter().skip(1) {
            for shape in [0.0, 0.3, 1.0] {
                for bias in [-1.0, 0.0, 0.7, 1.0] {
                    let curve = Curve::new(kind, shape, bias);
                    assert_eq!(curve.at(0.0), 0.0, "{kind:?} {shape} {bias}");
                    for n in -5_000..=5_000 {
                        let y = curve.at(n as f32 * 0.1);
                        assert!(y.abs() <= 2.0001, "{kind:?} {shape} {bias}: {y}");
                    }
                }
            }
        }
    }

    /// The types that the user needs for even harmonics have them. The others are odd.
    #[test]
    fn each_curve_has_its_harmonics() {
        let even = |kind, shape| {
            let wave = sine(&Curve::new(kind, shape, 0.0), 3.0);
            let part = |hz| magnitude(&wave, hz, 48_000.0);
            (part(2_000.0) + part(4_000.0)) / part(1_000.0).max(part(2_000.0))
        };
        for kind in Kind::ALL.into_iter().skip(1) {
            let (low, high) = (even(kind, 0.0), even(kind, 1.0));
            match kind {
                Kind::Tube => assert!(low > 0.02 && high > low, "{low} {high}"),
                Kind::Soft | Kind::Rectify => assert!(low < 1e-3 && high > 0.1, "{low} {high}"),
                _ => assert!(low < 1e-3 && high < 1e-3, "{kind:?}: {low} {high}"),
            }
            let odd = magnitude(&sine(&Curve::new(kind, 0.0, 0.0), 3.0), 3_000.0, 48_000.0);
            assert!(odd > 0.01, "{kind:?}: {odd}");
        }
    }

    #[test]
    fn a_tube_without_shape_is_the_curve_of_the_overdrive() {
        let curve = Curve::new(Kind::Tube, 0.0, 0.0);
        for n in -2_000..=2_000 {
            let x = n as f32 * 0.01;
            assert_eq!(curve.at(x), crate::effects::overdrive::curve(x), "{x}");
        }
    }

    #[test]
    fn a_hard_clip_is_continuous_at_its_knee() {
        for shape in [0.0, 0.1, 1.0] {
            let curve = Curve::new(Kind::Hard, shape, 0.0);
            let points: Vec<f32> = (0..3_000).map(|n| curve.at(n as f32 * 0.001)).collect();
            for (n, pair) in points.windows(2).enumerate() {
                let step = pair[1] - pair[0];
                assert!((-1e-6..0.0011).contains(&step), "{shape} at {n}: {step}");
            }
            assert_eq!(points[2_500], 1.0);
        }
    }

    #[test]
    fn the_compensation_keeps_the_level_of_a_sine() {
        for kind in Kind::ALL.into_iter().skip(1) {
            for db in [0.0, 12.0, 24.0, 36.0, 48.0] {
                let drive = sounder_core::level::db_to_gain(db);
                let curve = Curve::new(kind, 0.0, 0.0);
                let gain = curve.compensation(drive);
                // A slow sine: many different points for the folds.
                let mut wave: Vec<f32> = (0..9_600)
                    .map(|n| drive * LEVEL * (TAU * n as f32 / 9_600.0).sin())
                    .collect();
                curve.map(&mut wave);
                let level = crate::analysis::rms(&wave) * gain;
                let change = 20.0 * (level / (LEVEL * std::f32::consts::FRAC_1_SQRT_2)).log10();
                assert!(change.abs() < 1.5, "{kind:?} {db} dB: {change}");
            }
        }
        // A curve that gives silence does not get an endless gain.
        let gap = Curve::new(Kind::Cross, 1.0, 0.0);
        assert_eq!(gap.compensation(1.0), LIMITS.1);
        assert_eq!(Curve::new(Kind::Clean, 1.0, 1.0).compensation(9.0), 1.0);
    }
}
