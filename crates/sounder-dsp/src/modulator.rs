//! Modulators: devices that move parameters of other devices.
//!
//! A modulator sits in a device chain and lets the audio pass. Each frame it
//! makes one output value: from -1 to 1 for the LFO, the step modulator and
//! the random modulator, from 0 to 1 for the envelope follower. The render
//! graph reads the output (see [`Device::modulation`]) at each automation read
//! and adds it, times an amount, to the values of the target parameters.
//!
//! The rates with a note value follow the tempo of the transport. With a
//! playing transport, the phase follows the song position: a modulator stays
//! in time after a jump.

use crate::device::Device;
use crate::lfo::{Lfo, LfoShape, SYNC_NAMES, sync_beats};
use crate::param::{ParamInfo, Unit};
use crate::transport::TransportInfo;

/// The parameters of the LFO modulator.
pub mod lfo {
    use super::{LfoShape, ParamInfo, SYNC_NAMES, Unit};

    /// The parameter index of the wave shape.
    pub const SHAPE: usize = 0;
    /// The parameter index of the free rate.
    pub const RATE: usize = 1;
    /// The parameter index of the sync step.
    pub const SYNC: usize = 2;
    /// The parameter index of the phase offset.
    pub const PHASE: usize = 3;
    /// The parameter index of the polarity.
    pub const POLARITY: usize = 4;

    /// The names of the polarity steps.
    pub const POLARITIES: [&str; 2] = ["Bipolar", "Unipolar"];

    /// The parameters of the LFO modulator.
    pub static PARAMS: [ParamInfo; 5] = [
        ParamInfo::stepped("Shape", &LfoShape::NAMES, 0),
        ParamInfo::log("Rate", 0.01, 40.0, 1.0, Unit::Hertz),
        ParamInfo::stepped("Sync", &SYNC_NAMES, 0),
        ParamInfo::linear("Phase", 0.0, 360.0, 0.0, Unit::Suffix("°")),
        ParamInfo::stepped("Polarity", &POLARITIES, 0),
    ];
}

/// The parameters of the envelope follower.
pub mod follower {
    use super::{ParamInfo, Unit};

    /// The parameter index of the input gain.
    pub const GAIN: usize = 0;
    /// The parameter index of the attack time.
    pub const ATTACK: usize = 1;
    /// The parameter index of the release time.
    pub const RELEASE: usize = 2;

    /// The parameters of the envelope follower.
    pub static PARAMS: [ParamInfo; 3] = [
        ParamInfo::linear("Gain", -24.0, 24.0, 0.0, Unit::Decibels),
        ParamInfo::log("Attack", 0.000_1, 0.5, 0.005, Unit::Seconds),
        ParamInfo::log("Release", 0.005, 2.0, 0.15, Unit::Seconds),
    ];
}

/// The parameters of the step modulator.
pub mod steps {
    use super::{ParamInfo, SYNC_NAMES, Unit};

    /// The number of steps.
    pub const STEPS: usize = 16;
    /// The parameter index of the sync step: the length of one step.
    pub const SYNC: usize = 0;
    /// The parameter index of the free rate in steps per second.
    pub const RATE: usize = 1;
    /// The parameter index of the number of steps that play.
    pub const LENGTH: usize = 2;
    /// The parameter index of the glide to the next step (a part of a step).
    pub const GLIDE: usize = 3;
    /// The parameter index of the value of step 1. The other steps follow.
    pub const FIRST: usize = 4;

    const fn step(name: &'static str, default: f32) -> ParamInfo {
        ParamInfo::linear(name, -1.0, 1.0, default, Unit::Percent).in_group("Steps")
    }

    /// The parameters of the step modulator.
    pub static PARAMS: [ParamInfo; FIRST + STEPS] = [
        ParamInfo::stepped("Sync", &SYNC_NAMES, 8),
        ParamInfo::log("Rate", 0.1, 40.0, 4.0, Unit::Hertz),
        ParamInfo::linear("Length", 1.0, STEPS as f32, 8.0, Unit::Integer),
        ParamInfo::linear("Glide", 0.0, 1.0, 0.0, Unit::Percent),
        step("Step 1", 1.0),
        step("Step 2", 0.5),
        step("Step 3", 0.0),
        step("Step 4", -0.5),
        step("Step 5", -1.0),
        step("Step 6", -0.5),
        step("Step 7", 0.0),
        step("Step 8", 0.5),
        step("Step 9", 1.0),
        step("Step 10", 0.5),
        step("Step 11", 0.0),
        step("Step 12", -0.5),
        step("Step 13", -1.0),
        step("Step 14", -0.5),
        step("Step 15", 0.0),
        step("Step 16", 0.5),
    ];
}

/// The parameters of the random modulator.
pub mod random {
    use super::{ParamInfo, SYNC_NAMES, Unit};

    /// The parameter index of the free rate: new values a second.
    pub const RATE: usize = 0;
    /// The parameter index of the sync step.
    pub const SYNC: usize = 1;
    /// The parameter index of the smooth step: hold each value or glide.
    pub const SMOOTH: usize = 2;

    /// The names of the smooth steps.
    pub const SMOOTH_NAMES: [&str; 2] = ["Hold", "Glide"];

    /// The parameters of the random modulator.
    pub static PARAMS: [ParamInfo; 3] = [
        ParamInfo::log("Rate", 0.1, 40.0, 2.0, Unit::Hertz),
        ParamInfo::stepped("Sync", &SYNC_NAMES, 0),
        ParamInfo::stepped("Smooth", &SMOOTH_NAMES, 0),
    ];
}

/// Give the value of parameter `index` from `params`, or the default.
fn initial(infos: &[ParamInfo], params: &[f32], index: usize) -> f32 {
    infos[index].clamp(params.get(index).copied().unwrap_or(infos[index].default))
}

/// An LFO that modulates parameters. The output goes from -1 to 1, or from 0
/// to 1 with the unipolar polarity.
#[derive(Debug, Clone)]
pub struct LfoModulator {
    sample_rate: f32,
    values: [f32; 5],
    lfo: Lfo,
    transport: TransportInfo,
    output: f32,
}

impl LfoModulator {
    /// Make an LFO modulator for a sample rate in Hz with the parameter values `params`.
    pub fn new(sample_rate: f32, params: &[f32]) -> Self {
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
pub struct EnvelopeFollower {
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
    pub fn new(sample_rate: f32, params: &[f32]) -> Self {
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
pub struct StepModulator {
    sample_rate: f32,
    values: [f32; steps::FIRST + steps::STEPS],
    /// The position in steps for a free rate.
    position: f64,
    transport: TransportInfo,
    output: f32,
}

impl StepModulator {
    /// Make a step modulator for a sample rate in Hz with the parameter values `params`.
    pub fn new(sample_rate: f32, params: &[f32]) -> Self {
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
        let length = (self.values[steps::LENGTH].round() as usize).clamp(1, steps::STEPS);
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
            self.position = self.position.rem_euclid(steps::STEPS as f64);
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
                    self.position = self.position.rem_euclid(steps::STEPS as f64);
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
pub struct RandomModulator {
    sample_rate: f32,
    values: [f32; 3],
    lfo: Lfo,
    transport: TransportInfo,
    output: f32,
}

impl RandomModulator {
    /// Make a random modulator for a sample rate in Hz with the parameter values `params`.
    pub fn new(sample_rate: f32, params: &[f32]) -> Self {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn outputs(device: &mut dyn Device, frames: usize, input: f32) -> Vec<f32> {
        (0..frames)
            .map(|_| {
                assert_eq!(device.process(input, -input), (input, -input));
                device.modulation().unwrap()
            })
            .collect()
    }

    #[test]
    fn lfo_runs_at_its_rate_and_unipolar_stays_positive() {
        let mut params = defaults(&lfo::PARAMS);
        params[lfo::RATE] = 2.0;
        params[lfo::SHAPE] = 4.0; // square
        let mut device = LfoModulator::new(RATE, &params);
        let values = outputs(&mut device, 48_000, 0.3);
        let rises = values
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] > 0.0)
            .count();
        assert_eq!(rises, 1, "2 Hz: the second cycle starts after one rise");
        device.set_param(lfo::POLARITY, 1.0);
        assert!(
            outputs(&mut device, 48_000, 0.0)
                .iter()
                .all(|v| (0.0..=1.0).contains(v))
        );
    }

    #[test]
    fn synced_lfo_follows_the_tempo_while_stopped() {
        let mut params = defaults(&lfo::PARAMS);
        params[lfo::SYNC] = 5.0; // 1/4
        params[lfo::SHAPE] = 4.0;
        let mut device = LfoModulator::new(RATE, &params);
        device.set_tempo(240.0);
        // 240 BPM: one quarter in 0.25 s, so 4 cycles in one second.
        let values = outputs(&mut device, 48_000, 0.0);
        let rises = values
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] > 0.0)
            .count();
        assert_eq!(rises, 3);
    }

    #[test]
    fn follower_rises_with_the_input_and_falls_after_it() {
        let mut device = EnvelopeFollower::new(RATE, &defaults(&follower::PARAMS));
        let loud = outputs(&mut device, 4_800, 0.8);
        assert!((loud[4_799] - 0.8).abs() < 0.01, "{}", loud[4_799]);
        let quiet = outputs(&mut device, 48_000, 0.0);
        assert!(quiet[47_999] < 0.01);
        assert!(quiet[100] > 0.5, "the release is slow");
    }

    #[test]
    fn follower_uses_the_side_chain_when_it_has_one() {
        let mut device = EnvelopeFollower::new(RATE, &defaults(&follower::PARAMS));
        for _ in 0..4_800 {
            device.set_sidechain(0.5, 0.0);
            device.process(0.0, 0.0);
        }
        assert!((device.modulation().unwrap() - 0.5).abs() < 0.01);
    }

    #[test]
    fn steps_play_in_order_and_glide() {
        let mut params = defaults(&steps::PARAMS);
        params[steps::SYNC] = 0.0; // free
        params[steps::RATE] = 4.0;
        params[steps::LENGTH] = 4.0;
        let mut device = StepModulator::new(RATE, &params);
        let values = outputs(&mut device, 48_000, 0.0);
        // Four steps a second: 1, 0.5, 0, -0.5, then again.
        for (n, expected) in [1.0, 0.5, 0.0, -0.5].into_iter().enumerate() {
            assert_eq!(values[n * 12_000 + 6_000], expected);
        }
        device.set_param(steps::GLIDE, 0.5);
        let values = outputs(&mut device, 12_000, 0.0);
        assert!(
            values.windows(2).all(|w| (w[1] - w[0]).abs() < 0.01),
            "no jumps with glide"
        );
    }

    #[test]
    fn random_holds_each_value_for_one_cycle() {
        let mut params = defaults(&random::PARAMS);
        params[random::RATE] = 10.0;
        let mut device = RandomModulator::new(RATE, &params);
        let values = outputs(&mut device, 48_000, 0.0);
        let changes = values.windows(2).filter(|w| w[0] != w[1]).count();
        assert_eq!(changes, 9);
        assert!(values.iter().all(|v| (-1.0..=1.0).contains(v)));
    }

    #[test]
    fn process_frames_gives_the_output_of_frame_by_frame() {
        let playing = TransportInfo {
            playing: true,
            tempo: 120.0,
            beats: 3.25,
            beats_per_frame: 2.0 / f64::from(RATE),
            ..TransportInfo::default()
        };
        let lfo = |shape: f32, sync: f32| {
            let mut params = defaults(&lfo::PARAMS);
            params[lfo::SHAPE] = shape;
            params[lfo::SYNC] = sync;
            params[lfo::RATE] = 7.0;
            Box::new(LfoModulator::new(RATE, &params)) as Box<dyn Device>
        };
        let step = |sync: f32| {
            let mut params = defaults(&steps::PARAMS);
            params[steps::SYNC] = sync;
            params[steps::GLIDE] = 0.5;
            for (index, value) in params[steps::FIRST..].iter_mut().enumerate() {
                *value = (index as f32 * 0.37).sin();
            }
            Box::new(StepModulator::new(RATE, &params)) as Box<dyn Device>
        };
        type Make<'a> = &'a dyn Fn() -> Box<dyn Device>;
        let make: [(&str, Make); 7] = [
            ("lfo sine free", &|| lfo(0.0, 0.0)),
            ("lfo triangle synced", &|| lfo(1.0, 5.0)),
            ("lfo random free", &|| lfo(6.0, 0.0)),
            ("lfo sample and hold synced", &|| lfo(5.0, 3.0)),
            ("steps free", &|| step(0.0)),
            ("steps synced", &|| step(4.0)),
            ("random", &|| {
                Box::new(RandomModulator::new(RATE, &defaults(&random::PARAMS))) as Box<dyn Device>
            }),
        ];
        for transport in [playing, TransportInfo::default()] {
            for (name, make) in make {
                let (mut frame_by_frame, mut by_part) = (make(), make());
                frame_by_frame.set_transport(&transport);
                by_part.set_transport(&transport);
                for part in [1, 7, 32, 32, 5, 512, 32, 300] {
                    for _ in 0..part {
                        frame_by_frame.process(0.3, -0.2);
                    }
                    let mut frames = vec![(0.3, -0.2); part];
                    by_part.process_frames(&mut frames);
                    assert!(frames.iter().all(|f| *f == (0.3, -0.2)), "{name}");
                    let (a, b) = (
                        frame_by_frame.modulation().unwrap(),
                        by_part.modulation().unwrap(),
                    );
                    assert!((a - b).abs() < 1e-5, "{name}: {a} {b}");
                }
            }
        }
    }
}
