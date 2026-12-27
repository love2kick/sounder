//! The repeats of a beat repeat for a picture: their places, their levels and their pitches.

use sounder_core::level::db_to_gain;

use super::{
    DECAY, FILTER, FREQUENCY, GATE, GRID, INTERVAL, INTERVALS, OFFSET, PARAMS, PITCH_DECAY,
    QUALITY, TRIPLET, VOLUME, filter_kind, grid_beats,
};
use crate::effects::filter_delay::filter::Shape;

/// The sample rate of the response of the filter in Hz.
const RATE: f32 = 48_000.0;

/// A repeat on a picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Repeat {
    /// The number: 0 is the recorded part, which plays as it is.
    pub number: usize,
    /// The start and the end after the start of the recorded part in quarter notes.
    pub beats: (f32, f32),
    /// The gain.
    pub gain: f32,
    /// The change of the pitch in semitones: 0 or less.
    pub semitones: f32,
}

/// The repeats that parameter values give. All times are in quarter notes.
#[derive(Debug, Clone, Copy)]
pub struct Plan {
    /// The time from one start to the next one.
    pub interval: f32,
    /// The place of the start in the interval.
    pub start: f32,
    /// The length of the recorded part.
    pub grid: f32,
    /// The time from the start to the end of the last repeat.
    pub gate: f32,
    decay: f32,
    volume: f32,
    pitch_decay: f32,
    filter: Option<(super::Kind, Shape)>,
}

impl Plan {
    /// Take the repeats of parameter values.
    pub fn new(params: &[f32]) -> Self {
        let value = |index: usize| {
            let info = &PARAMS[index];
            info.clamp(params.get(index).copied().unwrap_or(info.default))
        };
        let interval = INTERVALS[value(INTERVAL) as usize];
        let kind = filter_kind(value(FILTER));
        Self {
            interval: interval as f32,
            start: (f64::from(value(OFFSET).round()) * 0.25).rem_euclid(interval) as f32,
            grid: grid_beats(value(GRID), value(TRIPLET)) as f32,
            gate: value(GATE).round() * 0.25,
            decay: value(DECAY),
            volume: db_to_gain(value(VOLUME)),
            pitch_decay: value(PITCH_DECAY),
            filter: kind.map(|kind| (kind, Shape::new(value(FREQUENCY), value(QUALITY), RATE))),
        }
    }

    /// Give the gain of a repeat (from 1).
    pub fn gain(&self, number: usize) -> f32 {
        self.volume * (1.0 - self.decay).powi(number as i32)
    }

    /// Give the recorded part and its repeats from the start to `gate`, at most `most` of them.
    pub fn repeats(&self, most: usize) -> impl Iterator<Item = Repeat> + '_ {
        let count = ((self.gate / self.grid - 1e-3).ceil().max(1.0) as usize).min(most);
        (0..count).map(|number| {
            let from = number as f32 * self.grid;
            let end = from + self.grid;
            Repeat {
                number,
                // The recorded part plays to its end, also after the gate.
                beats: (from, if number > 0 { end.min(self.gate) } else { end }),
                gain: if number > 0 { self.gain(number) } else { 1.0 },
                semitones: -self.pitch_decay * number as f32,
            }
        })
    }

    /// Give the gain of the filter in dB at a frequency in Hz, or `None` while it is off.
    pub fn filter_db(&self, hz: f32) -> Option<f32> {
        let (kind, shape) = self.filter?;
        Some(20.0 * shape.gain(kind, hz, RATE).log10())
    }
}
