//! The time shaper before project version 48.

use crate::device::Device;
use crate::effects::time_shaper::{
    CHANGE, FIRST_POINT, GATE, GATE_WIDTH, LENGTH, MAX_POINTS, MIX, PATTERN, POINT_COUNT, SMOOTH,
    tape::Tape,
};
use crate::effects::{Ramps, mix, time_shaper};
use crate::param::ParamInfo;
use crate::transport::TransportInfo;

const DRAWN: usize = 10;
const GATES: [f64; 5] = [0.0, 1.0, 0.5, 0.25, 0.125];
/// The number of the old parameters.
pub(super) const COUNT: usize = FIRST_POINT + 2 * MAX_POINTS;
const EPS: f64 = 1e-6;
const JUMP: f64 = 0.01;
const CHANGE_DELAY: f64 = 64.0;
const CHANGE_LATE: f64 = 300.0;

/// The old parameters: the first ones of the new device.
static PARAMS: std::sync::LazyLock<[ParamInfo; COUNT]> =
    std::sync::LazyLock::new(|| std::array::from_fn(|n| time_shaper::PARAMS[n]));

#[derive(Debug, Clone, Copy, PartialEq)]
enum Law {
    Line { at: f64, offset: f64, slope: f64 },
    Stop { at: f64, length: f64 },
    Scratch { depth: f64 },
}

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
        if offset > 0.0 {
            (offset, slope as f32)
        } else {
            (0.0, 0.0)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Setup {
    pattern: usize,
    bars: f64,
    gate: usize,
    count: usize,
    points: [[f32; 2]; MAX_POINTS],
}

impl Setup {
    fn new(value: impl Fn(usize) -> f32) -> Self {
        let mut points = [[0.0; 2]; MAX_POINTS];
        let count = (value(POINT_COUNT).round() as usize).min(MAX_POINTS);
        for n in 0..count {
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

#[derive(Debug, Clone, Copy, PartialEq)]
struct Bars {
    origin: f64,
    length: f64,
}

#[derive(Debug, Clone, Copy)]
struct Reader {
    setup: Setup,
    start: f64,
    length: f64,
    piece: Piece,
    next: Piece,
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

    fn window(&self, position: f64, bars: Bars) -> (f64, f64) {
        let bar = ((position + EPS - bars.origin) / bars.length).floor();
        let count = self.setup.bars;
        let first = (bar / count).floor() * count;
        (bars.origin + first * bars.length, count * bars.length)
    }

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

    fn offset(&self, position: f64) -> f64 {
        self.piece.at(position - self.start).0
    }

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

#[derive(Debug, Clone, Copy)]
struct Fade {
    frames: f64,
    beats: f64,
}

#[derive(Debug, Clone)]
pub(super) struct OldTimeShaper {
    rate: f32,
    ramps: Ramps<COUNT>,
    tape: Tape,
    playing: bool,
    base: f64,
    since: u64,
    bars: Bars,
    lead: i64,
    reader: Reader,
    old: Option<(Reader, u32)>,
    wanted: Option<Setup>,
    difference: (f32, f32),
    jumped: bool,
    rest: ((f32, f32), u32),
}

impl OldTimeShaper {
    pub(super) fn new(rate: f32, params: &[f32]) -> Self {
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

    fn position(&self) -> f64 {
        self.base + self.since as f64 * self.tape.beats_per_frame
    }

    fn restart(&mut self, position: f64) {
        self.tape.clear();
        self.old = None;
        if let Some(setup) = self.wanted.take() {
            self.reader.setup = setup;
        }
        self.reader.place(position, self.bars);
        self.jumped = true;
    }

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

impl Device for OldTimeShaper {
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
            let old_bars = std::mem::replace(&mut self.bars, bars);
            for reader in
                std::iter::once(&mut self.reader).chain(self.old.as_mut().map(|(reader, _)| reader))
            {
                reader.advance(position, old_bars);
                let before = reader.offset(position);
                reader.place(position, bars);
                self.jumped |= (reader.offset(position) - before).abs() > EPS;
            }
        }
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
