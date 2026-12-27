//! The buffer of the time shaper: the input since the start of the play or the last jump,
//! with its song positions.

use crate::effects::mix;

/// The longest buffer in quarter notes at the lowest tempo: two bars of 4/4.
/// Longer bars at such a tempo play the input where the buffer ends.
const MAX_BEATS: f64 = 8.0;

/// The frames between two notes of the song position.
const MARK: usize = 64;

/// Under this part of the normal speed the sound fades out: a stopped tape is silent.
const SLOW: f32 = 1.0 / 16.0;

/// The input since the start of the play or the last jump, with its song positions.
#[derive(Debug, Clone)]
pub(in crate::effects) struct Tape {
    frames: Box<[(f32, f32)]>,
    /// The song position of each frame number that is a multiple of [`MARK`].
    marks: Box<[f64]>,
    /// The number of written frames.
    pub(in crate::effects) written: u64,
    /// The song position of the last written frame.
    position: f64,
    pub(in crate::effects) beats_per_frame: f64,
    /// The first frame of the current tempo.
    pub(in crate::effects) steady_from: u64,
}

impl Tape {
    pub(in crate::effects) fn new(rate: f32) -> Self {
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

    pub(in crate::effects) fn clear(&mut self) {
        self.written = 0;
        self.steady_from = 0;
    }

    pub(in crate::effects) fn write(&mut self, frame: (f32, f32), position: f64) {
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
    pub(in crate::effects) fn input(&self) -> (f32, f32) {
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

    /// Give the sound at an offset and its slope (see [`super::curve::Piece::at`]).
    #[inline]
    pub(in crate::effects) fn play(&self, (offset, slope): (f64, f32), fade: f64) -> (f32, f32) {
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
