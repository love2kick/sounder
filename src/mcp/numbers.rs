//! The rounding of the numbers in the answers.

/// Round a value to `places` decimals.
pub(super) fn round(value: f64, places: i32) -> f64 {
    let scale = 10f64.powi(places);
    (value * scale).round() / scale
}

/// Round to one decimal, without a negative zero.
pub(super) fn r1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0 + 0.0
}
