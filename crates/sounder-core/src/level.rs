//! Conversion between linear gain and decibels.

/// The lowest level in decibels. Lower levels and silence show as this value.
pub const MIN_DB: f32 = -120.0;

/// Give the level in decibels for a linear gain.
///
/// A gain of 1.0 is 0 dB. A gain of 0.0 or less gives [`MIN_DB`].
pub fn gain_to_db(gain: f32) -> f32 {
    if gain <= 0.0 {
        return MIN_DB;
    }
    (20.0 * gain.log10()).max(MIN_DB)
}

/// Give the linear gain for a level in decibels.
///
/// A level at or below [`MIN_DB`] gives 0.0.
pub fn db_to_gain(db: f32) -> f32 {
    if db <= MIN_DB {
        return 0.0;
    }
    10.0_f32.powf(db / 20.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unity_gain_is_zero_db() {
        assert!(gain_to_db(1.0).abs() < 1e-6);
        assert!((db_to_gain(0.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn half_gain_is_minus_six_db() {
        assert!((gain_to_db(0.5) + 6.0206).abs() < 1e-3);
    }

    #[test]
    fn silence_is_min_db() {
        assert_eq!(gain_to_db(0.0), MIN_DB);
        assert_eq!(gain_to_db(-1.0), MIN_DB);
        assert_eq!(db_to_gain(MIN_DB), 0.0);
    }

    #[test]
    fn conversion_round_trip() {
        for db in [-60.0, -12.0, -3.0, 0.0, 6.0] {
            assert!((gain_to_db(db_to_gain(db)) - db).abs() < 1e-4);
        }
    }
}
