//! The way from the chip to the output line: noise floor, low-pass and high-pass.

use std::f64::consts::{PI, TAU};

use crate::clock::Clock;
use crate::model::{
    COMPUTER_HIGH_PASS, COMPUTER_LOW_PASS, NOISE_PEAK, PLAIN_HIGH_PASS, REST_LEVEL,
};

/// The noise of the chip and the computer. The same seed gives the same noise.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NoiseFloor {
    /// The state of the generator. It is never 0.
    state: u32,
    /// The peak in signal units, 0 for no noise.
    peak: f64,
}

impl NoiseFloor {
    /// Make a generator without noise.
    pub(crate) fn new(seed: u32) -> Self {
        // An odd factor spreads the bits of small seeds. The last bit keeps the state above 0.
        Self {
            state: seed.wrapping_mul(0x9E37_79B9) | 1,
            peak: 0.0,
        }
    }

    /// Set the level, 0 to 1.
    pub(crate) fn set_level(&mut self, level: f64) {
        self.peak = level * NOISE_PEAK;
    }

    /// Tell if there is no noise.
    pub(crate) fn is_off(&self) -> bool {
        self.peak == 0.0
    }

    /// Add the noise to the next samples.
    pub(crate) fn add(&mut self, samples: &mut [f64]) {
        if self.is_off() {
            return;
        }
        let scale = self.peak / f64::from(1_u32 << 31);
        for sample in samples {
            // The xorshift generator with 32 bits.
            self.state ^= self.state << 13;
            self.state ^= self.state >> 17;
            self.state ^= self.state << 5;
            *sample += f64::from(self.state.cast_signed()) * scale;
        }
    }
}

/// The filters behind the chip.
///
/// The constant part of the chip is not in the states: only its steps come in, with
/// [`step`](Self::step). So the line rests at 0 at each volume.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Line {
    /// The part of the way to the input that each filter goes in one sample.
    low_rate: f64,
    high_rate: f64,
    /// The low-pass is on.
    computer: bool,
    low: f64,
    high: f64,
}

impl Line {
    /// Make a line at rest.
    pub(crate) fn new(clock: Clock, computer: bool) -> Self {
        let mut line = Self {
            low_rate: 0.0,
            high_rate: 0.0,
            computer,
            low: 0.0,
            high: 0.0,
        };
        line.set(clock, computer);
        line
    }

    /// Turn the filter of the computer on or off. The other filter is a high-pass at 5 Hz.
    pub(crate) fn set(&mut self, clock: Clock, computer: bool) {
        let rate = clock.sample_rate();
        let speed = (PI * COMPUTER_LOW_PASS / rate).tan();
        self.low_rate = speed / (1.0 + speed);
        let high_pass = if computer {
            COMPUTER_HIGH_PASS
        } else {
            PLAIN_HIGH_PASS
        };
        self.high_rate = 1.0 - (-TAU * high_pass / rate).exp();
        self.computer = computer;
    }

    /// Move the constant part of the input by `step`.
    pub(crate) fn step(&mut self, step: f64) {
        if self.computer {
            self.low -= step;
        }
        self.high -= step;
    }

    /// Filter the next samples.
    pub(crate) fn run(&mut self, samples: &mut [f64]) {
        let (low_rate, high_rate) = (self.low_rate, self.high_rate);
        let (mut low, mut high) = (self.low, self.high);
        if self.computer {
            // Trapezoidal, as the filter of the chip: the cutoff is exact.
            for sample in samples {
                let input = *sample;
                let passed = low + (input - low) * low_rate;
                low = low * (1.0 - 2.0 * low_rate) + input * (2.0 * low_rate);
                *sample = passed - high;
                high = high * (1.0 - high_rate) + passed * high_rate;
            }
        } else {
            for sample in samples {
                // The low-pass follows the signal, so it starts without a jump.
                low = *sample;
                *sample = low - high;
                high = high * (1.0 - high_rate) + low * high_rate;
            }
        }
        (self.low, self.high) = (low, high);
    }

    /// Go to rest if the line is quiet, and tell if it rests. Call this only without an input.
    pub(crate) fn settle(&mut self) -> bool {
        let quiet = self.low.abs() < REST_LEVEL && self.high.abs() < REST_LEVEL;
        if quiet {
            (self.low, self.high) = (0.0, 0.0);
        }
        quiet
    }
}

#[cfg(test)]
mod tests;
