//! The pitch of the tuner and its history.

use std::collections::VecDeque;

use sounder_dsp::pitch::PitchFinder;

/// The time between two pitches in seconds.
const STEP_SECONDS: f32 = 0.03;

/// The time of the history in seconds.
pub const HISTORY_SECONDS: f32 = 10.0;

/// The most pitches of the history.
const STEPS: usize = (HISTORY_SECONDS / STEP_SECONDS) as usize;

/// The most pitches for one call: a window that stood still does not catch up.
const AT_ONCE: usize = 2;

/// The pitches of which the display shows the middle one: one wrong pitch does not show.
const MIDDLE_OF: usize = 3;

/// The time in seconds in which the last note stays on the display after its end.
const KEPT_SECONDS: f32 = 2.0;

/// The pitch of a signal over the last seconds.
#[derive(Debug, Clone)]
pub struct Tuner {
    finder: PitchFinder,
    /// The last samples, the oldest one first.
    samples: Vec<f32>,
    /// The samples since the last pitch.
    new: usize,
    history: VecDeque<Option<f32>>,
}

impl Tuner {
    /// Make a tuner for a sample rate in Hz.
    pub fn new(rate: f32) -> Self {
        Self {
            finder: PitchFinder::new(rate),
            samples: Vec::new(),
            new: 0,
            history: VecDeque::with_capacity(STEPS),
        }
    }

    /// Take new frames. The pitch is the one of the mean of both sides.
    pub fn push(&mut self, frames: &[[f32; 2]], rate: f32) {
        if self.finder.rate() != rate {
            *self = Self::new(rate);
        }
        let step = ((STEP_SECONDS * rate) as usize).max(1);
        // Only the last frames count for the pitches of now.
        let most = self.finder.frames() + AT_ONCE * step;
        let frames = &frames[frames.len().saturating_sub(most)..];
        for part in frames.chunks(step) {
            let mono = part.iter().map(|[left, right]| 0.5 * (left + right));
            self.samples.extend(mono);
            let old = self.samples.len().saturating_sub(self.finder.frames());
            self.samples.drain(..old);
            self.new += part.len();
            if self.new >= step {
                self.new -= step;
                if self.history.len() == STEPS {
                    self.history.pop_front();
                }
                self.history.push_back(self.finder.find(&self.samples));
            }
        }
    }

    /// The pitch of now, or the last one if it ended a short time ago. The second value tells if it
    /// still sounds.
    pub fn shown_pitch(&self) -> Option<(f32, bool)> {
        let steps = (KEPT_SECONDS / STEP_SECONDS) as usize;
        (0..steps).find_map(|ago| self.middle_at(ago).map(|hz| (hz, ago == 0)))
    }

    /// Give the middle one of the pitches that end `ago` steps before now, if most of them have one.
    fn middle_at(&self, ago: usize) -> Option<f32> {
        let mut last: Vec<f32> = (self.history.iter().rev().skip(ago).take(MIDDLE_OF))
            .flatten()
            .copied()
            .collect();
        last.sort_by(f32::total_cmp);
        (last.len() * 2 > MIDDLE_OF).then(|| last[last.len() / 2])
    }

    /// Give the pitches from the newest one to the oldest one, with their age in seconds.
    pub fn history(&self) -> impl Iterator<Item = (f32, Option<f32>)> {
        let pitches = self.history.iter().rev().enumerate();
        pitches.map(|(n, pitch)| (n as f32 * STEP_SECONDS, *pitch))
    }

    /// Tell if the display changes with the next frames.
    pub fn moves(&self) -> bool {
        self.history.iter().any(Option::is_some)
    }
}

/// The note of a pitch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tuned {
    /// The nearest note (MIDI note number).
    pub note: u8,
    /// How far the pitch is over the note in cents, from -50 to 50.
    pub cents: f32,
}

impl Tuned {
    /// Give the note of a pitch in Hz if A4 has `reference` Hz.
    pub fn of(hz: f32, reference: f32) -> Self {
        let place = 69.0 + 12.0 * (hz / reference).log2();
        let note = place.round().clamp(0.0, 127.0);
        Self {
            note: note as u8,
            cents: (place - note) * 100.0,
        }
    }
}
