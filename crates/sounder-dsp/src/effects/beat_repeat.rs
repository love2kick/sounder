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
//! "Triplet" makes the grid shorter, "Variation" gives a repeat half or double the grid by
//! chance, "Hold" repeats from the next grid line until it goes off, and a filter shapes only
//! the repeats.
//!
//! The effect follows the transport: it repeats nothing while the transport
//! is stopped. Each repeat has short fades, so the loop seams do not click.

use sounder_core::level::db_to_gain;

use super::Ramps;
use super::filter_delay::filter::{Kind, LineFilter, Shape};
use super::side_lfo::Tap;
use super::swap::blend;
use crate::device::Device;
use crate::param::{ParamInfo, Snap, Unit};
use crate::smoothed::Switch;
use crate::trace::{Movement, Playback, RepeatState, RunningRepeat, TracePoint};
use crate::transport::TransportInfo;

mod plan;

pub use plan::{Plan, Repeat};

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
/// The parameter index of the chance of a repeat with half or double the grid.
pub const VARIATION: usize = 9;
/// The parameter index of the switch of a triplet grid.
pub const TRIPLET: usize = 10;
/// The parameter index of the switch that repeats until it goes off.
pub const HOLD: usize = 11;
/// The parameter index of the type of the filter of the repeats. 0 is off.
pub const FILTER: usize = 12;
/// The parameter index of the frequency of the filter.
pub const FREQUENCY: usize = 13;
/// The parameter index of the quality of the filter.
pub const QUALITY: usize = 14;

/// The number of parameters.
const COUNT: usize = 15;

/// The interval of each interval step in quarter notes.
const INTERVALS: [f64; 5] = [1.0, 2.0, 4.0, 8.0, 16.0];
/// The grid of each grid step in quarter notes.
const GRIDS: [f64; 5] = [0.125, 0.25, 0.5, 1.0, 2.0];
/// The longest recorded part in seconds. A longer grid (a slow tempo) is cut.
const MAX_SECONDS: f32 = 4.0;
/// The fade at each end of a repeat in seconds.
const FADE_SECONDS: f32 = 0.002;
/// Hold starts at once if the last grid line is at most this many frames ago: the
/// engine reads the automation some frames after its place.
const LATE: f64 = 300.0;
/// The length of the repeats while Hold is on.
const ENDLESS: usize = usize::MAX;

/// The parameters of beat repeat.
pub static PARAMS: [ParamInfo; COUNT] = [
    ParamInfo::stepped("Interval", &["1/4", "1/2", "1 bar", "2 bars", "4 bars"], 2),
    ParamInfo::linear("Offset", 0.0, 15.0, 8.0, Unit::Integer),
    ParamInfo::stepped("Grid", &["1/32", "1/16", "1/8", "1/4", "1/2"], 1),
    ParamInfo::linear("Gate", 1.0, 16.0, 4.0, Unit::Integer),
    ParamInfo::linear("Chance", 0.0, 1.0, 1.0, Unit::Percent),
    ParamInfo::linear("Decay", 0.0, 1.0, 0.0, Unit::Percent),
    ParamInfo::stepped("Mode", &["Mix", "Insert", "Gate"], 0),
    ParamInfo::linear("Volume", -36.0, 6.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Pitch decay", 0.0, 12.0, 0.0, Unit::Semitones),
    ParamInfo::linear("Variation", 0.0, 1.0, 0.0, Unit::Percent),
    ParamInfo::stepped("Triplet", &["Off", "On"], 0),
    ParamInfo::stepped("Hold", &["Off", "On"], 0),
    ParamInfo::stepped(
        "Filter",
        &["Off", "Band-pass", "Low-pass", "High-pass", "Notch"],
        0,
    ),
    ParamInfo::log("Filter freq", 50.0, 18_000.0, 1_000.0, Unit::Hertz),
    ParamInfo::log("Filter Q", 0.5, 8.0, 0.707, Unit::None).snapping(Snap::Q),
];

/// Give the grid of a step in quarter notes.
fn grid_beats(step: f32, triplet: f32) -> f64 {
    let grid = GRIDS[(step as usize).min(GRIDS.len() - 1)];
    if triplet >= 0.5 {
        grid * 2.0 / 3.0
    } else {
        grid
    }
}

/// Give the filter type of a step of [`FILTER`], or `None` for off.
fn filter_kind(step: f32) -> Option<Kind> {
    (step >= 0.5).then(|| Kind::from_step(step - 1.0))
}

/// A random row of numbers from 0 to 1 (xorshift).
#[derive(Debug, Clone)]
struct Random(u32);

impl Random {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32
    }
}

/// A value that stays while its inputs stay.
#[derive(Debug, Clone, Copy, Default)]
struct Kept {
    inputs: (f32, usize),
    value: Option<f32>,
}

impl Kept {
    #[inline]
    fn get(&mut self, inputs: (f32, usize), make: impl FnOnce() -> f32) -> f32 {
        if let Some(value) = self.value.filter(|_| self.inputs == inputs) {
            return value;
        }
        let value = make();
        *self = Self {
            inputs,
            value: Some(value),
        };
        value
    }
}

/// The filter of the repeats.
#[derive(Debug, Clone)]
struct RepeatFilter {
    sides: [LineFilter; 2],
    kind: Kind,
    on: Switch,
    /// Tells if the frequency or the quality changed since the last shape.
    is_stale: bool,
}

impl RepeatFilter {
    fn new(rate: f32) -> Self {
        let kind = Kind::Band;
        let side = LineFilter::new(kind, Shape::new(1_000.0, 1.0, rate), rate);
        Self {
            sides: [side.clone(), side],
            kind,
            on: Switch::new(false, rate),
            is_stale: true,
        }
    }
}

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
    ramps: Ramps<COUNT>,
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
    chance: Random,
    /// The random value of the last interval.
    draw: Option<f32>,
    /// The random row of the variation: the chance keeps its own row.
    variation: Random,
    /// Tells if a repeat that the gate cuts fades out. The old grids have a hard end.
    has_soft_end: bool,
    /// The number of the current grid line while Hold is on.
    held_line: Option<i64>,
    decay: Kept,
    volume: Kept,
    speed: Kept,
    filter: RepeatFilter,
    tap: Tap,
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
            chance: Random(0x2545_F491),
            draw: None,
            variation: Random(0x9E37_79B9),
            has_soft_end: false,
            held_line: None,
            decay: Kept::default(),
            volume: Kept::default(),
            speed: Kept::default(),
            filter: RepeatFilter::new(rate),
            tap: Tap::default(),
        }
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
        if first {
            return;
        }
        let draw = self.chance.next();
        self.draw = Some(draw);
        // Hold keeps its repeats.
        if draw >= self.ramps.get(CHANCE) || self.held_line.is_some() {
            return;
        }
        let frames_per_beat = 1.0 / t.beats_per_frame.max(1e-12);
        let step = self.varied_grid();
        let triplet = self.ramps.get(TRIPLET);
        self.has_soft_end = triplet >= 0.5 || step != self.ramps.get(GRID);
        let gate = f64::from(self.ramps.get(GATE).round()) * 0.25;
        self.start(grid_beats(step, triplet), (gate * frames_per_beat) as usize);
    }

    /// Give the step of the grid of the next repeats: by chance one step shorter or longer.
    fn varied_grid(&mut self) -> f32 {
        let grid = self.ramps.get(GRID);
        let [draw, way] = [self.variation.next(), self.variation.next()];
        if draw >= self.ramps.get(VARIATION) {
            return grid;
        }
        let last = (GRIDS.len() - 1) as f32;
        let is_longer = grid == 0.0 || way >= 0.5 && grid < last;
        if is_longer { grid + 1.0 } else { grid - 1.0 }
    }

    /// Record a part of `grid` quarter notes and repeat it until `gate_frames` frames are over.
    fn start(&mut self, grid: f64, gate_frames: usize) {
        let frames_per_beat = 1.0 / self.transport.beats_per_frame.max(1e-12);
        self.grid_frames = ((grid * frames_per_beat) as usize).clamp(1, self.buffer.len());
        self.gate_frames = gate_frames;
        self.elapsed = 0;
        self.state = State::Recording;
        self.start_filter();
    }

    /// Start or end the repeats of Hold.
    fn check_hold(&mut self) {
        if self.ramps.get(HOLD) < 0.5 {
            if self.held_line.take().is_some() && self.gate_frames == ENDLESS {
                // The repeat of now plays to its end.
                let count = self.elapsed.div_ceil(self.grid_frames).max(1);
                self.gate_frames = count * self.grid_frames;
            }
            return;
        }
        let t = self.transport;
        let grid = grid_beats(self.ramps.get(GRID), self.ramps.get(TRIPLET));
        let place = t.beats / grid;
        let line = place.floor() as i64;
        let last = self.held_line.replace(line);
        if self.state != State::Idle {
            self.gate_frames = ENDLESS;
            return;
        }
        let late = (place - place.floor()) * grid / t.beats_per_frame.max(1e-12);
        if last.map_or(late <= LATE, |last| last != line) {
            self.start(grid, ENDLESS);
        }
    }

    /// Start the filter for new repeats: without the old sound and without a fade.
    fn start_filter(&mut self) {
        let kind = filter_kind(self.ramps.get(FILTER));
        let filter = &mut self.filter;
        filter.on = Switch::new(kind.is_some(), self.rate);
        filter.kind = kind.unwrap_or(filter.kind);
        let shape = filter.sides[0].shape;
        filter.sides = [0, 1].map(|_| LineFilter::new(filter.kind, shape, self.rate));
    }

    /// Filter a frame of the repeats.
    #[inline]
    fn filtered(&mut self, frame: (f32, f32)) -> (f32, f32) {
        let kind = filter_kind(self.ramps.get(FILTER));
        let filter = &mut self.filter;
        if kind.is_none() && filter.on.is_off() {
            return frame;
        }
        filter.on.set(kind.is_some());
        let level = filter.on.next_level();
        filter.kind = kind.unwrap_or(filter.kind);
        if std::mem::take(&mut filter.is_stale) {
            let (hz, quality) = (self.ramps.get(FREQUENCY), self.ramps.get(QUALITY));
            let shape = Shape::new(hz, quality, self.rate);
            filter.sides.iter_mut().for_each(|side| side.shape = shape);
        }
        let mut side = |n: usize, x: f32| {
            filter.sides[n].advance(filter.kind);
            blend(x, filter.sides[n].process(x), level)
        };
        (side(0, frame.0), side(1, frame.1))
    }

    /// Give the repeat frame at the current position, with the fades and the decay.
    fn repeat_frame(&mut self) -> (f32, f32) {
        let position = self.elapsed % self.grid_frames;
        let count = self.elapsed / self.grid_frames;
        let fade = (FADE_SECONDS * self.rate).max(1.0);
        let edge = (position as f32 + 0.5)
            .min((self.grid_frames - position) as f32 - 0.5)
            .max(0.0);
        let mut window = (edge / fade).min(1.0);
        if self.has_soft_end {
            let left = self.gate_frames.saturating_sub(self.elapsed) as f32 - 0.5;
            window = window.min((left / fade).clamp(0.0, 1.0));
        }
        let decay = self.ramps.get(DECAY);
        let decay = (self.decay).get((decay, count), || (1.0 - decay).powi(count as i32));
        let volume = self.ramps.get(VOLUME);
        let volume = self.volume.get((volume, 0), || db_to_gain(volume));
        let gain = window * decay * volume;
        let (l, r) = self.read(position, count);
        (l * gain, r * gain)
    }

    /// Read the recorded part at `position` for repeat number `count`. With a
    /// pitch decay, repeat `count` reads slower by `count` times the decay
    /// (one octave lower is half speed), so it plays the first part of the grid.
    fn read(&mut self, position: usize, count: usize) -> (f32, f32) {
        let semitones = self.ramps.get(PITCH_DECAY) * count as f32;
        if semitones <= 0.0 {
            return self.buffer[position];
        }
        let speed = (self.speed).get((semitones, 0), || (-semitones / 12.0).exp2());
        let at = position as f32 * speed;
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
        let mut is_moved = false;
        self.ramps
            .advance_each(|index, _| is_moved |= matches!(index, FREQUENCY | QUALITY));
        self.filter.is_stale |= is_moved;
        if self.transport.playing {
            self.check_start();
            self.check_hold();
        } else {
            self.state = State::Idle;
            self.interval = i64::MIN;
            self.held_line = None;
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
                let repeat = self.filtered(repeat);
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

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        self.tap.read(frames);
        for frame in frames {
            *frame = self.process(frame.0, frame.1);
        }
    }

    fn set_traced(&mut self, on: bool) {
        self.tap.set(on);
    }

    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        let t = self.transport;
        let interval = INTERVALS[(self.ramps.get(INTERVAL) as usize).min(4)];
        let beats = |frames: usize| (frames as f64 * t.beats_per_frame) as f32;
        let running = (self.state != State::Idle).then(|| RunningRepeat {
            grid: beats(self.grid_frames),
            gate: if self.gate_frames == ENDLESS {
                f32::INFINITY
            } else {
                beats(self.gate_frames)
            },
            elapsed: beats(self.elapsed),
        });
        let playback = if t.playing {
            Playback::Repeat(RepeatState {
                place: t.beats.rem_euclid(interval) as f32,
                draw: self.draw,
                running,
            })
        } else {
            Playback::Input
        };
        let point = self.tap.take(seconds, Movement::NONE)?;
        Some(TracePoint { playback, ..point })
    }

    fn reset(&mut self) {
        self.state = State::Idle;
        self.interval = i64::MIN;
        self.held_line = None;
        self.draw = None;
    }
}

#[cfg(test)]
mod tests;
