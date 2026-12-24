//! Fast approximations of math functions for the voices of the synth.
//!
//! A voice needs these functions for each sample: the standard functions are
//! too slow for 32 voices with unison. The errors are small enough for audio:
//! see the tests for the limits.

use std::f32::consts::PI;

/// 1.5 × 2^23: adding it moves the fraction bits of a small float out of the mantissa.
const ROUND: f32 = 12_582_912.0;

/// Give 2 to the power of `x`. The relative error is below 3e-6 (0.005 cents).
///
/// `x` must be from -126 to 126.
pub fn exp2(x: f32) -> f32 {
    let x = x.clamp(-126.0, 126.0);
    // Round to the nearest whole number with the float rounding: `round` is a
    // slow library call on the base x86-64 target.
    let whole = (x + ROUND) - ROUND;
    let f = x - whole;
    // The Taylor series of 2^f for f from -0.5 to 0.5, up to the 5th power.
    let p = 1.0
        + f * (std::f32::consts::LN_2
            + f * (0.240_226_5 + f * (0.055_504_1 + f * (0.009_618_1 + f * 0.001_333_4))));
    let bits = ((whole as i32 + 127) as u32) << 23;
    f32::from_bits(bits) * p
}

/// Give the logarithm to the base 2 of `x`. The error is below 2e-6.
///
/// `x` must be a normal number above 0.
pub fn log2(x: f32) -> f32 {
    /// The bits of the square root of 1/2: the lowest mantissa of the series.
    const LOW: i32 = 0x3f35_04f3;
    let bits = x.to_bits() as i32;
    let exponent = (bits - LOW) >> 23;
    let mantissa = f32::from_bits((bits - (exponent << 23)) as u32);
    // The series of the inverse hyperbolic tangent, for t from -0.172 to 0.172.
    let t = (mantissa - 1.0) / (mantissa + 1.0);
    let t2 = t * t;
    let series = t * (1.0 + t2 * (1.0 / 3.0 + t2 * (0.2 + t2 / 7.0)));
    exponent as f32 + 2.0 * std::f32::consts::LOG2_E * series
}

/// Give `tan(PI * x)` for `x` from 0 to 0.49: the warped cutoff of a filter
/// with a cutoff of `x` times the sample rate. The relative error is below 0.4 %.
pub fn tan_pi(x: f32) -> f32 {
    let x = x.clamp(0.0, 0.49);
    // tan(a) = sin(a) / cos(a). With a = PI x, cos(a) = sin(PI (0.5 - x)).
    sin_half(x) / sin_half(0.5 - x)
}

/// Give `sin(PI * x)` for `x` from 0 to 0.5 (a 7th order polynomial).
fn sin_half(x: f32) -> f32 {
    let a = PI * x;
    let a2 = a * a;
    a * (1.0 - a2 * (1.0 / 6.0 - a2 * (1.0 / 120.0 - a2 / 5_040.0)))
}

/// Give the sine of a phase in cycles (one cycle is `2 PI`). The error is below 2e-4.
pub fn sin_cycles(phase: f32) -> f32 {
    // Move the phase into -0.5..0.5, then use the symmetry of the sine.
    let t = phase - (phase + 0.5).floor();
    let x = if t > 0.25 {
        0.5 - t
    } else if t < -0.25 {
        -0.5 - t
    } else {
        t
    };
    sin_half(x * 2.0)
}

/// Give the sine of a phase in cycles like [`sin_cycles`], for a phase from
/// -0.5 to 2^31. It is faster: it needs no `floor`, which is a slow library
/// call on the base x86-64 target.
pub fn sin_cycles_positive(phase: f32) -> f32 {
    let t = phase - ((phase + 0.5) as u32) as f32;
    let x = if t > 0.25 {
        0.5 - t
    } else if t < -0.25 {
        -0.5 - t
    } else {
        t
    };
    sin_half(x * 2.0)
}

/// Give the part of `x` after the point, from 0 to 1, for any `x` from
/// -2^31 to 2^31. It needs no `floor` (see [`sin_cycles_positive`]).
pub fn wrap(x: f32) -> f32 {
    let t = x - (x as i32) as f32;
    if t < 0.0 { t + 1.0 } else { t }
}

/// Give a soft clip that is close to `tanh` and smooth: the output stays from -1 to 1.
pub fn tanh(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    let x2 = x * x;
    x * (27.0 + x2) / (27.0 + 9.0 * x2)
}

/// Give tanh(x) with an absolute error under 2e-6 (about -114 dB).
///
/// The drive effects need this precision: [`tanh`] is faster but has errors
/// near 1 %. This form uses [`exp2`]: tanh(x) = 1 - 2 / (1 + e^(2x)).
pub fn tanh_fine(x: f32) -> f32 {
    let x = x.clamp(-10.0, 10.0);
    let e = exp2(x * (2.0 * std::f32::consts::LOG2_E));
    1.0 - 2.0 / (1.0 + e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tanh_fine_is_close() {
        for i in -2_000..=2_000 {
            let x = i as f32 / 150.0;
            assert!((tanh_fine(x) - x.tanh()).abs() < 2e-6, "{x}");
        }
    }

    #[test]
    fn log2_is_close() {
        for i in -3_000..=1_000 {
            let x = (i as f32 / 100.0).exp2();
            assert!((log2(x) - x.log2()).abs() < 2e-6, "{x}");
        }
        assert_eq!(log2(1.0), 0.0);
        assert_eq!(log2(0.25), -2.0);
    }

    #[test]
    fn exp2_is_close() {
        for i in -400..=400 {
            let x = i as f32 / 37.0;
            let exact = x.exp2();
            assert!(((exp2(x) - exact) / exact).abs() < 3e-6, "{x}");
        }
    }

    #[test]
    fn tan_pi_is_close() {
        for i in 1..490 {
            let x = i as f32 / 1_000.0;
            let exact = (PI * x).tan();
            assert!(((tan_pi(x) - exact) / exact).abs() < 4e-3, "{x}");
        }
    }

    #[test]
    fn sin_cycles_is_close() {
        for i in -2_000..2_000 {
            let phase = i as f32 / 997.0;
            let exact = (phase * 2.0 * PI).sin();
            assert!((sin_cycles(phase) - exact).abs() < 2e-4, "{phase}");
        }
    }

    #[test]
    fn tanh_is_soft_and_bounded() {
        assert_eq!(tanh(0.0), 0.0);
        assert!((tanh(0.1) - 0.1_f32.tanh()).abs() < 1e-3);
        assert!((tanh(100.0) - 1.0).abs() < 1e-6);
        assert!((tanh(-100.0) + 1.0).abs() < 1e-6);
        for i in -300..300 {
            let x = i as f32 / 100.0;
            assert!((tanh(x) - x.tanh()).abs() < 0.03, "{x}");
        }
    }
}
