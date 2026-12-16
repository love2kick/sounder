//! Beat repeat: repeats a short part of the input on the tempo grid.
//!
//! At each "Interval" (plus the "Offset" in sixteenth notes) the effect
//! starts a repeat with the chance "Chance". It records one "Grid" of the
//! input, then plays that part again and again until "Gate" sixteenth notes
//! from the start have passed. Each repeat is quieter by "Decay" and lower
//! by "Pitch decay" (in semitones, like a tape that runs slower). The mode
//! sets what the user hears:
//! - Mix: the input and the repeats.
//! - Insert: the repeats replace the input while they play.
//! - Gate: only the repeats.
//!
//! The effect follows the transport: it repeats nothing while the transport
//! is stopped. Each repeat has short fades, so the loop seams do not click.

use sounder_core::level::db_to_gain;

use super::Ramps;
use crate::device::Device;
use crate::param::{ParamInfo, Unit};
use crate::transport::TransportInfo;

/// The parameter index of the interval step.
pub const INTERVAL: usize = 0;
/// The parameter index of the offset in sixteenth notes.
pub const OFFSET: usize = 1;
/// The parameter index of the grid step.
pub const GRID: usize = 2;
/// The parameter index of the gate length in sixteenth notes.
pub const GATE: usize = 3;
/// The parameter index of the chance of a repeat.
pub const CHANCE: usize = 4;
/// The parameter index of the decay of each repeat.
pub const DECAY: usize = 5;
/// The parameter index of the mode.
pub const MODE: usize = 6;
/// The parameter index of the volume of the repeats.
pub const VOLUME: usize = 7;
/// The parameter index of the pitch decay: semitones lower for each repeat.
pub const PITCH_DECAY: usize = 8;

/// The interval of each interval step in quarter notes.
const INTERVALS: [f64; 5] = [1.0, 2.0, 4.0, 8.0, 16.0];
/// The grid of each grid step in quarter notes.
const GRIDS: [f64; 5] = [0.125, 0.25, 0.5, 1.0, 2.0];
/// The longest recorded part in seconds. A longer grid (a slow tempo) is cut.
const MAX_SECONDS: f32 = 4.0;
/// The fade at each end of a repeat in seconds.
const FADE_SECONDS: f32 = 0.002;

/// The parameters of beat repeat.
pub static PARAMS: [ParamInfo; 9] = [
    ParamInfo::stepped("Interval", &["1/4", "1/2", "1 bar", "2 bars", "4 bars"], 2),
    ParamInfo::linear("Offset", 0.0, 15.0, 8.0, Unit::Integer),
    ParamInfo::stepped("Grid", &["1/32", "1/16", "1/8", "1/4", "1/2"], 1),
    ParamInfo::linear("Gate", 1.0, 16.0, 4.0, Unit::Integer),
    ParamInfo::linear("Chance", 0.0, 1.0, 1.0, Unit::Percent),
    ParamInfo::linear("Decay", 0.0, 1.0, 0.0, Unit::Percent),
    ParamInfo::stepped("Mode", &["Mix", "Insert", "Gate"], 0),
    ParamInfo::linear("Volume", -36.0, 6.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Pitch decay", 0.0, 12.0, 0.0, Unit::Semitones),
];

/// The state of a repeat.
#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    /// No repeat plays.
    Idle,
    /// The first grid plays and is recorded.
    Recording,
    /// The recorded part plays again.
    Repeating,
}

/// Beat repeat.
#[derive(Debug, Clone)]
pub struct BeatRepeat {
    rate: f32,
    ramps: Ramps<9>,
    transport: TransportInfo,
    buffer: Box<[(f32, f32)]>,
    state: State,
    /// The length of the recorded part in frames.
    grid_frames: usize,
    /// The frames since the start of the repeat.
    elapsed: usize,
    /// The length of the whole repeat (the gate) in frames.
    gate_frames: usize,
    /// The number of the current interval, to find the next interval start.
    interval: i64,
    seed: u32,
}

impl BeatRepeat {
    /// Make beat repeat for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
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

    /// Give a random value from 0 to 1 (xorshift).
    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32
    }

    /// Start a repeat at the current frame if an interval starts here.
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
        // The first frame after a start or a jump only sets the interval number.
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

    /// Give the repeat frame at the current position, with the fades and the decay.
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

    /// Read the recorded part at `position` for repeat number `count`. With a
    /// pitch decay, repeat `count` reads slower by `count` times the decay
    /// (one octave lower is half speed), so it plays the first part of the grid.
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

impl Device for BeatRepeat {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn playing() -> TransportInfo {
        TransportInfo {
            playing: true,
            tempo: 120.0,
            beats: -0.5,
            beats_per_frame: 2.0 / RATE as f64,
            ..TransportInfo::default()
        }
    }

    #[test]
    fn repeats_the_first_grid_on_the_bar_until_the_gate_ends() {
        // Interval 1 bar, offset 0, grid 1/16 (6000 frames), gate 4/16 (24000 frames), insert.
        let mut params = defaults(&PARAMS);
        params[OFFSET] = 0.0;
        params[MODE] = 1.0;
        let mut device = BeatRepeat::new(RATE, &params);
        device.set_transport(&playing());
        // Half a beat (12000 frames) before the bar. Each input frame has its own value.
        let out: Vec<f32> = (0..60_000)
            .map(|n| device.process(n as f32, 0.0).0)
            .collect();
        // The start can be one frame late: the beat position adds up in steps.
        let start = out[12_000 + 6_000 + 3_000] as usize - 3_000;
        assert!((12_000..=12_001).contains(&start), "{start}");
        // The first grid plays as it is.
        assert_eq!(out[start + 100], (start + 100) as f32);
        // The second and the third grid repeat the first (away from the fades).
        for k in [200, 3_000, 5_800] {
            assert_eq!(out[start + 6_000 + k], (start + k) as f32, "{k}");
            assert_eq!(out[start + 12_000 + k], (start + k) as f32, "{k}");
        }
        // After the gate the input plays again.
        assert_eq!(out[start + 24_100], (start + 24_100) as f32);
    }

    #[test]
    fn pitch_decay_reads_each_repeat_slower() {
        // The same set-up as above, with 12 semitones of pitch decay: the
        // first repeat reads at half speed, the second at a quarter.
        let mut params = defaults(&PARAMS);
        params[OFFSET] = 0.0;
        params[MODE] = 1.0;
        params[PITCH_DECAY] = 12.0;
        let mut device = BeatRepeat::new(RATE, &params);
        device.set_transport(&playing());
        let out: Vec<f32> = (0..60_000)
            .map(|n| device.process(n as f32, 0.0).0)
            .collect();
        let start = out[12_000 + 3_000] as usize - 3_000;
        assert_eq!(out[start + 3_000], (start + 3_000) as f32);
        let first = out[start + 6_000 + 3_000] - start as f32;
        let second = out[start + 12_000 + 3_000] - start as f32;
        assert!((first - 1_500.0).abs() < 1.0, "{first}");
        assert!((second - 750.0).abs() < 1.0, "{second}");
    }

    #[test]
    fn stopped_transport_repeats_nothing() {
        let mut device = BeatRepeat::new(RATE, &defaults(&PARAMS));
        for n in 0..96_000 {
            let x = n as f32;
            assert_eq!(device.process(x, x), (x, x));
        }
    }

    #[test]
    fn zero_chance_repeats_nothing() {
        let mut params = defaults(&PARAMS);
        params[CHANCE] = 0.0;
        params[MODE] = 2.0;
        let mut device = BeatRepeat::new(RATE, &params);
        device.set_transport(&playing());
        assert!((0..200_000).all(|_| device.process(1.0, 1.0) == (0.0, 0.0)));
    }
}
