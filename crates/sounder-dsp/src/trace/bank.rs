//! The levels of the many bands of a vocoder in a small form: each point of a history has them.

use crate::approx;
use crate::effects::FLOOR_DB;

/// The most bands of [`BankLevels`].
pub const BANK_BANDS: usize = 32;

/// A level in steps of 0.5 dB from -120 dB to 7.5 dB, in one byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SmallLevel(u8);

impl SmallLevel {
    /// Silence: -120 dB.
    pub const SILENCE: Self = Self(0);

    /// Make the level of a linear peak value.
    pub fn of_peak(peak: f32) -> Self {
        if peak <= 1e-6 {
            return Self::SILENCE;
        }
        // 20 log10(x) dB in steps of 0.5 dB. The cast keeps the limits.
        let db = approx::log2(peak) * (20.0 * std::f32::consts::LOG10_2);
        Self(((db - FLOOR_DB) * 2.0 + 0.5) as u8)
    }

    /// Give the level in dB.
    pub fn db(self) -> f32 {
        FLOOR_DB + 0.5 * f32::from(self.0)
    }
}

/// What a vocoder does in each band.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BankLevels {
    /// The level of the modulator in each band. It opens the same band of the carrier.
    pub modulator: [SmallLevel; BANK_BANDS],
    /// The level of the carrier after each band.
    pub output: [SmallLevel; BANK_BANDS],
    /// How much the modulator is a consonant, from 0 to 1.
    pub consonant: f32,
}

impl BankLevels {
    /// All bands without a sound.
    pub const SILENCE: Self = Self {
        modulator: [SmallLevel::SILENCE; BANK_BANDS],
        output: [SmallLevel::SILENCE; BANK_BANDS],
        consonant: 0.0,
    };

    /// Add the levels of the time after this one.
    pub fn join(&mut self, next: Self) {
        let bands = self.modulator.iter_mut().chain(&mut self.output);
        for (level, next) in bands.zip(next.modulator.iter().chain(&next.output)) {
            *level = (*level).max(*next);
        }
        self.consonant = self.consonant.max(next.consonant);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_level_is_near_the_peak() {
        for db in [-119.0, -60.0, -12.3, 0.0, 6.0] {
            let level = SmallLevel::of_peak(10.0_f32.powf(db / 20.0)).db();
            assert!((level - db).abs() <= 0.26, "{db}: {level}");
        }
        assert_eq!(SmallLevel::of_peak(0.0), SmallLevel::SILENCE);
        assert_eq!(SmallLevel::of_peak(1_000.0).db(), 7.5);
    }

    #[test]
    fn a_join_keeps_the_highest_levels() {
        let level = |peak| SmallLevel::of_peak(peak);
        let mut first = BankLevels::SILENCE;
        first.modulator[3] = level(0.5);
        first.output[4] = level(0.1);
        let mut second = BankLevels::SILENCE;
        second.modulator[3] = level(0.2);
        second.output[4] = level(0.3);
        second.consonant = 0.4;
        first.join(second);
        let found = (first.modulator[3], first.output[4], first.consonant);
        assert_eq!(found, (level(0.5), level(0.3), 0.4));
    }
}
