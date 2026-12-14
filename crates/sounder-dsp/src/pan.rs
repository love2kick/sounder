//! Stereo pan.

use std::f32::consts::{FRAC_PI_4, SQRT_2};

/// Give the left and right gain for a pan position (constant power).
///
/// `pan` is -1 (left) to 1 (right). The center gives 1.0 on both sides, so a
/// centered channel does not change. The sum of the squared gains is always 2:
/// thus the loudness stays the same in all positions. A hard pan gives +3 dB
/// on one side and silence on the other side.
pub fn constant_power_pan(pan: f32) -> (f32, f32) {
    // The float formula gives 0.99999994 at the center. Unity keeps a centered signal exact.
    if pan == 0.0 {
        return (1.0, 1.0);
    }
    let angle = (pan.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4;
    (angle.cos() * SQRT_2, angle.sin() * SQRT_2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_is_unity() {
        assert_eq!(constant_power_pan(0.0), (1.0, 1.0));
    }

    #[test]
    fn hard_pan_silences_other_side() {
        let (left, right) = constant_power_pan(-1.0);
        assert!((left - SQRT_2).abs() < 1e-6 && right.abs() < 1e-6);
        let (left, right) = constant_power_pan(1.0);
        assert!(left.abs() < 1e-6 && (right - SQRT_2).abs() < 1e-6);
    }

    #[test]
    fn power_is_constant() {
        for step in -10..=10 {
            let (left, right) = constant_power_pan(step as f32 / 10.0);
            assert!((left * left + right * right - 2.0).abs() < 1e-5);
        }
    }
}
