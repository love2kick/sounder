//! The modulators before phase 180, for the comparison of the samples. The parameters are the
//! first ones of the lists of now.

use super::{follower, lfo, random, steps};
use crate::device::Device;
use crate::lfo::{Lfo, LfoShape, sync_beats};
use crate::param::ParamInfo;
use crate::transport::TransportInfo;

/// The number of steps.
const STEPS: usize = 16;

/// Give the value of parameter `index` from `params`, or the default.
fn initial(infos: &[ParamInfo], params: &[f32], index: usize) -> f32 {
    infos[index].clamp(params.get(index).copied().unwrap_or(infos[index].default))
}

/// An LFO that modulates parameters. The output goes from -1 to 1, or from 0
/// to 1 with the unipolar polarity.
#[derive(Debug, Clone)]
pub(super) struct LfoModulator {
    sample_rate: f32,
    values: [f32; 5],
    lfo: Lfo,
    transport: TransportInfo,
    output: f32,
}

impl LfoModulator {
    /// Make an LFO modulator for a sample rate in Hz with the parameter values `params`.
    pub(super) fn new(sample_rate: f32, params: &[f32]) -> Self {
        Self {
            sample_rate,
            values: std::array::from_fn(|i| initial(&lfo::PARAMS, params, i)),
            lfo: Lfo::new(0.0, 11),
            transport: TransportInfo::default(),
            output: 0.0,
        }
    }
}

impl Device for LfoModulator {
    fn set_param(&mut self, index: usize, value: f32) {
        if let Some(info) = lfo::PARAMS.get(index) {
            self.values[index] = info.clamp(value);
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let shape = LfoShape::from_step(self.values[lfo::SHAPE]);
        let value = self.lfo.value_at(shape, self.values[lfo::PHASE] / 360.0);
        self.output = if self.values[lfo::POLARITY] >= 0.5 {
            0.5 + 0.5 * value
        } else {
            value
        };
        let sync = sync_beats(self.values[lfo::SYNC]);
        self.lfo.next_value(
            shape,
            self.values[lfo::RATE],
            sync,
            &self.transport,
            self.sample_rate,
        );
        self.transport = self.transport.advanced(1);
        (left, right)
    }

    /// The engine reads the output only after the last frame of a part: the
    /// frames before it only move the phase.
    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        let Some((last, rest)) = frames.split_last_mut() else {
            return;
        };
        let shape = LfoShape::from_step(self.values[lfo::SHAPE]);
        let sync = sync_beats(self.values[lfo::SYNC]);
        let rate = self.values[lfo::RATE];
        let random = matches!(shape, LfoShape::SampleHold | LfoShape::Random);
        let steps = rest.len() as u32;
        if random {
            // A random shape needs each wrap of the phase.
            for _ in 0..steps {
                self.lfo
                    .advance(rate, sync, &self.transport, self.sample_rate);
                self.transport = self.transport.advanced(1);
            }
        } else if steps > 0 && sync.is_some() && self.transport.playing {
            // The song position sets the phase in each frame: only the last
            // move before the last frame counts.
            self.transport = self.transport.advanced(steps - 1);
            self.lfo
                .advance(rate, sync, &self.transport, self.sample_rate);
            self.transport = self.transport.advanced(1);
        } else if steps > 0 {
            self.lfo
                .advance_frames(rest.len(), rate, sync, &self.transport, self.sample_rate);
            self.transport = self.transport.advanced(steps);
        }
        *last = self.process(last.0, last.1);
    }

    fn set_tempo(&mut self, bpm: f64) {
        self.transport.tempo = bpm;
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.transport = *transport;
    }

    fn display_value(&self) -> f32 {
        self.output
    }

    fn modulation(&self) -> Option<f32> {
        Some(self.output)
    }

    fn modulation_is_bipolar(&self) -> bool {
        self.values[lfo::POLARITY] < 0.5
    }
}

/// An envelope follower: the level of the input, or of the side-chain input
/// when the device has one. The output goes from 0 to 1.
#[derive(Debug, Clone)]
pub(super) struct EnvelopeFollower {
    sample_rate: f32,
    values: [f32; 3],
    /// The gain of the input as a factor.
    gain: f32,
    /// The coefficients of the attack and the release (one-pole).
    attack: f32,
    release: f32,
    /// The side-chain frame of the next process call, if the device has a side-chain input.
    side: Option<f32>,
    level: f32,
}

impl EnvelopeFollower {
    /// Make an envelope follower for a sample rate in Hz with the parameter values `params`.
    pub(super) fn new(sample_rate: f32, params: &[f32]) -> Self {
        let mut follower = Self {
            sample_rate,
            values: std::array::from_fn(|i| initial(&follower::PARAMS, params, i)),
            gain: 1.0,
            attack: 0.0,
            release: 0.0,
            side: None,
            level: 0.0,
        };
        follower.update();
        follower
    }

    /// Make the coefficients from the parameter values.
    fn update(&mut self) {
        let coefficient = |seconds: f32| (-1.0 / (seconds * self.sample_rate)).exp();
        self.gain = sounder_core::level::db_to_gain(self.values[follower::GAIN]);
        self.attack = coefficient(self.values[follower::ATTACK]);
        self.release = coefficient(self.values[follower::RELEASE]);
    }
}

impl Device for EnvelopeFollower {
    fn set_param(&mut self, index: usize, value: f32) {
        if let Some(info) = follower::PARAMS.get(index) {
            self.values[index] = info.clamp(value);
            self.update();
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let input = self
            .side
            .take()
            .unwrap_or_else(|| left.abs().max(right.abs()));
        let target = (input * self.gain).min(1.0);
        let coefficient = if target > self.level {
            self.attack
        } else {
            self.release
        };
        self.level = target + (self.level - target) * coefficient;
        (left, right)
    }

    fn set_sidechain(&mut self, left: f32, right: f32) {
        self.side = Some(left.abs().max(right.abs()));
    }

    fn reset(&mut self) {
        self.level = 0.0;
    }

    fn display_value(&self) -> f32 {
        self.level
    }

    fn modulation(&self) -> Option<f32> {
        Some(self.level)
    }

    fn modulation_is_bipolar(&self) -> bool {
        false
    }
}

/// A step sequence of values. The output goes from -1 to 1.
#[derive(Debug, Clone)]
pub(super) struct StepModulator {
    sample_rate: f32,
    values: [f32; steps::FIRST + STEPS],
    /// The position in steps for a free rate.
    position: f64,
    transport: TransportInfo,
    output: f32,
}

impl StepModulator {
    /// Make a step modulator for a sample rate in Hz with the parameter values `params`.
    pub(super) fn new(sample_rate: f32, params: &[f32]) -> Self {
        Self {
            sample_rate,
            values: std::array::from_fn(|i| initial(&steps::PARAMS, params, i)),
            position: 0.0,
            transport: TransportInfo::default(),
            output: 0.0,
        }
    }

    /// Give the output at a position in steps (the whole part is the step).
    fn value_at(&self, position: f64) -> f32 {
        let length = (self.values[steps::LENGTH].round() as usize).clamp(1, STEPS);
        let step = position.floor().rem_euclid(length as f64) as usize;
        let phase = position.rem_euclid(1.0) as f32;
        let value = self.values[steps::FIRST + step];
        let glide = self.values[steps::GLIDE];
        if glide <= 0.0 || phase < 1.0 - glide {
            return value;
        }
        // The last part of the step glides to the value of the next step.
        let next = self.values[steps::FIRST + (step + 1) % length];
        value + (next - value) * (phase - (1.0 - glide)) / glide
    }
}

impl Device for StepModulator {
    fn set_param(&mut self, index: usize, value: f32) {
        if let Some(info) = steps::PARAMS.get(index) {
            self.values[index] = info.clamp(value);
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let increment = match sync_beats(self.values[steps::SYNC]) {
            Some(beats) if self.transport.playing => {
                // The steps follow the song position.
                self.position = self.transport.beats / beats;
                self.transport.beats_per_frame / beats
            }
            Some(beats) => self.transport.tempo / 60.0 / beats / f64::from(self.sample_rate),
            None => f64::from(self.values[steps::RATE]) / f64::from(self.sample_rate),
        };
        self.output = self.value_at(self.position);
        self.position += increment;
        if self.position > 1.0e9 {
            self.position = self.position.rem_euclid(STEPS as f64);
        }
        self.transport = self.transport.advanced(1);
        (left, right)
    }

    /// Only the output of the last frame counts: the frames before it only
    /// move the position, in one step.
    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        let Some((last, rest)) = frames.split_last_mut() else {
            return;
        };
        match sync_beats(self.values[steps::SYNC]) {
            // The song position sets the position in the last frame.
            Some(_) if self.transport.playing => {
                self.transport = self.transport.advanced(rest.len() as u32);
            }
            sync => {
                let increment = match sync {
                    Some(beats) => {
                        self.transport.tempo / 60.0 / beats / f64::from(self.sample_rate)
                    }
                    None => f64::from(self.values[steps::RATE]) / f64::from(self.sample_rate),
                };
                // One step for the whole part, up to the rounding of the sum.
                self.position += increment * rest.len() as f64;
                if self.position > 1.0e9 {
                    self.position = self.position.rem_euclid(STEPS as f64);
                }
                self.transport = self.transport.advanced(rest.len() as u32);
            }
        }
        *last = self.process(last.0, last.1);
    }

    fn set_tempo(&mut self, bpm: f64) {
        self.transport.tempo = bpm;
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.transport = *transport;
    }

    fn display_value(&self) -> f32 {
        self.output
    }

    fn modulation(&self) -> Option<f32> {
        Some(self.output)
    }
}

/// New random values at a rate. The output goes from -1 to 1.
#[derive(Debug, Clone)]
pub(super) struct RandomModulator {
    sample_rate: f32,
    values: [f32; 3],
    lfo: Lfo,
    transport: TransportInfo,
    output: f32,
}

impl RandomModulator {
    /// Make a random modulator for a sample rate in Hz with the parameter values `params`.
    pub(super) fn new(sample_rate: f32, params: &[f32]) -> Self {
        Self {
            sample_rate,
            values: std::array::from_fn(|i| initial(&random::PARAMS, params, i)),
            lfo: Lfo::new(0.0, 23),
            transport: TransportInfo::default(),
            output: 0.0,
        }
    }
}

impl Device for RandomModulator {
    fn set_param(&mut self, index: usize, value: f32) {
        if let Some(info) = random::PARAMS.get(index) {
            self.values[index] = info.clamp(value);
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let shape = if self.values[random::SMOOTH] >= 0.5 {
            LfoShape::Random
        } else {
            LfoShape::SampleHold
        };
        self.output = self.lfo.next_value(
            shape,
            self.values[random::RATE],
            sync_beats(self.values[random::SYNC]),
            &self.transport,
            self.sample_rate,
        );
        self.transport = self.transport.advanced(1);
        (left, right)
    }

    /// Only the output of the last frame counts: the frames before it only move the phase.
    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        let Some((last, rest)) = frames.split_last_mut() else {
            return;
        };
        let rate = self.values[random::RATE];
        let sync = sync_beats(self.values[random::SYNC]);
        for _ in 0..rest.len() {
            self.lfo
                .advance(rate, sync, &self.transport, self.sample_rate);
            self.transport = self.transport.advanced(1);
        }
        *last = self.process(last.0, last.1);
    }

    fn set_tempo(&mut self, bpm: f64) {
        self.transport.tempo = bpm;
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.transport = *transport;
    }

    fn display_value(&self) -> f32 {
        self.output
    }

    fn modulation(&self) -> Option<f32> {
        Some(self.output)
    }
}
