//! The filter of the chip: two integrators in one loop, with a low, a band and a high output.
//!
//! The integrators are trapezoidal, so the loop has no delay and is stable at each cutoff. In the
//! 6581 the resistors of the integrators are transistors: the signal changes their speed, and near
//! the ends of the range they get less current.

use crate::chip::CHUNK;
use crate::model::{Model, REST_LEVEL, SPEED_RANGE};

/// The settings of the filter that change only with the registers.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tuning {
    /// `tan(π × cutoff / sample rate)`: the speed of the integrators.
    pub(crate) speed: f64,
    /// The damping. It is above 0.
    pub(crate) damping: f64,
    /// The parts of the low, the band and the high output, 0 or 1.
    pub(crate) outputs: [f64; 3],
    /// The constant part of the routed voices.
    pub(crate) offset: f64,
}

/// The state of the filter. The constant part of the voices is not in it.
#[derive(Clone, Copy, Debug)]
struct State {
    /// The band integrator.
    band: f64,
    /// The low integrator.
    low: f64,
    /// The high and the band output of the last sample.
    last: [f64; 2],
    /// The distortion of the band and the low integrator for the next sample.
    factors: [f64; 2],
}

impl State {
    const REST: Self = Self {
        band: 0.0,
        low: 0.0,
        last: [0.0; 2],
        factors: [1.0; 2],
    };
}

/// The filter of one chip.
pub(crate) struct Filter {
    pub(crate) model: &'static Model,
    pub(crate) tuning: Tuning,
    state: State,
    resting: bool,
}

impl Filter {
    /// Make a filter at rest.
    pub(crate) fn new(model: &'static Model, tuning: Tuning) -> Self {
        Self {
            model,
            tuning,
            state: State::REST,
            resting: true,
        }
    }

    /// Tell if an input of 0 gives an output of 0.
    pub(crate) fn is_resting(&self) -> bool {
        self.resting
    }

    /// Go to rest if the filter is quiet. Call this only while there is no input.
    pub(crate) fn settle(&mut self) {
        let State {
            band, low, last, ..
        } = self.state;
        let quiet = |x: &f64| x.abs() < REST_LEVEL;
        if [band, low].iter().chain(&last).all(quiet) {
            self.state = State::REST;
            self.resting = true;
        }
    }

    /// Replace the first `count` samples by the sum of the selected outputs.
    pub(crate) fn run(&mut self, samples: &mut [f64; CHUNK], count: usize) {
        self.resting = false;
        let samples = &mut samples[..count];
        if self.model.distortion == 0.0 {
            self.run_straight(samples);
        } else {
            self.run_bent(samples);
        }
        let state = self.state;
        if !(state.band + state.low + state.last[0] + state.last[1]).is_finite() {
            self.state = State::REST;
        }
    }

    /// Run the filter of the 8580: the same speed for each sample.
    ///
    /// It needs no limit: with a damping of at least 0.25 its states stay under 20.
    fn run_straight(&mut self, samples: &mut [f64]) {
        let tuning = self.tuning;
        let step = Step::new(tuning.speed, tuning.speed, tuning.damping);
        let State {
            mut band,
            mut low,
            mut last,
            ..
        } = self.state;
        for sample in samples {
            let input = *sample;
            let next = step.apply(band, low, input);
            let [low_out, band_out, high] = step.outputs([band, low], next, input);
            [band, low] = next;
            last = [high, band_out];
            *sample = tuning.sum([low_out, band_out, high]);
        }
        self.state = State {
            band,
            low,
            last,
            factors: [1.0; 2],
        };
    }

    /// Run the filter of the 6581: the high and the band output set the speeds.
    fn run_bent(&mut self, samples: &mut [f64]) {
        let tuning = self.tuning;
        let limit = self.model.limit;
        let bend = Bend {
            distortion: self.model.distortion,
            load: 1.0 / (self.model.saturation * self.model.saturation),
        };
        let State {
            mut band,
            mut low,
            last: [mut high, mut band_out],
            mut factors,
        } = self.state;
        for sample in samples {
            let input = *sample;
            let [first, second] = factors.map(|factor| tuning.speed * factor);
            let step = Step::new(first, second, tuning.damping);
            // The new factors act one sample later (4 µs). So the processor can prepare a step
            // while it calculates the one before: this makes the filter two times faster.
            factors = [
                bend.factor(high, band),
                bend.factor(band_out, low + tuning.offset),
            ];
            let next = step.apply(band, low, input);
            let low_out;
            [low_out, band_out, high] = step.outputs([band, low], next, input);
            [band, low] = next.map(|state| state.clamp(-limit, limit));
            *sample = tuning.sum([low_out, band_out, high]);
        }
        self.state = State {
            band,
            low,
            last: [high, band_out],
            factors,
        };
    }
}

impl Tuning {
    /// Give the sum of the selected outputs: low, band and high.
    #[inline]
    fn sum(&self, [low, band, high]: [f64; 3]) -> f64 {
        self.outputs[0] * low + self.outputs[1] * band + self.outputs[2] * high
    }
}

/// One step of both integrators, with the loop already solved:
///
/// ```text
/// high = input - damping × band_out - low_out
/// band_out = band + first × high          low_out = low + second × band_out
/// next band = 2 × band_out - band         next low = 2 × low_out - low
/// ```
///
/// Each new state is a sum of the old states and the input. This gives the shortest way from one
/// sample to the next.
#[derive(Clone, Copy)]
struct Step {
    damping: f64,
    /// The part of the input, less the low state, in the next band state.
    input: f64,
    /// The part of the band state in the next band state.
    band: f64,
    /// The parts of the input and of the band state in the next low state.
    low_input: f64,
    low_band: f64,
}

impl Step {
    /// Make the step for the speeds of the band and the low integrator.
    #[inline]
    fn new(first: f64, second: f64, damping: f64) -> Self {
        let feedback = damping + second;
        let input = 2.0 * first / (1.0 + first * feedback);
        let loss = input * feedback;
        Self {
            damping,
            input,
            band: 1.0 - loss,
            low_input: second * input,
            low_band: second * (2.0 - loss),
        }
    }

    /// Give the next band and low state.
    #[inline]
    fn apply(&self, band: f64, low: f64, input: f64) -> [f64; 2] {
        let drive = input - low;
        [
            self.band * band + self.input * drive,
            low + (self.low_band * band + self.low_input * drive),
        ]
    }

    /// Give the low, the band and the high output between two states.
    #[inline]
    fn outputs(&self, [band, low]: [f64; 2], next: [f64; 2], input: f64) -> [f64; 3] {
        let band_out = 0.5 * (band + next[0]);
        let low_out = 0.5 * (low + next[1]);
        [low_out, band_out, input - self.damping * band_out - low_out]
    }
}

/// The distortion of an integrator.
#[derive(Clone, Copy)]
struct Bend {
    distortion: f64,
    /// The inverse square of the saturation.
    load: f64,
}

impl Bend {
    /// Give the speed of an integrator at `level` for the input `signal`, relative to a small
    /// signal.
    ///
    /// The integrator gets slower only on its way outward. Without an input it holds its level, so
    /// a cutoff change does not move the constant part.
    #[inline]
    fn factor(self, signal: f64, level: f64) -> f64 {
        let outward = if signal * level > 0.0 { 1.0 } else { 0.0 };
        let load = 1.0 - outward * level * level * self.load;
        ((1.0 - self.distortion * signal) * load).clamp(SPEED_RANGE.0, SPEED_RANGE.1)
    }
}

#[cfg(test)]
mod tests;
