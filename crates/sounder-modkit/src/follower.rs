//! The audio follower: the level of an audio signal as a source.

use serde::{Deserialize, Serialize};

use crate::route::finite_or_zero;

/// The settings of the audio follower.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FollowerSettings {
    /// The input gain in dB.
    pub gain: f32,
    /// The attack time in seconds.
    pub attack: f32,
    /// The release time in seconds.
    pub release: f32,
}

impl Default for FollowerSettings {
    fn default() -> Self {
        Self {
            gain: 0.0,
            attack: 0.005,
            release: 0.15,
        }
    }
}

impl FollowerSettings {
    /// Give the settings with the values in their ranges.
    pub fn clamped(self) -> Self {
        Self {
            gain: finite_or_zero(self.gain).clamp(-24.0, 24.0),
            attack: finite_or_zero(self.attack).clamp(0.000_1, 1.0),
            release: finite_or_zero(self.release).clamp(0.001, 5.0),
        }
    }
}

/// A peak follower with an attack and a release. The level goes from 0 to 1.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Follower {
    level: f32,
    gain: f32,
    attack: f32,
    release: f32,
}

impl Follower {
    /// Make a follower for a sample rate in Hz.
    pub fn new(settings: &FollowerSettings, sample_rate: f32) -> Self {
        let mut follower = Self::default();
        follower.set(settings, sample_rate);
        follower
    }

    /// Change the settings. The level stays.
    pub fn set(&mut self, settings: &FollowerSettings, sample_rate: f32) {
        let settings = settings.clamped();
        let coefficient = |seconds: f32| (-1.0 / (seconds * sample_rate)).exp();
        self.gain = 10.0_f32.powf(settings.gain / 20.0);
        self.attack = coefficient(settings.attack);
        self.release = coefficient(settings.release);
    }

    /// Follow one sample of the input and give the level.
    #[inline]
    pub fn process(&mut self, input: f32) -> f32 {
        let target = (input.abs() * self.gain).min(1.0);
        let coefficient = if target > self.level {
            self.attack
        } else {
            self.release
        };
        self.level = target + (self.level - target) * coefficient;
        self.level
    }

    /// The current level.
    pub fn level(&self) -> f32 {
        self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rises_with_a_signal_and_falls_in_silence() {
        let rate = 48_000.0;
        let mut follower = Follower::new(&FollowerSettings::default(), rate);
        for n in 0..4_800 {
            follower.process(if n % 2 == 0 { 0.5 } else { -0.5 });
        }
        assert!((follower.level() - 0.5).abs() < 0.01);
        for _ in 0..48_000 {
            follower.process(0.0);
        }
        assert!(follower.level() < 0.01);
    }

    #[test]
    fn gain_and_limit() {
        let settings = FollowerSettings {
            gain: 24.0,
            attack: 0.000_1,
            ..FollowerSettings::default()
        };
        let mut follower = Follower::new(&settings, 48_000.0);
        for _ in 0..100 {
            follower.process(0.5);
        }
        assert!((follower.level() - 1.0).abs() < 1e-3);
    }
}
