//! The numbers of a grain delay for the window: where its repeats are in the time, in the
//! pitch and in the level. They come from the target values.

use super::{
    COUNT, FEEDBACK, FREQUENCY, GRAINS, MIX, PARAMS, PITCH, RANDOM_PITCH, SPRAY, SPREAD, SYNC,
    TIME, delay_seconds, loudness, voices,
};

/// The most repeats of a picture.
const MOST: usize = 24;

/// The gain under which a repeat has no place in a picture (-60 dB).
const QUIET: f32 = 1e-3;

/// One repeat: the field from which its grains take their values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Repeat {
    /// The number of the repeat, from 1.
    pub number: usize,
    /// The first and the last time in seconds after the dry sound at which a grain can start.
    pub seconds: (f32, f32),
    /// The pitch in semitones without its random part. Each turn through the loop shifts it again.
    pub semitones: f32,
    /// The largest random change of the pitch in semitones.
    pub scatter: f32,
    /// The gain against the sound, with the Mix.
    pub gain: f32,
}

/// The pictures of a grain delay.
#[derive(Debug, Clone, Copy)]
pub struct Response {
    values: [f32; COUNT],
    /// The time without the spray in seconds.
    pub time: f32,
}

impl Response {
    /// Make the pictures for the values `params` (a missing value has its default) at a tempo
    /// in quarter notes per minute.
    pub fn new(params: &[f32], bpm: f64) -> Self {
        let values: [f32; COUNT] = std::array::from_fn(|n| {
            let info = &PARAMS[n];
            info.clamp(params.get(n).copied().unwrap_or(info.default))
        });
        Self {
            values,
            time: delay_seconds(values[SYNC], values[TIME], bpm),
        }
    }

    /// The length of a grain in seconds.
    pub fn length(&self) -> f32 {
        1.0 / self.values[FREQUENCY]
    }

    /// The largest pan of a grain, from 0 to 1.
    pub fn spread(&self) -> f32 {
        self.values[SPREAD]
    }

    /// Give the gain of repeat `number` (from 1) with the Mix.
    pub fn gain(&self, number: usize) -> f32 {
        // The windows of two voices add up to 1.
        let sum = voices(self.values[GRAINS]) as f32 / 2.0;
        self.values[MIX] * loudness(sum) * self.values[FEEDBACK].powi(number as i32 - 1)
    }

    /// Give the repeats in the order of the time, until they are too quiet.
    pub fn repeats(&self) -> impl Iterator<Item = Repeat> + '_ {
        (1..=MOST)
            .map(|number| {
                let turns = number as f32;
                Repeat {
                    number,
                    seconds: (turns * self.time, turns * (self.time + self.values[SPRAY])),
                    semitones: turns * self.values[PITCH],
                    scatter: turns * self.values[RANDOM_PITCH],
                    gain: self.gain(number),
                }
            })
            .take_while(|repeat| repeat.gain >= QUIET)
    }
}
