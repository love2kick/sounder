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
//!
//! The volume curve works like the gate, with a line that a person draws. A new curve fades in.
//!
//! The parts: [`curve`] has the rules of the patterns and of a drawn curve, [`reader`] a pattern
//! at a place in the song, [`tape`] the buffer, [`volume`] the volume curve and [`drawing`] the
//! curves for a picture.

use super::drawn_shape::LineKind;
use super::side_lfo::Tap;
use super::{Ramps, mix};
use crate::device::Device;
use crate::param::{ParamInfo, Unit};
use crate::trace::{Movement, Playback, ReadHead, TracePoint};
use crate::transport::TransportInfo;

mod curve;
mod drawing;
mod reader;
pub(super) mod tape;
mod volume;

pub use curve::{CurvePoint, MAX_POINTS, REPEATS};
pub use drawing::{Curves, pattern_points, point_params, points};

use curve::EPS;
use reader::{Bars, Fade, Reader, Setup, drawn_curve};
use tape::Tape;
use volume::Volume;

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
/// The parameter index of the line after point 1. The lines after the other points follow.
pub const FIRST_LINE: usize = FIRST_POINT + 2 * MAX_POINTS;
/// The parameter index of the number of runs of the drawn curve in a pattern.
pub const REPEAT: usize = FIRST_LINE + MAX_POINTS;
/// The parameter index of the switch of the volume curve.
pub const VOLUME_ON: usize = REPEAT + 1;

/// The parameters of a drawn curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurveParams {
    /// The number of points.
    pub count: usize,
    /// The time of point 1. Its value follows, then the other points.
    pub first: usize,
    /// The line after point 1. The other lines follow.
    pub first_line: usize,
    /// How often the curve runs in a pattern.
    pub repeats: usize,
}

impl CurveParams {
    /// Give the parameter of the time of point `n` (from 0).
    pub const fn time(&self, n: usize) -> usize {
        self.first + 2 * n
    }

    /// Give the parameter of the value of point `n` (from 0).
    pub const fn value(&self, n: usize) -> usize {
        self.first + 2 * n + 1
    }

    /// Give the parameter of the line after point `n` (from 0).
    pub const fn line(&self, n: usize) -> usize {
        self.first_line + n
    }

    /// Give the point (from 0) of a parameter of the curve.
    pub fn point_of(&self, index: usize) -> Option<usize> {
        let value = index.checked_sub(self.first).map(|n| n / 2);
        let line = index.checked_sub(self.first_line);
        [value, line]
            .into_iter()
            .flatten()
            .find(|n| *n < MAX_POINTS)
    }
}

/// The parameters of the curve of the pattern "Drawn". A value is how far back the sound is.
pub const TIME_CURVE: CurveParams = CurveParams {
    count: POINT_COUNT,
    first: FIRST_POINT,
    first_line: FIRST_LINE,
    repeats: REPEAT,
};

/// The parameters of the volume curve. A value is a level.
pub const VOLUME_CURVE: CurveParams = CurveParams {
    count: VOLUME_ON + 2,
    first: VOLUME_ON + 3,
    first_line: VOLUME_ON + 3 + 2 * MAX_POINTS,
    repeats: VOLUME_ON + 1,
};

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
/// The number of parameters.
const COUNT: usize = VOLUME_CURVE.first_line + MAX_POINTS;

/// The names of the steps of a repeat.
const REPEAT_NAMES: [&str; 8] = ["x1", "x2", "x3", "x4", "x6", "x8", "x12", "x16"];

const fn point(name: &'static str, default: f32) -> ParamInfo {
    ParamInfo::linear(name, 0.0, 1.0, default, Unit::Percent).in_group("Curve")
}

const fn line(name: &'static str) -> ParamInfo {
    ParamInfo::stepped(name, &LineKind::NAMES, 0).in_group("Curve")
}

const fn level(name: &'static str, default: f32) -> ParamInfo {
    ParamInfo::linear(name, 0.0, 1.0, default, Unit::Percent).in_group("Volume curve")
}

const fn level_line(name: &'static str) -> ParamInfo {
    ParamInfo::stepped(name, &LineKind::NAMES, 0).in_group("Volume curve")
}

/// The parameters of the time shaper. The default curve plays the first half
/// of the pattern two times. The default volume curve goes up in each quarter note of a bar of 4/4.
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
    line("Point 1 line"),
    line("Point 2 line"),
    line("Point 3 line"),
    line("Point 4 line"),
    line("Point 5 line"),
    line("Point 6 line"),
    line("Point 7 line"),
    line("Point 8 line"),
    line("Point 9 line"),
    line("Point 10 line"),
    line("Point 11 line"),
    line("Point 12 line"),
    line("Point 13 line"),
    line("Point 14 line"),
    line("Point 15 line"),
    line("Point 16 line"),
    ParamInfo::stepped("Repeats", &REPEAT_NAMES, 0).in_group("Curve"),
    ParamInfo::stepped("Volume curve", &["Off", "On"], 0).in_group("Volume curve"),
    ParamInfo::stepped("Volume repeats", &REPEAT_NAMES, 3).in_group("Volume curve"),
    ParamInfo::linear("Volume points", 0.0, MAX_POINTS as f32, 3.0, Unit::Integer)
        .in_group("Volume curve"),
    level("Volume point 1 time", 0.0),
    level("Volume point 1 level", 0.0),
    level("Volume point 2 time", 0.5),
    level("Volume point 2 level", 1.0),
    level("Volume point 3 time", 1.0),
    level("Volume point 3 level", 1.0),
    level("Volume point 4 time", 1.0),
    level("Volume point 4 level", 1.0),
    level("Volume point 5 time", 1.0),
    level("Volume point 5 level", 1.0),
    level("Volume point 6 time", 1.0),
    level("Volume point 6 level", 1.0),
    level("Volume point 7 time", 1.0),
    level("Volume point 7 level", 1.0),
    level("Volume point 8 time", 1.0),
    level("Volume point 8 level", 1.0),
    level("Volume point 9 time", 1.0),
    level("Volume point 9 level", 1.0),
    level("Volume point 10 time", 1.0),
    level("Volume point 10 level", 1.0),
    level("Volume point 11 time", 1.0),
    level("Volume point 11 level", 1.0),
    level("Volume point 12 time", 1.0),
    level("Volume point 12 level", 1.0),
    level("Volume point 13 time", 1.0),
    level("Volume point 13 level", 1.0),
    level("Volume point 14 time", 1.0),
    level("Volume point 14 level", 1.0),
    level("Volume point 15 time", 1.0),
    level("Volume point 15 level", 1.0),
    level("Volume point 16 time", 1.0),
    level("Volume point 16 level", 1.0),
    level_line("Volume point 1 line"),
    level_line("Volume point 2 line"),
    level_line("Volume point 3 line"),
    level_line("Volume point 4 line"),
    level_line("Volume point 5 line"),
    level_line("Volume point 6 line"),
    level_line("Volume point 7 line"),
    level_line("Volume point 8 line"),
    level_line("Volume point 9 line"),
    level_line("Volume point 10 line"),
    level_line("Volume point 11 line"),
    level_line("Volume point 12 line"),
    level_line("Volume point 13 line"),
    level_line("Volume point 14 line"),
    level_line("Volume point 15 line"),
    level_line("Volume point 16 line"),
];

/// A larger difference to the expected position is a jump (quarter notes).
const JUMP: f64 = 0.01;

/// A new pattern starts this many frames after its grid line. The engine
/// reads the automation of a track each 32 frames, so a step on the line is
/// always here in time, and an export and the playback change at the same frame.
const CHANGE_DELAY: f64 = 64.0;

/// A change that comes up to this many frames later still belongs to the line:
/// the return tracks and the master read their automation once for each block.
const CHANGE_LATE: f64 = 300.0;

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
    volume: Volume,
    /// Tells if the volume curve changed since the last frame.
    new_volume: bool,
    /// The last difference of the output to the input, for a jump.
    difference: (f32, f32),
    /// Tells that the next frame has a jump in the curve that no fade covers.
    jumped: bool,
    /// The difference that fades out after a jump and its frames that are left.
    rest: ((f32, f32), u32),
    tap: Tap,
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
        let volume = volume_of(&ramps);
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
            volume: Volume::new(volume, rate),
            new_volume: false,
            difference: (0.0, 0.0),
            jumped: false,
            rest: ((0.0, 0.0), 0),
            tap: Tap::default(),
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

/// Give the volume curve of the values, or `None` while it is off.
fn volume_of(ramps: &Ramps<COUNT>) -> Option<curve::DrawnCurve> {
    let is_on = ramps.target(VOLUME_ON) >= 0.5;
    is_on.then(|| drawn_curve(&VOLUME_CURVE, |index| ramps.target(index)))
}

impl Device for TimeShaper {
    fn set_param(&mut self, index: usize, value: f32) {
        let before = self.ramps.target_of(index);
        if !self.ramps.set(index, value) || self.ramps.target_of(index) == before {
            return;
        }
        if index >= VOLUME_ON {
            // Without the curve its points do nothing.
            self.new_volume |= index == VOLUME_ON || self.ramps.target(VOLUME_ON) >= 0.5;
        } else if matches!(index, PATTERN | LENGTH | GATE) || index >= POINT_COUNT {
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
        if std::mem::take(&mut self.new_volume) {
            self.volume.set(volume_of(&self.ramps));
        }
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
            let q = position - self.reader.start;
            let level = self.volume.next(q, self.reader.length);
            wet = (wet.0 * level, wet.1 * level);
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
        let playback = if self.playing {
            let (position, length) = (self.position(), self.reader.length);
            Playback::Read(ReadHead {
                place: self.display_value(),
                back: (self.reader.offset(position) / length) as f32,
            })
        } else {
            Playback::Input
        };
        let point = self.tap.take(seconds, Movement::NONE)?;
        Some(TracePoint { playback, ..point })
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
mod curve_tests;
#[cfg(test)]
mod tests;
