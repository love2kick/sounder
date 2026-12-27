//! Tests of the transfer curve against the devices that settle on a steady level.

use super::*;
use crate::device::Device;
use crate::effects::{compressor::Compressor, glue::Glue};
use crate::param::defaults;

const RATE: f32 = 48_000.0;

/// Give the parameter values with some changes.
fn with(infos: &[ParamInfo], changes: &[(usize, f32)]) -> Vec<f32> {
    let mut values = defaults(infos);
    for (index, value) in changes {
        values[*index] = *value;
    }
    values
}

/// Compare the output level of a device after two seconds with a curve.
fn check(name: &str, curve: GainCurve, make: impl Fn() -> Box<dyn Device>) {
    for level in [-50.0, -30.0, -21.0, -18.0, -14.0, -6.0, 0.0, 3.0] {
        let mut device = make();
        let input = db_to_gain(level);
        let mut out = 0.0;
        for _ in 0..96_000 {
            out = device.process(input, input).0;
        }
        let (got, wanted) = (level_db(out), curve.output(level));
        assert!(
            (got - wanted).abs() < 0.02,
            "{name} at {level} dB: {got} dB, {wanted} dB"
        );
    }
}

#[test]
fn the_curve_is_the_level_of_the_settled_compressor() {
    use compressor::{KNEE, MAKEUP, MIX, PARAMS, RATIO, THRESHOLD};
    for changes in [
        &[][..],
        &[(THRESHOLD, -20.0), (RATIO, 8.0), (KNEE, 0.0), (MAKEUP, 6.0)],
        &[(THRESHOLD, -30.0), (RATIO, 20.0), (KNEE, 12.0), (MIX, 0.4)],
    ] {
        let params = with(&PARAMS, changes);
        check("compressor", GainCurve::compressor(&params), || {
            Box::new(Compressor::new(RATE, &params))
        });
    }
}

#[test]
fn the_curve_is_the_level_of_the_settled_glue_compressor() {
    use glue::{KNEE, MAKEUP, MIX, PARAMS, RANGE, RATIO, SOFT_CLIP, THRESHOLD};
    for changes in [
        &[][..],
        &[(THRESHOLD, -20.0), (RATIO, 2.0), (RANGE, 8.0), (KNEE, 0.0)],
        &[
            (THRESHOLD, -25.0),
            (KNEE, 12.0),
            (MAKEUP, 12.0),
            (SOFT_CLIP, 1.0),
            (MIX, 0.7),
        ],
    ] {
        let params = with(&PARAMS, changes);
        check("glue", GainCurve::glue(&params), || {
            Box::new(Glue::new(RATE, &params))
        });
    }
}

/// The ratio handle of the window uses the way back from a point to a ratio.
#[test]
fn the_ratio_through_a_point_of_the_curve_is_the_ratio() {
    for ratio in [1.0, 1.5, 4.0, 20.0] {
        let params = [-20.0, ratio, 0.01, 0.1, 6.0, 5.0];
        let curve = GainCurve::compressor(&params);
        let wet = curve.straight(6.0);
        assert!((wet - curve.wet(6.0)).abs() < 1e-3, "{ratio}: {wet} dB");
        let found = curve.ratio_through(6.0, wet);
        assert!((found / ratio - 1.0).abs() < 1e-3, "{ratio}: {found}");
    }
    let curve = GainCurve::compressor(&[-20.0]);
    assert_eq!(curve.ratio_through(6.0, 10.0), 1.0);
    assert_eq!(curve.ratio_through(6.0, -20.0), f32::INFINITY);
}

/// An old project has fewer values. The curve takes the defaults of the devices.
#[test]
fn missing_values_are_the_defaults() {
    let curve = GainCurve::glue(&[-12.0, 1.0]);
    assert_eq!(
        (curve.threshold, curve.ratio, curve.knee),
        (-12.0, 4.0, 6.0)
    );
    assert!(!curve.has_dry());
    assert_eq!(
        GainCurve::compressor(&[]),
        GainCurve::compressor(&defaults(&compressor::PARAMS))
    );
}
