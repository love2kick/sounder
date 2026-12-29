//! A filter delay: three delay lines, each with a filter in its loop.
//!
//! Line 1 takes the left input, line 2 the mono sum and line 3 the right
//! input. Each line has its own time (free or synced to the tempo), filter
//! (type, frequency and quality), feedback, pan and volume. The filter is in the feedback
//! loop, so each echo is a bit narrower than the one before. "Dry" sets the level
//! of the input in the output.
//!
//! A change of a time is a short pitch glide, and a new type of a filter fades in, so
//! neither clicks. [`Response`] has the repeats and the filters for the pictures.

use sounder_core::level::db_to_gain;

use super::{FractionalDelay, Ramps, flush_tiny, level_db, sync_seconds};
use crate::device::Device;
use crate::effects::echo::SYNC_STEPS;
use crate::pan::constant_power_pan;
use crate::param::{ParamInfo, Snap, Unit};
use crate::smoothed::SmoothedValue;
use crate::trace::{BandLevel, TracePoint};
use filter::{Kind, LineFilter, Shape};

pub(super) mod filter;
mod response;

pub use response::{Repeat, Response};

/// The number of lines.
pub const LINES: usize = 3;

/// The number of parameters of each line from before the types of the filter.
pub const LINE_PARAMS: usize = 6;
/// The offset of the sync step in the parameters of a line.
pub const SYNC: usize = 0;
/// The offset of the free time in the parameters of a line.
pub const TIME: usize = 1;
/// The offset of the filter frequency in the parameters of a line.
pub const FREQUENCY: usize = 2;
/// The offset of the feedback in the parameters of a line.
pub const FEEDBACK: usize = 3;
/// The offset of the pan in the parameters of a line.
pub const PAN: usize = 4;
/// The offset of the volume in the parameters of a line.
pub const VOLUME: usize = 5;
/// The offset of the type of the filter: only for [`param`].
pub const TYPE: usize = 6;
/// The offset of the quality of the filter: only for [`param`].
pub const QUALITY: usize = 7;
/// The parameter index of the dry level.
pub const DRY: usize = LINES * LINE_PARAMS;

/// The number of parameters.
const COUNT: usize = DRY + 1 + 2 * LINES;

/// Give the parameter index of a line (from 0) for an offset from [`SYNC`] to [`QUALITY`].
pub const fn param(line: usize, offset: usize) -> usize {
    if offset < LINE_PARAMS {
        line * LINE_PARAMS + offset
    } else {
        DRY + 1 + 2 * line + offset - LINE_PARAMS
    }
}

/// Give the line and the offset of a parameter index, or `None` for the dry level.
pub const fn line_of(index: usize) -> Option<(usize, usize)> {
    if index < DRY {
        Some((index / LINE_PARAMS, index % LINE_PARAMS))
    } else if index > DRY && index < COUNT {
        let place = index - DRY - 1;
        Some((place / 2, LINE_PARAMS + place % 2))
    } else {
        None
    }
}

/// The longest delay in seconds.
const MAX_SECONDS: f32 = 4.0;
/// The glide of a time change in seconds.
const TIME_GLIDE_SECONDS: f32 = 0.1;
/// The quality of all filters before project version 46: the damping 0.7.
const OLD_QUALITY: f32 = 1.0 / 0.7;

/// Make the old parameters of one line.
const fn line(
    names: [&'static str; LINE_PARAMS],
    sync: u8,
    frequency: f32,
    pan: f32,
    volume: f32,
) -> [ParamInfo; LINE_PARAMS] {
    [
        ParamInfo::stepped(names[0], SYNC_STEPS, sync),
        ParamInfo::log(names[1], 0.01, MAX_SECONDS, 0.3, Unit::Seconds),
        ParamInfo::log(names[2], 50.0, 18_000.0, frequency, Unit::Hertz),
        ParamInfo::linear(names[3], 0.0, 0.95, 0.4, Unit::Percent),
        ParamInfo::linear(names[4], -1.0, 1.0, pan, Unit::Percent),
        ParamInfo::linear(names[5], -60.0, 0.0, volume, Unit::Decibels),
    ]
}

/// Make the parameter of the type of a filter.
const fn kind(name: &'static str) -> ParamInfo {
    ParamInfo::stepped(name, Kind::NAMES, 0)
}

/// Make the parameter of the quality of a filter.
const fn quality(name: &'static str) -> ParamInfo {
    ParamInfo::log(name, 0.5, 8.0, OLD_QUALITY, Unit::None).snapping(Snap::Q)
}

const LINE_1: [ParamInfo; LINE_PARAMS] = line(
    [
        "Line 1 sync",
        "Line 1 time",
        "Line 1 freq",
        "Line 1 feedback",
        "Line 1 pan",
        "Line 1 volume",
    ],
    2,
    500.0,
    -1.0,
    -6.0,
);
const LINE_2: [ParamInfo; LINE_PARAMS] = line(
    [
        "Line 2 sync",
        "Line 2 time",
        "Line 2 freq",
        "Line 2 feedback",
        "Line 2 pan",
        "Line 2 volume",
    ],
    4,
    1_500.0,
    0.0,
    -60.0,
);
const LINE_3: [ParamInfo; LINE_PARAMS] = line(
    [
        "Line 3 sync",
        "Line 3 time",
        "Line 3 freq",
        "Line 3 feedback",
        "Line 3 pan",
        "Line 3 volume",
    ],
    3,
    4_000.0,
    1.0,
    -6.0,
);

/// The parameters of the filter delay: three lines of [`LINE_PARAMS`], the dry level, and
/// since project version 46 the type and the quality of each filter (see [`param`]).
pub static PARAMS: [ParamInfo; COUNT] = [
    LINE_1[0],
    LINE_1[1],
    LINE_1[2],
    LINE_1[3],
    LINE_1[4],
    LINE_1[5],
    LINE_2[0],
    LINE_2[1],
    LINE_2[2],
    LINE_2[3],
    LINE_2[4],
    LINE_2[5],
    LINE_3[0],
    LINE_3[1],
    LINE_3[2],
    LINE_3[3],
    LINE_3[4],
    LINE_3[5],
    ParamInfo::linear("Dry", 0.0, 1.0, 1.0, Unit::Percent),
    kind("Line 1 type"),
    quality("Line 1 Q"),
    kind("Line 2 type"),
    quality("Line 2 Q"),
    kind("Line 3 type"),
    quality("Line 3 Q"),
];

/// Give the gain of a line volume in dB. The lowest volume turns the line off.
fn volume_gain(db: f32) -> f32 {
    if db <= PARAMS[VOLUME].min {
        0.0
    } else {
        db_to_gain(db)
    }
}

/// Give the longest delay in frames.
fn longest(rate: f32) -> usize {
    (MAX_SECONDS * rate) as usize + 2
}

/// Give the delay in frames for a sync step, a free time and the tempo.
fn delay_frames(sync: f32, time: f32, bpm: f64, rate: f32) -> f32 {
    let seconds = sync_seconds(sync, bpm).unwrap_or(time);
    (seconds * rate).clamp(1.0, longest(rate) as f32)
}

/// One delay line with its filter.
#[derive(Debug, Clone)]
struct Line {
    buffer: FractionalDelay,
    filter: LineFilter,
    delay: SmoothedValue,
    /// The gain of the volume.
    volume: f32,
    /// The gains of the pan.
    pan: (f32, f32),
}

/// The filter delay.
#[derive(Debug, Clone)]
pub struct FilterDelay {
    rate: f32,
    ramps: Ramps<COUNT>,
    bpm: f64,
    lines: [Line; LINES],
    /// The peak of each line since the last trace, while a panel shows them.
    shown: Option<[f32; LINES]>,
}

impl FilterDelay {
    /// Make a filter delay for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let glide = SmoothedValue::ramp_samples_for(TIME_GLIDE_SECONDS, rate);
        let ramps = Ramps::new(&PARAMS, params, rate);
        let bpm = 120.0;
        let line = |line: usize| {
            let value = |offset: usize| ramps.get(param(line, offset));
            let shape = Shape::new(value(FREQUENCY), value(QUALITY), rate);
            Line {
                buffer: FractionalDelay::new(longest(rate) + 2),
                filter: LineFilter::new(Kind::from_step(value(TYPE)), shape, rate),
                delay: SmoothedValue::new(delay_frames(value(SYNC), value(TIME), bpm, rate), glide),
                volume: volume_gain(value(VOLUME)),
                pan: constant_power_pan(value(PAN)),
            }
        };
        Self {
            rate,
            bpm,
            lines: std::array::from_fn(line),
            shown: None,
            ramps,
        }
    }

    /// Start the glide of line `line` to its time.
    fn glide_to_time(&mut self, line: usize) {
        let target = |offset: usize| self.ramps.target(param(line, offset));
        let frames = delay_frames(target(SYNC), target(TIME), self.bpm, self.rate);
        self.lines[line].delay.set_target(frames);
    }

    /// Calculate the parts of the lines that need the parameters of the bits `moved`.
    fn follow(&mut self, mut moved: u32) {
        while moved != 0 {
            let index = moved.trailing_zeros() as usize;
            moved &= moved - 1;
            let Some((number, offset)) = line_of(index) else {
                continue;
            };
            let value = |offset: usize| self.ramps.get(param(number, offset));
            let line = &mut self.lines[number];
            match offset {
                VOLUME => line.volume = volume_gain(value(VOLUME)),
                PAN => line.pan = constant_power_pan(value(PAN)),
                FREQUENCY | QUALITY => {
                    line.filter.shape = Shape::new(value(FREQUENCY), value(QUALITY), self.rate);
                }
                _ => {}
            }
        }
    }
}

impl Device for FilterDelay {
    fn set_param(&mut self, index: usize, value: f32) {
        if self.ramps.set(index, value)
            && let Some((line, SYNC | TIME)) = line_of(index)
        {
            self.glide_to_time(line);
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut moved = 0;
        self.ramps.advance_each(|index, _| moved |= 1_u32 << index);
        self.follow(moved);
        let inputs = [left, 0.5 * (left + right), right];
        let dry = self.ramps.get(DRY);
        let mut out = (left * dry, right * dry);
        for (index, input) in inputs.into_iter().enumerate() {
            let feedback = self.ramps.get(param(index, FEEDBACK));
            let kind = Kind::from_step(self.ramps.get(param(index, TYPE)));
            let line = &mut self.lines[index];
            let feedback = feedback * line.filter.advance(kind);
            let echo = line.buffer.read(line.delay.next_value()).0;
            let filtered = line.filter.process(input + feedback * echo);
            line.buffer.write(flush_tiny(filtered), 0.0);
            let echo = echo * line.volume;
            out.0 += echo * line.pan.0;
            out.1 += echo * line.pan.1;
            if let Some(peaks) = &mut self.shown {
                peaks[index] = peaks[index].max(echo.abs());
            }
        }
        out
    }

    fn set_tempo(&mut self, bpm: f64) {
        if bpm > 0.0 && bpm != self.bpm {
            self.bpm = bpm;
            for line in 0..LINES {
                self.glide_to_time(line);
            }
        }
    }

    fn set_traced(&mut self, on: bool) {
        self.shown = on.then_some([0.0; LINES]);
    }

    /// Give the level of each line as a band.
    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        let peaks = std::mem::take(self.shown.as_mut()?);
        let bands = peaks.map(|peak| BandLevel {
            level: level_db(peak),
            change: 0.0,
        });
        Some(TracePoint {
            seconds,
            level: bands[0].level.max(bands[1].level).max(bands[2].level),
            bands,
            ..TracePoint::SILENCE
        })
    }

    fn reset(&mut self) {
        for line in &mut self.lines {
            line.buffer.clear();
            line.filter.reset();
        }
    }
}

#[cfg(test)]
mod tests;
