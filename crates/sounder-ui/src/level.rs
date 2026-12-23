//! Fader and meter scales, and meter ballistics.
//!
//! The engine sends a new meter value about every 30 ms. The window draws at
//! about 60 frames per second. The ballistics make the display easy to read:
//! the bar goes up at once and falls slowly, and a peak hold line stays for a
//! short time.

use sounder_core::level::{db_to_gain, gain_to_db};

/// The lowest fader position in dB. A fader at this position is silent.
pub const FADER_MIN_DB: f32 = -60.0;

/// The highest fader position in dB.
pub const FADER_MAX_DB: f32 = 12.0;

/// The lowest level on a meter in dB.
pub const METER_MIN_DB: f32 = -48.0;

/// The highest level on a meter in dB.
pub const METER_MAX_DB: f32 = 6.0;

/// The fall speed of a meter bar in dB for each second.
const FALL_DB_PER_SECOND: f32 = 24.0;

/// The time that the peak hold line stays, in seconds.
const HOLD_SECONDS: f32 = 1.5;

/// Give the fader position in dB for a linear gain.
///
/// Silence and gains below the fader range give [`FADER_MIN_DB`].
pub fn gain_to_fader(gain: f32) -> f32 {
    gain_to_db(gain).clamp(FADER_MIN_DB, FADER_MAX_DB)
}

/// Give the linear gain for a fader position in dB. The lowest position gives 0 (silence).
pub fn fader_to_gain(db: f32) -> f32 {
    if db <= FADER_MIN_DB {
        0.0
    } else {
        db_to_gain(db.min(FADER_MAX_DB))
    }
}

/// Give the height of a meter bar for a level in dB, from 0 (bottom) to 1 (top).
pub fn meter_fraction(db: f32) -> f32 {
    ((db - METER_MIN_DB) / (METER_MAX_DB - METER_MIN_DB)).clamp(0.0, 1.0)
}

/// The display state of one meter bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeterBallistics {
    /// The level that the bar shows, in dB.
    pub level_db: f32,
    /// The level of the peak hold line, in dB.
    pub hold_db: f32,
    hold_age: f32,
}

impl Default for MeterBallistics {
    fn default() -> Self {
        Self {
            level_db: METER_MIN_DB,
            hold_db: METER_MIN_DB,
            hold_age: 0.0,
        }
    }
}

impl MeterBallistics {
    /// Move the display to a new input level.
    ///
    /// `gain` is the newest level as a linear gain. `seconds` is the time
    /// since the last update.
    pub fn update(&mut self, gain: f32, seconds: f32) {
        let db = gain_to_db(gain).max(METER_MIN_DB);
        let fallen = self.level_db - FALL_DB_PER_SECOND * seconds;
        self.level_db = db.max(fallen).max(METER_MIN_DB);

        self.hold_age += seconds;
        if db >= self.hold_db {
            self.hold_db = db;
            self.hold_age = 0.0;
        } else if self.hold_age > HOLD_SECONDS {
            self.hold_db = self.level_db;
        }
    }

    /// Tell if the meter shows a level above the bottom of the scale.
    pub fn is_active(&self) -> bool {
        self.level_db > METER_MIN_DB || self.hold_db > METER_MIN_DB
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fader_round_trip() {
        for db in [-48.0, -12.0, 0.0, 6.0, 12.0] {
            assert!((gain_to_fader(fader_to_gain(db)) - db).abs() < 1e-3);
        }
    }

    #[test]
    fn fader_bottom_is_silence() {
        assert_eq!(fader_to_gain(FADER_MIN_DB), 0.0);
        assert_eq!(gain_to_fader(0.0), FADER_MIN_DB);
        assert_eq!(gain_to_fader(100.0), FADER_MAX_DB);
    }

    #[test]
    fn meter_fraction_range() {
        assert_eq!(meter_fraction(METER_MIN_DB), 0.0);
        assert_eq!(meter_fraction(METER_MAX_DB), 1.0);
        assert_eq!(meter_fraction(-200.0), 0.0);
        assert!((meter_fraction(-21.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn meter_rises_at_once_and_falls_slowly() {
        let mut meter = MeterBallistics::default();
        meter.update(1.0, 0.016);
        assert!(meter.level_db.abs() < 1e-3);
        meter.update(0.0, 0.5);
        // 0.5 s at 24 dB/s: 12 dB lower.
        assert!((meter.level_db + 12.0).abs() < 1e-3);
        assert!(meter.hold_db.abs() < 1e-3, "the hold stays");
    }

    #[test]
    fn hold_drops_after_hold_time() {
        let mut meter = MeterBallistics::default();
        meter.update(1.0, 0.016);
        // 4 s: longer than the hold time and the full fall of 48 dB at 24 dB/s.
        for _ in 0..200 {
            meter.update(0.0, 0.02);
        }
        assert_eq!(meter.level_db, METER_MIN_DB);
        assert_eq!(meter.hold_db, METER_MIN_DB);
        assert!(!meter.is_active());
    }
}
