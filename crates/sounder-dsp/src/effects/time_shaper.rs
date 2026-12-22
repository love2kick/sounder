//! Time shaper: plays the last one or two bars with a position curve.
//!
//! The device writes its input into a buffer. A pattern tells for each moment
//! of a bar (or of two bars) how far back in the song the output reads: 0 is
//! now. Thus a line makes half-time or a reverse, and a step back makes a
//! stutter. The offsets of the factory patterns are in quarter notes, so a
//! slice of 1/16 stays 1/16 in each time signature. The offsets of the drawn
//! curve are parts of the pattern length.
//!
//! The curve follows the song position, not a clock of its own: the output is
//! a function of the position and of the audio since the start of the play or
//! the last jump. Where the curve asks for audio from before that, the device
//! plays its input. The read position is a position in the song: the device
//! notes the song position of the buffer each [`MARK`] frames, so a tempo
//! change inside the buffer does not move the slices.
//!
//! No clicks: before each step of the curve the device fades to the audio in
//! front of the next slice, so the first frame of the slice has its full
//! level. A change of the pattern crossfades. After a jump of the transport
//! the last difference to the input fades out. A gate shapes the volume.

use super::{Ramps, mix};
use crate::device::Device;
use crate::param::{ParamInfo, Unit};
use crate::transport::TransportInfo;

/// The parameter index of the pattern.
pub const PATTERN: usize = 0;
/// The parameter index of the pattern length (0 is 1 bar, 1 is 2 bars).
pub const LENGTH: usize = 1;
/// The parameter index of the grid on which a new pattern starts.
pub const CHANGE: usize = 2;
/// The parameter index of the gate step.
pub const GATE: usize = 3;
/// The parameter index of the open part of each gate step.
pub const GATE_WIDTH: usize = 4;
/// The parameter index of the length of the fades.
pub const SMOOTH: usize = 5;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 6;
/// The parameter index of the number of points of the drawn curve.
pub const POINT_COUNT: usize = 7;
/// The parameter index of the time of point 1. The offset ("back") of the
/// point follows, then the other points.
pub const FIRST_POINT: usize = 8;

/// The highest number of points of the drawn curve.
pub const MAX_POINTS: usize = 16;

/// The names of the patterns.
pub const PATTERNS: [&str; 11] = [
    "Off",
    "Tape stop",
    "Brake",
    "Half-time",
    "Reverse 1/4",
    "Reverse 1/8",
    "Stutter 1/8",
    "Stutter 1/16",
    "Stutter 1/32",
    "Scratch",
    "Drawn",
];

/// The step of the pattern "Drawn".
pub const DRAWN: usize = PATTERNS.len() - 1;

/// The gate steps in quarter notes. 0 is off.
const GATES: [f64; 5] = [0.0, 1.0, 0.5, 0.25, 0.125];

/// The number of parameters.
const COUNT: usize = FIRST_POINT + 2 * MAX_POINTS;

const fn point(name: &'static str, default: f32) -> ParamInfo {
    ParamInfo::linear(name, 0.0, 1.0, default, Unit::Percent).in_group("Curve")
}

/// The parameters of the time shaper. The default curve plays the first half
/// of the pattern two times.
pub static PARAMS: [ParamInfo; COUNT] = [
    ParamInfo::stepped("Pattern", &PATTERNS, 0),
    ParamInfo::stepped("Length", &["1 bar", "2 bars"], 0),
    ParamInfo::stepped("Change", &["Now", "1/16", "1/4", "1 bar"], 1),
    ParamInfo::stepped("Gate", &["Off", "1/4", "1/8", "1/16", "1/32"], 0),
    ParamInfo::linear("Gate width", 0.05, 1.0, 0.5, Unit::Percent),
    ParamInfo::log("Smooth", 0.0005, 0.02, 0.003, Unit::Seconds),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
    ParamInfo::linear("Points", 0.0, MAX_POINTS as f32, 4.0, Unit::Integer).in_group("Curve"),
    point("Point 1 time", 0.0),
    point("Point 1 back", 0.0),
    point("Point 2 time", 0.5),
    point("Point 2 back", 0.0),
    point("Point 3 time", 0.5),
    point("Point 3 back", 0.5),
    point("Point 4 time", 1.0),
    point("Point 4 back", 0.5),
    point("Point 5 time", 1.0),
    point("Point 5 back", 0.0),
    point("Point 6 time", 1.0),
    point("Point 6 back", 0.0),
    point("Point 7 time", 1.0),
    point("Point 7 back", 0.0),
    point("Point 8 time", 1.0),
    point("Point 8 back", 0.0),
    point("Point 9 time", 1.0),
    point("Point 9 back", 0.0),
    point("Point 10 time", 1.0),
    point("Point 10 back", 0.0),
    point("Point 11 time", 1.0),
    point("Point 11 back", 0.0),
    point("Point 12 time", 1.0),
    point("Point 12 back", 0.0),
    point("Point 13 time", 1.0),
    point("Point 13 back", 0.0),
    point("Point 14 time", 1.0),
    point("Point 14 back", 0.0),
    point("Point 15 time", 1.0),
    point("Point 15 back", 0.0),
    point("Point 16 time", 1.0),
    point("Point 16 back", 0.0),
];

/// The longest buffer in quarter notes at the lowest tempo: two bars of 4/4.
/// Longer bars at such a tempo play the input where the buffer ends.
const MAX_BEATS: f64 = 8.0;

/// The frames between two notes of the song position.
const MARK: usize = 64;

/// A position this much before a line counts as on the line (quarter notes).
/// It takes the rounding of the positions, not a frame.
const EPS: f64 = 1e-6;

/// A larger difference to the expected position is a jump (quarter notes).
const JUMP: f64 = 0.01;

/// A new pattern starts this many frames after its grid line. The engine
/// reads the automation of a track each 32 frames, so a step on the line is
/// always here in time, and an export and the playback change at the same frame.
const CHANGE_DELAY: f64 = 64.0;

/// A change that comes up to this many frames later still belongs to the line:
/// the return tracks and the master read their automation once for each block.
const CHANGE_LATE: f64 = 300.0;

/// Under this part of the normal speed the sound fades out: a stopped tape is silent.
const SLOW: f32 = 1.0 / 16.0;

/// The rule of one part of a pattern: the offset for a position `q` in the pattern.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Law {
    /// A line through `offset` at `at` with a slope.
    Line { at: f64, offset: f64, slope: f64 },
    /// The tape slows down from `at` on and stops after `length`.
    Stop { at: f64, length: f64 },
    /// The hand moves the record back and forth, `depth` back, once in each quarter note.
    Scratch { depth: f64 },
}

/// A part of a pattern without a step. All positions are in quarter notes from the pattern start.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Piece {
    start: f64,
    end: f64,
    law: Law,
}

impl Piece {
    fn line(start: f64, end: f64, offset: f64, slope: f64) -> Self {
        Self {
            start,
            end,
            law: Law::Line {
                at: start,
                offset,
                slope,
            },
        }
    }

    /// Give the offset at `q` and its slope (0 is the normal speed, 1 stands
    /// still, 2 plays backwards). A position out of the piece continues its rule.
    fn at(&self, q: f64) -> (f64, f32) {
        let (offset, slope) = match self.law {
            Law::Line { at, offset, slope } => (offset + slope * (q - at), slope),
            Law::Stop { at, length } => {
                let t = (q - at).clamp(0.0, length);
                (t * t / (2.0 * length), t / length)
            }
            Law::Scratch { depth } => {
                let (sin, cos) = (std::f64::consts::TAU * q).sin_cos();
                (
                    0.5 * depth * (1.0 - cos),
                    std::f64::consts::PI * depth * sin,
                )
            }
        };
        // The curve reads only the past.
        if offset > 0.0 {
            (offset, slope as f32)
        } else {
            (0.0, 0.0)
        }
    }
}

/// The parameters that change the pattern as a whole.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Setup {
    pattern: usize,
    bars: f64,
    gate: usize,
    count: usize,
    /// The points of the drawn curve: the time and the offset, in the order of the time.
    points: [[f32; 2]; MAX_POINTS],
}

impl Setup {
    fn new(value: impl Fn(usize) -> f32) -> Self {
        let mut points = [[0.0; 2]; MAX_POINTS];
        let count = (value(POINT_COUNT).round() as usize).min(MAX_POINTS);
        for n in 0..count {
            // Automation can give the points in any order: an insertion sort
            // keeps points at the same time in their order.
            let point = [value(FIRST_POINT + 2 * n), value(FIRST_POINT + 2 * n + 1)];
            let mut slot = n;
            while slot > 0 && points[slot - 1][0] > point[0] {
                points[slot] = points[slot - 1];
                slot -= 1;
            }
            points[slot] = point;
        }
        Self {
            pattern: value(PATTERN) as usize,
            bars: f64::from(value(LENGTH)) + 1.0,
            gate: value(GATE) as usize,
            count,
            points,
        }
    }

    /// Give the piece at `q` of a pattern of `length` quarter notes.
    fn piece(&self, q: f64, length: f64) -> Piece {
        let q = q + EPS;
        let whole = |law| Piece {
            start: 0.0,
            end: length,
            law,
        };
        let reverse = |step: f64| {
            let start = (q / step).floor() * step;
            Piece::line(start, (start + step).min(length), 0.0, 2.0)
        };
        // Each group of four slices plays its first slice four times.
        let stutter = |step: f64| {
            let slice = (q / step).floor();
            let back = slice.rem_euclid(4.0) * step;
            Piece::line(slice * step, ((slice + 1.0) * step).min(length), back, 0.0)
        };
        match self.pattern {
            1 => whole(Law::Stop { at: 0.0, length }),
            2 => {
                let start = 0.75 * length;
                if q < start {
                    Piece::line(0.0, start, 0.0, 0.0)
                } else {
                    Piece {
                        start,
                        end: length,
                        law: Law::Stop {
                            at: start,
                            length: length - start,
                        },
                    }
                }
            }
            3 => Piece::line(0.0, length, 0.0, 0.5),
            4 => reverse(1.0),
            5 => reverse(0.5),
            6 => stutter(0.5),
            7 => stutter(0.25),
            8 => stutter(0.125),
            9 => whole(Law::Scratch { depth: 0.75 }),
            DRAWN => self.drawn(q, length),
            _ => Piece::line(0.0, length, 0.0, 0.0),
        }
    }

    /// Give the piece of the drawn curve at `q`.
    fn drawn(&self, q: f64, length: f64) -> Piece {
        let points = &self.points[..self.count];
        let at = |p: &[f32; 2]| (f64::from(p[0]) * length, f64::from(p[1]) * length);
        let after = points.iter().position(|p| at(p).0 > q);
        let before = after.unwrap_or(points.len()).checked_sub(1);
        match (
            before.map(|n| at(&points[n])),
            after.map(|n| at(&points[n])),
        ) {
            (Some((x0, y0)), Some((x1, y1))) => {
                Piece::line(x0, x1, y0, (y1 - y0) / (x1 - x0).max(EPS))
            }
            (Some((x, y)), None) => Piece::line(x, length, y, 0.0),
            (None, Some((x, y))) => Piece::line(0.0, x, y, 0.0),
            (None, None) => Piece::line(0.0, length, 0.0, 0.0),
        }
    }

    /// Give the gate gain at `q`: open for `width` of each step, with fades of
    /// `fade` quarter notes. A step starts at its full level.
    fn gate_gain(&self, q: f64, length: f64, width: f64, fade: f64) -> f32 {
        let step = GATES[self.gate.min(GATES.len() - 1)];
        if step <= 0.0 || width >= 1.0 {
            return 1.0;
        }
        let start = ((q + EPS) / step).floor() * step;
        let end = (start + step).min(length);
        let close = start + width * step;
        if q < close {
            return 1.0;
        }
        let fade = fade.min(0.5 * (1.0 - width) * step).max(EPS);
        (1.0 - (q - close) / fade)
            .max(1.0 - (end - q) / fade)
            .clamp(0.0, 1.0) as f32
    }
}

/// Give the offset of the curve of `params` at a part `x` (0 to 1) of the
/// pattern, as a part of the pattern length, for a display. The time signature is 4/4.
pub fn offset_at(params: &[f32], x: f32) -> f32 {
    let (setup, length) = display_setup(params);
    let q = f64::from(x) * length;
    (setup.piece(q, length).at(q).0 / length) as f32
}

/// Give the gain of the gate of `params` at a part `x` (0 to 1) of the pattern, for a display.
pub fn gate_at(params: &[f32], x: f32) -> f32 {
    let (setup, length) = display_setup(params);
    let width = PARAMS[GATE_WIDTH].clamp(params.get(GATE_WIDTH).copied().unwrap_or(0.5));
    setup.gate_gain(f64::from(x) * length, length, f64::from(width), 0.0)
}

fn display_setup(params: &[f32]) -> (Setup, f64) {
    let setup = Setup::new(|i| {
        let info = &PARAMS[i];
        info.clamp(params.get(i).copied().unwrap_or(info.default))
    });
    (setup, 4.0 * setup.bars)
}

/// Give the points of the drawn curve of `params`: the time and the offset, 0 to 1.
pub fn points(params: &[f32]) -> Vec<[f32; 2]> {
    let (setup, _) = display_setup(params);
    setup.points[..setup.count].to_vec()
}

/// Give the parameter changes that store `points` (the time and the offset,
/// 0 to 1) as the drawn curve. Points after [`MAX_POINTS`] are lost.
pub fn point_params(points: &[[f32; 2]]) -> Vec<(usize, f32)> {
    let kept = &points[..points.len().min(MAX_POINTS)];
    std::iter::once((POINT_COUNT, kept.len() as f32))
        .chain(kept.iter().enumerate().flat_map(|(n, [time, back])| {
            [
                (FIRST_POINT + 2 * n, *time),
                (FIRST_POINT + 2 * n + 1, *back),
            ]
        }))
        .collect()
}

/// The bar lines at the current position, in quarter notes.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Bars {
    /// A bar line: the start of the time signature.
    origin: f64,
    length: f64,
}

/// A pattern at a place in the song: the current piece and the next one.
#[derive(Debug, Clone, Copy)]
struct Reader {
    setup: Setup,
    /// The start and the length of the pattern in the song.
    start: f64,
    length: f64,
    piece: Piece,
    next: Piece,
    /// The pattern start of `next`.
    next_start: f64,
}

impl Reader {
    fn new(setup: Setup, position: f64, bars: Bars) -> Self {
        let piece = setup.piece(0.0, 1.0);
        let mut reader = Self {
            setup,
            start: 0.0,
            length: 0.0,
            piece,
            next: piece,
            next_start: 0.0,
        };
        reader.place(position, bars);
        reader
    }

    /// Give the pattern start and length around `position`.
    fn window(&self, position: f64, bars: Bars) -> (f64, f64) {
        let bar = ((position + EPS - bars.origin) / bars.length).floor();
        let count = self.setup.bars;
        let first = (bar / count).floor() * count;
        (bars.origin + first * bars.length, count * bars.length)
    }

    /// Find the pattern and the pieces at `position`.
    fn place(&mut self, position: f64, bars: Bars) {
        (self.start, self.length) = self.window(position, bars);
        self.find(position);
    }

    fn find(&mut self, position: f64) {
        self.piece = self.setup.piece(position - self.start, self.length);
        (self.next, self.next_start) = if self.piece.end >= self.length - EPS {
            (self.setup.piece(0.0, self.length), self.start + self.length)
        } else {
            (self.setup.piece(self.piece.end, self.length), self.start)
        };
    }

    /// Move to `position`, which is at or after the last one.
    #[inline]
    fn advance(&mut self, position: f64, bars: Bars) {
        let q = position + EPS - self.start;
        if q >= self.piece.end {
            if q >= self.length {
                self.place(position, bars);
            } else {
                self.find(position);
            }
        }
    }

    /// Give the offset of the curve at `position` in quarter notes.
    fn offset(&self, position: f64) -> f64 {
        self.piece.at(position - self.start).0
    }

    /// Give the output at `position` for the current input.
    #[inline]
    fn read(&self, tape: &Tape, position: f64, width: f64, fade: Fade) -> (f32, f32) {
        let q = position - self.start;
        let mut out = tape.play(self.piece.at(q), fade.frames);
        let beats = fade.beats.min(0.5 * (self.piece.end - self.piece.start));
        let left = self.piece.end - q;
        if left < beats {
            let next = tape.play(self.next.at(position - self.next_start), fade.frames);
            out = mix(out, next, (1.0 - left / beats) as f32);
        }
        let gain = self.setup.gate_gain(q, self.length, width, fade.beats);
        (out.0 * gain, out.1 * gain)
    }
}

/// The length of the fades.
#[derive(Debug, Clone, Copy)]
struct Fade {
    frames: f64,
    beats: f64,
}

/// The input since the start of the play or the last jump, with its song positions.
#[derive(Debug, Clone)]
struct Tape {
    frames: Box<[(f32, f32)]>,
    /// The song position of each frame number that is a multiple of [`MARK`].
    marks: Box<[f64]>,
    /// The number of written frames.
    written: u64,
    /// The song position of the last written frame.
    position: f64,
    beats_per_frame: f64,
    /// The first frame of the current tempo.
    steady_from: u64,
}

impl Tape {
    fn new(rate: f32) -> Self {
        let longest = MAX_BEATS * 60.0 / sounder_core::time::MIN_TEMPO * f64::from(rate);
        let marks = (longest as usize).div_ceil(MARK) + 2;
        Self {
            frames: vec![(0.0, 0.0); marks * MARK].into_boxed_slice(),
            marks: vec![0.0; marks].into_boxed_slice(),
            written: 0,
            position: 0.0,
            beats_per_frame: 1.0,
            steady_from: 0,
        }
    }

    fn clear(&mut self) {
        self.written = 0;
        self.steady_from = 0;
    }

    fn write(&mut self, frame: (f32, f32), position: f64) {
        let number = self.written as usize;
        let slot = number % self.frames.len();
        self.frames[slot] = frame;
        if slot.is_multiple_of(MARK) {
            self.marks[slot / MARK] = position;
        }
        self.position = position;
        self.written += 1;
    }

    /// Give the last written frame.
    fn input(&self) -> (f32, f32) {
        self.frame(self.written as i64 - 1)
    }

    /// Give frame `number`. The time before the first frame is silent.
    #[inline]
    fn frame(&self, number: i64) -> (f32, f32) {
        if number < 0 {
            return (0.0, 0.0);
        }
        let number = number.min(self.written as i64 - 1) as usize;
        self.frames[number % self.frames.len()]
    }

    /// Give the frame number (with a fraction) that is `offset` quarter notes back.
    #[inline]
    fn number_at(&self, offset: f64) -> f64 {
        let last = self.written as f64 - 1.0;
        let guess = last - offset / self.beats_per_frame;
        if guess >= self.steady_from as f64 {
            return guess;
        }
        self.search(guess, self.position - offset)
    }

    /// Find the frame number of the song position `target` over tempo changes, from `guess` on.
    fn search(&self, mut guess: f64, target: f64) -> f64 {
        let last = self.written - 1;
        // The tempo differs little from block to block: a few steps are enough.
        for _ in 0..8 {
            if guess <= 0.0 {
                // Before the first frame the tempo of the first frames counts.
                guess = 0.0;
            }
            let from = (guess as u64).min(last) / MARK as u64 * MARK as u64;
            let mark = |number: u64| self.marks[number as usize % self.frames.len() / MARK];
            let start = mark(from);
            let to = from + MARK as u64;
            let slope = if to <= last {
                (mark(to) - start) / MARK as f64
            } else if from < last {
                (self.position - start) / (last - from) as f64
            } else {
                self.beats_per_frame
            };
            let found = from as f64 + (target - start) / slope.max(1e-12);
            let inside = found >= from as f64 && found <= to as f64;
            if inside || (from == 0 && found < 0.0) {
                return found;
            }
            guess = found.min(last as f64);
        }
        guess
    }

    /// Give the sound at an offset and its slope (see [`Piece::at`]).
    #[inline]
    fn play(&self, (offset, slope): (f64, f32), fade: f64) -> (f32, f32) {
        if offset <= 0.0 {
            return self.input();
        }
        let at = self.number_at(offset);
        // The oldest frame that the interpolation can read.
        let oldest = (self.written as f64 - self.frames.len() as f64 + 2.0).max(0.0);
        let known = if oldest > 0.0 {
            (at - oldest) / fade
        } else {
            1.0 + at / fade
        }
        .clamp(0.0, 1.0) as f32;
        if known <= 0.0 {
            return self.input();
        }
        let gain = ((1.0 - slope).abs() / SLOW).min(1.0);
        let sound = self.between(at);
        let sound = (sound.0 * gain, sound.1 * gain);
        if known >= 1.0 {
            sound
        } else {
            mix(self.input(), sound, known)
        }
    }

    /// Give the sound at a frame number with a fraction (cubic interpolation).
    #[inline]
    fn between(&self, at: f64) -> (f32, f32) {
        let whole = at.floor();
        let t = (at - whole) as f32;
        let n = whole as i64;
        let b = self.frame(n);
        if t < 1e-5 {
            return b;
        }
        let (a, c, d) = (self.frame(n - 1), self.frame(n + 1), self.frame(n + 2));
        let cubic = |a: f32, b: f32, c: f32, d: f32| {
            let c1 = 0.5 * (c - a);
            let c2 = a - 2.5 * b + 2.0 * c - 0.5 * d;
            let c3 = 0.5 * (d - a) + 1.5 * (b - c);
            ((c3 * t + c2) * t + c1) * t + b
        };
        (cubic(a.0, b.0, c.0, d.0), cubic(a.1, b.1, c.1, d.1))
    }
}

/// The time shaper.
#[derive(Debug, Clone)]
pub struct TimeShaper {
    rate: f32,
    ramps: Ramps<COUNT>,
    tape: Tape,
    playing: bool,
    /// The song position at the last [`Device::set_transport`] and the frames since then.
    base: f64,
    since: u64,
    bars: Bars,
    /// The frames that the transport is ahead of the input of the device.
    lead: i64,
    reader: Reader,
    /// The pattern before a change and the frames that are left of its fade.
    old: Option<(Reader, u32)>,
    /// The pattern of the parameters, if it is not the current one yet.
    wanted: Option<Setup>,
    /// The last difference of the output to the input, for a jump.
    difference: (f32, f32),
    /// Tells that the next frame has a jump in the curve that no fade covers.
    jumped: bool,
    /// The difference that fades out after a jump and its frames that are left.
    rest: ((f32, f32), u32),
}

impl TimeShaper {
    /// Make a time shaper for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        let bars = Bars {
            origin: 0.0,
            length: 4.0,
        };
        let setup = Setup::new(|i| ramps.target(i));
        Self {
            rate,
            reader: Reader::new(setup, 0.0, bars),
            ramps,
            tape: Tape::new(rate),
            playing: false,
            base: 0.0,
            since: 0,
            bars,
            lead: 0,
            old: None,
            wanted: None,
            difference: (0.0, 0.0),
            jumped: false,
            rest: ((0.0, 0.0), 0),
        }
    }

    /// The song position of the next frame.
    fn position(&self) -> f64 {
        self.base + self.since as f64 * self.tape.beats_per_frame
    }

    /// Start new at `position`: the tape is empty.
    fn restart(&mut self, position: f64) {
        self.tape.clear();
        self.old = None;
        if let Some(setup) = self.wanted.take() {
            self.reader.setup = setup;
        }
        self.reader.place(position, self.bars);
        self.jumped = true;
    }

    /// Take the pattern of the parameters at its grid line.
    fn take_wanted(&mut self, position: f64, fade: f64) {
        let Some(setup) = self.wanted else {
            return;
        };
        let written = self.tape.written as f64;
        let start = written <= CHANGE_DELAY + CHANGE_LATE;
        if !start {
            let grid = match self.ramps.get(CHANGE) as usize {
                0 => 0.0,
                1 => 0.25,
                2 => 1.0,
                _ => self.bars.length,
            };
            let frames = grid / self.tape.beats_per_frame;
            let after = (position + EPS - self.bars.origin).rem_euclid(grid.max(EPS))
                / self.tape.beats_per_frame;
            let window = CHANGE_DELAY..=CHANGE_DELAY + CHANGE_LATE;
            if frames > 2.0 * window.end() && !window.contains(&after) {
                return;
            }
        }
        if self.old.is_some() {
            return;
        }
        self.wanted = None;
        if setup == self.reader.setup {
            return;
        }
        self.old = Some((self.reader, (fade as u32).max(1)));
        self.reader = Reader::new(setup, position, self.bars);
    }
}

impl Device for TimeShaper {
    fn set_param(&mut self, index: usize, value: f32) {
        let before = self.ramps.target_of(index);
        if !self.ramps.set(index, value) || self.ramps.target_of(index) == before {
            return;
        }
        if matches!(index, PATTERN | LENGTH | GATE) || index >= POINT_COUNT {
            let setup = Setup::new(|i| self.ramps.target(i));
            if self.playing {
                self.wanted = Some(setup);
            } else {
                self.wanted = None;
                self.reader = Reader::new(setup, self.position(), self.bars);
            }
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let mut out = (left, right);
        if self.playing {
            let position = self.position();
            self.since += 1;
            self.tape.write((left, right), position);
            let frames = f64::from(self.ramps.get(SMOOTH) * self.rate).max(1.0);
            let fade = Fade {
                frames,
                beats: frames * self.tape.beats_per_frame,
            };
            self.take_wanted(position, frames);
            let width = f64::from(self.ramps.get(GATE_WIDTH));
            self.reader.advance(position, self.bars);
            let mut wet = self.reader.read(&self.tape, position, width, fade);
            if let Some((old, left)) = &mut self.old {
                old.advance(position, self.bars);
                let before = old.read(&self.tape, position, width, fade);
                let part = (f64::from(*left) / frames).min(1.0) as f32;
                wet = mix(wet, before, part);
                *left -= 1;
                if *left == 0 {
                    self.old = None;
                }
            }
            out = mix(out, wet, self.ramps.get(MIX));
        }
        let length = (self.ramps.get(SMOOTH) * self.rate).max(1.0);
        if std::mem::take(&mut self.jumped) {
            self.rest = (
                (
                    self.difference.0 - (out.0 - left),
                    self.difference.1 - (out.1 - right),
                ),
                length as u32,
            );
        }
        if self.rest.1 > 0 {
            let ((l, r), frames) = self.rest;
            let part = (frames as f32 / length).min(1.0);
            let gain = part * part * (3.0 - 2.0 * part);
            out = (out.0 + l * gain, out.1 + r * gain);
            self.rest.1 -= 1;
        }
        self.difference = (out.0 - left, out.1 - right);
        out
    }

    fn set_transport_lead(&mut self, frames: i64) {
        self.lead = frames;
    }

    fn set_transport(&mut self, transport: &TransportInfo) {
        if !transport.playing {
            self.jumped |= self.playing;
            self.playing = false;
            return;
        }
        let expected = self.position();
        let position = transport.beats + self.lead as f64 * transport.beats_per_frame;
        let bars = Bars {
            origin: transport.bar_origin,
            length: transport.bar_beats(),
        };
        let started = !std::mem::replace(&mut self.playing, true);
        if transport.beats_per_frame != self.tape.beats_per_frame {
            self.tape.beats_per_frame = transport.beats_per_frame.max(1e-12);
            self.tape.steady_from = self.tape.written;
        }
        self.base = position;
        self.since = 0;
        let bars_moved = bars != self.bars && bars.origin <= position + EPS;
        if started || (position - expected).abs() > JUMP {
            self.bars = bars;
            self.restart(position);
        } else if bars_moved {
            // A new time signature: the pattern goes on from the new bar lines.
            let old_bars = std::mem::replace(&mut self.bars, bars);
            for reader in
                std::iter::once(&mut self.reader).chain(self.old.as_mut().map(|(reader, _)| reader))
            {
                // A change on the end of a pattern is no jump: the next bar starts as always.
                reader.advance(position, old_bars);
                let before = reader.offset(position);
                reader.place(position, bars);
                self.jumped |= (reader.offset(position) - before).abs() > EPS;
            }
        }
    }

    /// The place in the pattern from 0 to 1 while the song plays, for the display.
    fn display_value(&self) -> f32 {
        if !self.playing {
            return f32::NAN;
        }
        ((self.position() - self.reader.start) / self.reader.length).clamp(0.0, 1.0) as f32
    }

    fn reset(&mut self) {
        self.playing = false;
        self.tape.clear();
        self.old = None;
        self.difference = (0.0, 0.0);
        self.jumped = false;
        self.rest = ((0.0, 0.0), 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;
    /// The frames of a quarter note at 120 BPM.
    const BEAT: usize = 24_000;

    fn shaper(changes: &[(usize, f32)]) -> TimeShaper {
        let mut params = defaults(&PARAMS);
        params[SMOOTH] = 0.001;
        for (index, value) in changes {
            params[*index] = *value;
        }
        TimeShaper::new(RATE, &params)
    }

    fn pattern(name: &str) -> (usize, f32) {
        let step = PATTERNS.iter().position(|p| *p == name).unwrap();
        (PATTERN, step as f32)
    }

    fn at(beats: f64, tempo: f64) -> TransportInfo {
        TransportInfo {
            playing: true,
            tempo,
            beats,
            beats_per_frame: tempo / 60.0 / f64::from(RATE),
            ..TransportInfo::default()
        }
    }

    /// Run the device from the song start at 120 BPM in blocks of `block` frames.
    fn run(device: &mut TimeShaper, input: &[f32], block: usize) -> Vec<f32> {
        let mut out = Vec::with_capacity(input.len());
        for (n, part) in input.chunks(block).enumerate() {
            device.set_transport(&at((n * block) as f64 / BEAT as f64, 120.0));
            out.extend(part.iter().map(|x| device.process(*x, -*x).0));
        }
        out
    }

    /// An input where each frame has its own number: the output tells the read position.
    fn numbers(frames: usize) -> Vec<f32> {
        (0..frames).map(|n| n as f32).collect()
    }

    fn sine(hz: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|n| 0.5 * (std::f32::consts::TAU * hz * n as f32 / RATE).sin())
            .collect()
    }

    /// The largest step between two samples.
    fn largest_step(signal: &[f32]) -> f32 {
        signal
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max)
    }

    #[test]
    fn off_gives_the_input() {
        let mut device = shaper(&[]);
        let input = numbers(5 * BEAT);
        assert_eq!(run(&mut device, &input, 256), input);
        // A stopped transport: the input passes in each pattern.
        let mut device = shaper(&[pattern("Stutter 1/16")]);
        assert!((0..1_000).all(|n| device.process(n as f32, 1.0) == (n as f32, 1.0)));
        assert!(device.display_value().is_nan());
    }

    #[test]
    fn stutter_repeats_a_click_train_at_exact_frames() {
        let mut device = shaper(&[pattern("Stutter 1/16")]);
        // One click on each 1/16, each with its own level.
        let slice = BEAT / 4;
        let mut input = vec![0.0; 8 * BEAT];
        for n in 0..32 {
            input[n * slice] = (n + 1) as f32;
        }
        let out = run(&mut device, &input, 256);
        for (n, x) in out.iter().enumerate() {
            let expected = if n % slice == 0 {
                // Each quarter note plays its first click four times.
                (n / BEAT * 4 + 1) as f32
            } else {
                0.0
            };
            // The fade in front of a slice reads the audio before the first click.
            assert!((x - expected).abs() < 1e-6, "{n}: {x} {expected}");
        }
    }

    #[test]
    fn patterns_read_at_their_positions() {
        let input = numbers(8 * BEAT);
        let beat = BEAT as f32;
        let mut half = shaper(&[pattern("Half-time")]);
        let out = run(&mut half, &input, 200);
        for n in [10_000, 50_000, 90_000, 4 * BEAT + 10_000] {
            let bar = (n / (4 * BEAT) * 4 * BEAT) as f32;
            assert!(
                (out[n] - (bar + (n as f32 - bar) / 2.0)).abs() < 0.02,
                "{n}"
            );
        }
        let mut reverse = shaper(&[pattern("Reverse 1/4")]);
        let out = run(&mut reverse, &input, 200);
        // The first quarter note has no past: the input plays.
        assert_eq!(out[60..BEAT - 60], input[60..BEAT - 60]);
        // Then each quarter note plays the one before it backwards.
        for n in [100, 12_000, 23_000] {
            assert!((out[BEAT + n] - (beat - n as f32)).abs() < 0.02, "{n}");
            assert!((out[5 * BEAT + n] - (5.0 * beat - n as f32)).abs() < 0.05);
        }
        let mut stop = shaper(&[pattern("Tape stop"), (LENGTH, 1.0)]);
        let out = run(&mut stop, &input, 200);
        // Two bars: after one bar the tape has half the speed and is a quarter of a bar late.
        assert!(
            (out[4 * BEAT] - 3.0 * beat).abs() < 0.05,
            "{}",
            out[4 * BEAT]
        );
        // The brake plays the first three quarters as they are.
        let mut brake = shaper(&[pattern("Brake")]);
        let out = run(&mut brake, &input, 200);
        assert_eq!(out[..3 * BEAT - 60], input[..3 * BEAT - 60]);
        assert!(out[3 * BEAT + 12_000] < input[3 * BEAT + 9_100]);
        // The scratch is back at the song position on each quarter note.
        let mut scratch = shaper(&[pattern("Scratch")]);
        let out = run(&mut scratch, &input, 200);
        assert!((out[2 * BEAT] - 2.0 * beat).abs() < 0.1);
        assert!((out[2 * BEAT + 12_000] - (2.5 - 0.75) * beat).abs() < 0.1);
    }

    #[test]
    fn a_drawn_curve_reads_its_points_in_any_order() {
        // The default curve plays the first half of the bar two times.
        let mut device = shaper(&[pattern("Drawn")]);
        let input = numbers(8 * BEAT);
        let out = run(&mut device, &input, 256);
        assert_eq!(out[BEAT], input[BEAT]);
        assert_eq!(out[2 * BEAT], input[0]);
        assert_eq!(out[3 * BEAT + 100], input[BEAT + 100]);
        assert_eq!(out[6 * BEAT], input[4 * BEAT]);
        let drawn = [[0.0, 0.0], [0.5, 0.0], [0.5, 0.25], [1.0, 0.5]];
        let mut params = defaults(&PARAMS);
        for (index, value) in point_params(&drawn) {
            params[index] = value;
        }
        assert_eq!(points(&params), drawn);
        // The same points, given from the last to the first.
        for (n, p) in [drawn[3], drawn[0], drawn[1], drawn[2]].iter().enumerate() {
            params[FIRST_POINT + 2 * n] = p[0];
            params[FIRST_POINT + 2 * n + 1] = p[1];
        }
        assert_eq!(points(&params), drawn);
        params[PATTERN] = DRAWN as f32;
        assert_eq!(offset_at(&params, 0.25), 0.0);
        assert!((offset_at(&params, 0.75) - 0.375).abs() < 1e-5);
        assert_eq!(point_params(&[[0.0; 2]; 20]).len(), 1 + 2 * MAX_POINTS);
    }

    #[test]
    fn slices_stay_on_the_grid_over_tempo_changes() {
        // The tempo changes in each block of 256 frames: 90 to about 200 BPM.
        let mut device = shaper(&[pattern("Stutter 1/16")]);
        let (mut beats, mut positions) = (0.0, Vec::new());
        let mut out = Vec::new();
        for block in 0..700 {
            let info = at(beats, 90.0 + f64::from(block) * 0.16);
            device.set_transport(&info);
            for n in 0..256 {
                positions.push(beats + f64::from(n) * info.beats_per_frame);
                let number = (out.len()) as f32;
                out.push(device.process(number, 0.0).0);
            }
            beats += 256.0 * info.beats_per_frame;
        }
        let mut checked = 0;
        for (n, position) in positions.iter().enumerate().skip(1) {
            // The place in the slice, away from the fades.
            let place = position.rem_euclid(0.25);
            if !(0.0..0.2).contains(&place) || n % 97 != 0 {
                continue;
            }
            let target = position.floor() + place;
            let after = positions.partition_point(|p| *p <= target);
            let (a, b) = (positions[after - 1], positions[after]);
            let expected = (after - 1) as f64 + (target - a) / (b - a);
            assert!(
                (f64::from(out[n]) - expected).abs() < 0.6,
                "{n}: {} {expected}",
                out[n]
            );
            checked += 1;
        }
        assert!(checked > 1_000);
    }

    #[test]
    fn a_new_time_signature_moves_the_bar_lines() {
        // One bar of 4/4, then 3/4 from quarter note 4 on.
        let mut device = shaper(&[pattern("Half-time")]);
        let mut out = Vec::new();
        for block in 0..11 * BEAT / 250 {
            let beats = (block * 250) as f64 / BEAT as f64;
            let mut info = at(beats, 120.0);
            if beats >= 4.0 {
                (info.numerator, info.bar_origin) = (3, 4.0);
            }
            device.set_transport(&info);
            for n in 0..250 {
                out.push(device.process((block * 250 + n) as f32, 0.0).0);
            }
        }
        for bar in [4, 7, 10] {
            let n = bar * BEAT + 1;
            assert!((out[n] - n as f32).abs() < 1.0, "bar at {bar}: {}", out[n]);
        }
        let expected = (4 * BEAT + BEAT) as f32;
        assert!((out[6 * BEAT] - expected).abs() < 0.05, "{}", out[6 * BEAT]);
    }

    #[test]
    fn the_block_size_does_not_change_the_output() {
        let input = sine(330.0, 9 * BEAT);
        for (step, name) in PATTERNS.iter().enumerate() {
            let changes = [(PATTERN, step as f32), (GATE, 3.0)];
            let a = run(&mut shaper(&changes), &input, 256);
            let b = run(&mut shaper(&changes), &input, 441);
            let difference = a
                .iter()
                .zip(&b)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max);
            assert!(difference < 1e-5, "{}: {difference}", name);
        }
    }

    #[test]
    fn steps_of_the_curve_and_new_patterns_do_not_click() {
        // A sine of 107 Hz with a level of 0.5 moves at most 0.007 for each
        // frame. The patterns play up to 3.4 times faster, and the fades of
        // 3 ms add up to 0.01. A cut without a fade gives steps up to 1.
        let input = sine(107.0, 8 * BEAT);
        for (step, name) in PATTERNS.iter().enumerate() {
            let mut device = shaper(&[(PATTERN, step as f32), (SMOOTH, 0.003)]);
            let out = run(&mut device, &input, 256);
            assert!(
                largest_step(&out) < 0.035,
                "{}: {}",
                name,
                largest_step(&out)
            );
        }
        // A new pattern, length or curve every 7000 frames.
        for change in [0.0, 1.0] {
            let mut device = shaper(&[(SMOOTH, 0.003), (CHANGE, change)]);
            let mut out = Vec::new();
            for (n, part) in input.chunks(250).enumerate() {
                device.set_transport(&at((n * 250) as f64 / BEAT as f64, 120.0));
                if n % 28 == 0 {
                    device.set_param(PATTERN, (n / 28 * 7 % PATTERNS.len()) as f32);
                    device.set_param(LENGTH, (n / 28 % 2) as f32);
                    device.set_param(FIRST_POINT + 5, (n % 9) as f32 / 9.0);
                }
                out.extend(part.iter().map(|x| device.process(*x, *x).0));
            }
            assert!(largest_step(&out) < 0.035, "{}", largest_step(&out));
        }
    }

    #[test]
    fn a_change_waits_for_its_grid_line() {
        // The parameter changes 10 frames after the bar line (the automation
        // read) and in the middle of a 1/16.
        let first_difference = |frame: usize| {
            let input = numbers(8 * BEAT);
            let mut device = shaper(&[]);
            let mut out = Vec::new();
            for (n, x) in input.iter().enumerate() {
                if n % 250 == 0 {
                    device.set_transport(&at(n as f64 / BEAT as f64, 120.0));
                }
                if n == frame {
                    device.set_param(PATTERN, 4.0);
                }
                out.push(device.process(*x, 0.0).0);
            }
            (0..out.len()).find(|n| out[*n] != input[*n]).unwrap()
        };
        let line = first_difference(4 * BEAT);
        assert!((4 * BEAT + 60..4 * BEAT + 70).contains(&line), "{line}");
        // The same frame for each delay of the automation read.
        assert_eq!(first_difference(4 * BEAT + 10), line);
        assert_eq!(first_difference(4 * BEAT + 31), line);
        let later = first_difference(4 * BEAT + 3_000);
        assert!(
            (4 * BEAT + 6_060..4 * BEAT + 6_070).contains(&later),
            "{later}"
        );
    }

    #[test]
    fn a_jump_is_clean_and_starts_new() {
        let input = sine(107.0, 6 * BEAT);
        let changes = [pattern("Half-time"), (SMOOTH, 0.003)];
        let mut device = shaper(&changes);
        let before = run(&mut device, &input[..3 * BEAT + 17], 256);
        // A loop back to the song start. The input goes on without a step.
        let mut fresh = shaper(&changes);
        let mut out = before.clone();
        let mut expected = Vec::new();
        for (n, part) in input[3 * BEAT + 17..].chunks(256).enumerate() {
            let info = at((n * 256) as f64 / BEAT as f64, 120.0);
            device.set_transport(&info);
            fresh.set_transport(&info);
            out.extend(part.iter().map(|x| device.process(*x, *x).0));
            expected.extend(part.iter().map(|x| fresh.process(*x, *x).0));
        }
        assert!(largest_step(&out) < 0.035, "{}", largest_step(&out));
        // After the fade nothing of the audio before the jump is left.
        assert_eq!(out[before.len() + 200..], expected[200..]);
        // A stop fades to the input.
        device.set_transport(&TransportInfo::default());
        let last = *out.last().unwrap();
        assert!((device.process(0.0, 0.0).0 - last).abs() < 0.5);
        for _ in 0..200 {
            device.process(0.0, 0.0);
        }
        assert_eq!(device.process(0.25, 0.5), (0.25, 0.5));
    }

    #[test]
    fn the_lead_moves_the_grid_to_the_audio() {
        // A device before this one delays the audio by 100 frames.
        let mut device = shaper(&[pattern("Stutter 1/16")]);
        device.set_transport_lead(-100);
        let mut input = vec![0.0; 4 * BEAT];
        input[BEAT + 100] = 1.0;
        let out = run(&mut device, &input, 256);
        let clicks: Vec<usize> = (0..out.len()).filter(|n| out[*n].abs() > 0.5).collect();
        let slice = BEAT / 4;
        let first = BEAT + 100;
        assert_eq!(
            clicks,
            [first, first + slice, first + 2 * slice, first + 3 * slice]
        );
    }

    #[test]
    fn the_gate_opens_at_full_level() {
        let mut device = shaper(&[(GATE, 3.0), (GATE_WIDTH, 0.5)]);
        let out = run(&mut device, &vec![1.0; 2 * BEAT], 256);
        let slice = BEAT / 4;
        for n in 0..8 {
            assert_eq!(out[n * slice], 1.0);
            assert_eq!(out[n * slice + slice / 2 - 2], 1.0);
            assert_eq!(out[n * slice + slice * 3 / 4], 0.0);
        }
        assert!(largest_step(&out) < 0.025);
        let mut params = defaults(&PARAMS);
        params[GATE] = 3.0;
        assert_eq!((gate_at(&params, 0.01), gate_at(&params, 0.05)), (1.0, 0.0));
        // A full width is no gate.
        params[GATE_WIDTH] = 1.0;
        assert_eq!(gate_at(&params, 0.05), 1.0);
    }

    #[test]
    fn a_stopped_tape_is_silent() {
        // A constant input: the stopped tape must not hold its level.
        let mut device = shaper(&[pattern("Tape stop")]);
        let out = run(&mut device, &vec![1.0; 4 * BEAT], 256);
        assert_eq!(out[BEAT], 1.0);
        assert!(out[4 * BEAT - 100] < 0.05);
    }

    #[test]
    fn bars_longer_than_the_buffer_play_the_input() {
        // 20 BPM and bars of 32/4: the buffer has 24 s, the pattern needs more.
        let mut device = shaper(&[pattern("Drawn"), (FIRST_POINT + 1, 1.0), (POINT_COUNT, 1.0)]);
        let mut last = (0.0, 0.0);
        for block in 0..40_u32 {
            let mut info = at(f64::from(block) * 256.0 * 20.0 / 60.0 / 48_000.0, 20.0);
            info.numerator = 32;
            device.set_transport(&info);
            for _ in 0..256 {
                last = device.process(0.5, 0.25);
                assert_eq!(last, (0.5, 0.25));
            }
        }
        assert_eq!(last, (0.5, 0.25));
    }
}
