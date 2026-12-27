//! The numbers of a filter delay for the window: the repeats of its lines and their filters.
//! They come from the formulas of the engine, for the target values.

use super::filter::{Kind, Shape};
use super::{
    COUNT, DRY, FEEDBACK, FREQUENCY, LINES, PAN, PARAMS, QUALITY, SYNC, TIME, TYPE, VOLUME,
    delay_frames, param, volume_gain,
};
use crate::effects::FractionalDelay;
use crate::pan::constant_power_pan;

/// The most repeats of a line in a picture.
const MOST: usize = 32;

/// The gain under which a repeat has no place in a picture (-80 dB).
const QUIET: f32 = 1e-4;

/// One repeat of a short sound on one line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Repeat {
    /// The line, from 0.
    pub line: usize,
    /// The number of the repeat, from 1.
    pub number: usize,
    /// The time after the dry sound in seconds.
    pub seconds: f32,
    /// The gain on the left and on the right side against the input of the line, at the
    /// frequency that its filter keeps best.
    pub gains: [f32; 2],
}

/// The values of one line.
#[derive(Debug, Clone, Copy)]
struct Line {
    kind: Kind,
    shape: Shape,
    /// The delay in frames.
    delay: f32,
    /// The gains of the left and of the right side.
    gains: [f32; 2],
    feedback: f32,
    hz: f32,
}

/// The pictures of a filter delay.
#[derive(Debug, Clone, Copy)]
pub struct Response {
    rate: f32,
    lines: [Line; LINES],
    /// The gain of the dry sound.
    pub dry: f32,
}

impl Response {
    /// Make the pictures for the values `params` (a missing value has its default) at a tempo
    /// in quarter notes per minute and a sample rate in Hz.
    pub fn new(params: &[f32], bpm: f64, rate: f32) -> Self {
        let values: [f32; COUNT] = std::array::from_fn(|n| {
            let info = &PARAMS[n];
            info.clamp(params.get(n).copied().unwrap_or(info.default))
        });
        let line = |line: usize| {
            let value = |offset: usize| values[param(line, offset)];
            let volume = volume_gain(value(VOLUME));
            let (left, right) = constant_power_pan(value(PAN));
            Line {
                kind: Kind::from_step(value(TYPE)),
                shape: Shape::new(value(FREQUENCY), value(QUALITY), rate),
                delay: delay_frames(value(SYNC), value(TIME), bpm, rate),
                gains: [volume * left, volume * right],
                feedback: value(FEEDBACK),
                hz: value(FREQUENCY),
            }
        };
        Self {
            rate,
            lines: std::array::from_fn(line),
            dry: values[DRY],
        }
    }

    /// Give the time of a line in seconds.
    pub fn time(&self, line: usize) -> f32 {
        self.lines[line].delay / self.rate
    }

    /// Give the gains of the left and of the right side of a line: its volume and its pan.
    pub fn gains(&self, line: usize) -> [f32; 2] {
        self.lines[line].gains
    }

    /// Give the gain in dB at a frequency in Hz of the repeat after `turns` turns through the
    /// filter of a line, without the feedback, the volume and the pan.
    pub fn db(&self, line: usize, hz: f32, turns: usize) -> f32 {
        let line = &self.lines[line];
        let turn = line.shape.gain(line.kind, hz, self.rate)
            * FractionalDelay::read_gain(line.delay, hz, self.rate);
        let back = line.shape.loop_gain(line.kind);
        20.0 * (turns as f32 * turn.log10() + (turns as f32 - 1.0) * back.log10())
    }

    /// Give the gain of repeat `number` (from 1) of a line without the volume and the pan, at
    /// the frequency that the filter keeps best.
    pub fn level(&self, line: usize, number: usize) -> f32 {
        let line = &self.lines[line];
        // Only the band-pass has its loudest frequency at a place where the line can lose level.
        let read = if line.kind == Kind::Band {
            FractionalDelay::read_gain(line.delay, line.hz, self.rate)
        } else {
            1.0
        };
        let turns = number as i32;
        line.shape.loudest(line.kind) * read.powi(turns) * line.feedback.powi(turns - 1)
    }

    /// Give the repeats of a line in the order of the time, until they are too quiet.
    pub fn repeats(&self, line: usize) -> impl Iterator<Item = Repeat> + '_ {
        (1..=MOST)
            .map(move |number| {
                let level = self.level(line, number);
                Repeat {
                    line,
                    number,
                    seconds: number as f32 * self.time(line),
                    gains: self.lines[line].gains.map(|gain| gain * level),
                }
            })
            .take_while(|repeat| repeat.gains[0].max(repeat.gains[1]) >= QUIET)
    }
}
