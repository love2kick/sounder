//! The reader of the time shaper: a pattern at a place in the song.

use super::curve::{CurvePoint, DrawnCurve, EPS, Law, MAX_POINTS, Piece, REPEATS};
use super::tape::Tape;
use super::{CurveParams, DRAWN, GATE, LENGTH, PATTERN, TIME_CURVE};
use crate::effects::drawn_shape::LineKind;
use crate::effects::mix;

/// The gate steps in quarter notes. 0 is off.
const GATES: [f64; 5] = [0.0, 1.0, 0.5, 0.25, 0.125];

/// Give the drawn curve `of` of parameter values.
pub(super) fn drawn_curve(of: &CurveParams, value: impl Fn(usize) -> f32) -> DrawnCurve {
    let count = (value(of.count).round() as usize).min(MAX_POINTS);
    let points = (0..count).map(|n| CurvePoint {
        time: value(of.time(n)),
        value: value(of.value(n)),
        line: LineKind::from_step(value(of.line(n))),
    });
    let repeats = REPEATS[(value(of.repeats) as usize).min(REPEATS.len() - 1)];
    DrawnCurve::new(points, repeats)
}

/// The parameters that change the pattern as a whole.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Setup {
    pub(super) pattern: usize,
    pub(super) bars: f64,
    gate: usize,
    drawn: DrawnCurve,
}

impl Setup {
    pub(super) fn new(value: impl Fn(usize) -> f32) -> Self {
        Self {
            pattern: value(PATTERN) as usize,
            bars: f64::from(value(LENGTH)) + 1.0,
            gate: value(GATE) as usize,
            drawn: drawn_curve(&TIME_CURVE, value),
        }
    }

    /// Give the piece at `q` of a pattern of `length` quarter notes.
    pub(super) fn piece(&self, q: f64, length: f64) -> Piece {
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
            DRAWN => self.drawn.piece(q, length, length),
            _ => Piece::line(0.0, length, 0.0, 0.0),
        }
    }

    /// Give the gate gain at `q`: open for `width` of each step, with fades of
    /// `fade` quarter notes. A step starts at its full level.
    pub(super) fn gate_gain(&self, q: f64, length: f64, width: f64, fade: f64) -> f32 {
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

/// The bar lines at the current position, in quarter notes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Bars {
    /// A bar line: the start of the time signature.
    pub(super) origin: f64,
    pub(super) length: f64,
}

/// A pattern at a place in the song: the current piece and the next one.
#[derive(Debug, Clone, Copy)]
pub(super) struct Reader {
    pub(super) setup: Setup,
    /// The start and the length of the pattern in the song.
    pub(super) start: f64,
    pub(super) length: f64,
    piece: Piece,
    next: Piece,
    /// The pattern start of `next`.
    next_start: f64,
}

impl Reader {
    pub(super) fn new(setup: Setup, position: f64, bars: Bars) -> Self {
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
    pub(super) fn place(&mut self, position: f64, bars: Bars) {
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
    pub(super) fn advance(&mut self, position: f64, bars: Bars) {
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
    pub(super) fn offset(&self, position: f64) -> f64 {
        self.piece.at(position - self.start).0
    }

    /// Give the output at `position` for the current input.
    #[inline]
    pub(super) fn read(&self, tape: &Tape, position: f64, width: f64, fade: Fade) -> (f32, f32) {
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
pub(super) struct Fade {
    pub(super) frames: f64,
    pub(super) beats: f64,
}
