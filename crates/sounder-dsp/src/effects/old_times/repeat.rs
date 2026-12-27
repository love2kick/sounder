//! The beat repeat before project version 48.

use std::sync::LazyLock;

use sounder_core::level::db_to_gain;

use crate::device::Device;
use crate::effects::Ramps;
use crate::effects::beat_repeat::{
    self, CHANCE, DECAY, GATE, GRID, INTERVAL, MODE, OFFSET, PITCH_DECAY, VOLUME,
};
use crate::param::ParamInfo;
use crate::transport::TransportInfo;

const INTERVALS: [f64; 5] = [1.0, 2.0, 4.0, 8.0, 16.0];
const GRIDS: [f64; 5] = [0.125, 0.25, 0.5, 1.0, 2.0];
const MAX_SECONDS: f32 = 4.0;
const FADE_SECONDS: f32 = 0.002;

pub(super) const COUNT: usize = 9;

static PARAMS: LazyLock<[ParamInfo; COUNT]> =
    LazyLock::new(|| std::array::from_fn(|n| beat_repeat::PARAMS[n]));

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Idle,
    Recording,
    Repeating,
}

#[derive(Debug, Clone)]
pub(super) struct OldBeatRepeat {
    rate: f32,
    ramps: Ramps<COUNT>,
    transport: TransportInfo,
    buffer: Box<[(f32, f32)]>,
    state: State,
    grid_frames: usize,
    elapsed: usize,
    gate_frames: usize,
    interval: i64,
    seed: u32,
}

impl OldBeatRepeat {
    pub(super) fn new(rate: f32, params: &[f32]) -> Self {
        Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            transport: TransportInfo::default(),
            buffer: vec![(0.0, 0.0); (MAX_SECONDS * rate) as usize].into_boxed_slice(),
            state: State::Idle,
            grid_frames: 0,
            elapsed: 0,
            gate_frames: 0,
            interval: i64::MIN,
            seed: 0x2545_F491,
        }
    }

    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32
    }

    fn check_start(&mut self) {
        let t = self.transport;
        let interval = INTERVALS[(self.ramps.get(INTERVAL) as usize).min(4)];
        let offset = f64::from(self.ramps.get(OFFSET).round()) * 0.25;
        let number = ((t.beats - offset) / interval).floor() as i64;
        if number == self.interval {
            return;
        }
        let first = self.interval == i64::MIN;
        self.interval = number;
        if first || self.random() >= self.ramps.get(CHANCE) {
            return;
        }
        let frames_per_beat = 1.0 / t.beats_per_frame.max(1e-12);
        let grid = GRIDS[(self.ramps.get(GRID) as usize).min(4)];
        self.grid_frames = ((grid * frames_per_beat) as usize).clamp(1, self.buffer.len());
        let gate = f64::from(self.ramps.get(GATE).round()) * 0.25;
        self.gate_frames = (gate * frames_per_beat) as usize;
        self.elapsed = 0;
        self.state = State::Recording;
    }

    fn repeat_frame(&self) -> (f32, f32) {
        let position = self.elapsed % self.grid_frames;
        let count = self.elapsed / self.grid_frames;
        let fade = (FADE_SECONDS * self.rate).max(1.0);
        let edge = (position as f32 + 0.5)
            .min((self.grid_frames - position) as f32 - 0.5)
            .max(0.0);
        let window = (edge / fade).min(1.0);
        let decay = (1.0 - self.ramps.get(DECAY)).powi(count as i32);
        let gain = window * decay * db_to_gain(self.ramps.get(VOLUME));
        let (l, r) = self.read(position, count);
        (l * gain, r * gain)
    }

    fn read(&self, position: usize, count: usize) -> (f32, f32) {
        let semitones = self.ramps.get(PITCH_DECAY) * count as f32;
        if semitones <= 0.0 {
            return self.buffer[position];
        }
        let at = position as f32 * (-semitones / 12.0).exp2();
        let index = at as usize;
        let next = (index + 1).min(self.grid_frames - 1);
        let fraction = at - index as f32;
        let (a, b) = (self.buffer[index], self.buffer[next]);
        (a.0 + (b.0 - a.0) * fraction, a.1 + (b.1 - a.1) * fraction)
    }
}

impl Device for OldBeatRepeat {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        if self.transport.playing {
            self.check_start();
        } else {
            self.state = State::Idle;
            self.interval = i64::MIN;
        }
        self.transport = self.transport.advanced(1);
        let mode = self.ramps.get(MODE) as usize;
        let dry = if mode == 2 { (0.0, 0.0) } else { (left, right) };
        match self.state {
            State::Idle => dry,
            State::Recording => {
                self.buffer[self.elapsed] = (left, right);
                self.elapsed += 1;
                if self.elapsed >= self.grid_frames {
                    self.state = if self.elapsed >= self.gate_frames {
                        State::Idle
                    } else {
                        State::Repeating
                    };
                }
                dry
            }
            State::Repeating => {
                let repeat = self.repeat_frame();
                self.elapsed += 1;
                if self.elapsed >= self.gate_frames {
                    self.state = State::Idle;
                }
                match mode {
                    0 => (dry.0 + repeat.0, dry.1 + repeat.1),
                    _ => repeat,
                }
            }
        }
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        self.transport = *transport;
    }

    fn reset(&mut self) {
        self.state = State::Idle;
        self.interval = i64::MIN;
    }
}
