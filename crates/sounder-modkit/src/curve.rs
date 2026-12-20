//! The curve of a route, an envelope segment, an LFO segment and a step.
//!
//! A curve goes from -1 to 1. 0 is a straight line. A positive curve moves
//! fast at the start and slow at the end, a negative curve the other way.

/// The exponent of a full curve is `2^CURVE_OCTAVES` (or its inverse).
const CURVE_OCTAVES: f32 = 3.0;

/// Give `t` (from 0 to 1) on a curve from -1 to 1. 0 gives `t`.
pub fn bend(t: f32, curve: f32) -> f32 {
    if curve == 0.0 {
        return t;
    }
    let t = t.clamp(0.0, 1.0);
    t.powf((-curve.clamp(-1.0, 1.0) * CURVE_OCTAVES).exp2())
}

/// Give a source value (from -1 to 1) on a curve. The sign stays, so the
/// curve of a bipolar value is the same on both sides. 0 gives `value`.
pub fn shape(value: f32, curve: f32) -> f32 {
    if curve == 0.0 {
        return value;
    }
    bend(value.abs(), curve).copysign(value)
}

/// Give `value` on the nearest line of a grid with `divisions` parts from 0
/// to 1. 0 divisions give `value`.
pub fn snap(value: f32, divisions: u32) -> f32 {
    if divisions == 0 {
        return value;
    }
    let steps = divisions as f32;
    (value * steps).round() / steps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_is_a_line_and_the_ends_stay() {
        for t in [0.0, 0.3, 1.0] {
            assert_eq!(bend(t, 0.0), t);
        }
        for curve in [-1.0, -0.4, 0.5, 1.0] {
            assert!(bend(0.0, curve).abs() < 1e-6);
            assert!((bend(1.0, curve) - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn positive_curves_move_fast_first() {
        assert!(bend(0.25, 0.5) > 0.25);
        assert!(bend(0.25, -0.5) < 0.25);
        assert!(bend(0.25, 1.0) > bend(0.25, 0.5));
    }

    #[test]
    fn shape_keeps_the_sign() {
        assert_eq!(shape(-0.5, 0.0), -0.5);
        assert!((shape(-0.5, 0.7) + shape(0.5, 0.7)).abs() < 1e-6);
        assert!(shape(-0.5, 0.7) < -0.5);
    }

    #[test]
    fn snap_to_a_grid() {
        assert_eq!(snap(0.26, 4), 0.25);
        assert_eq!(snap(0.9, 2), 1.0);
        assert_eq!(snap(0.33, 0), 0.33);
    }
}
