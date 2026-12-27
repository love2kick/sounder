//! One side of the comb filter: the comb of the synths with its line, a smooth
//! pitch, and the knowledge if a sound is in the line.

use crate::filter::{Comb, CombCoefficients, comb_line_length, near};
use crate::silence::is_silent;

/// The time in which the pitch goes 63 % of the way to a new value, in seconds.
/// The length of the line moves, so a step would be a click.
const GLIDE_SECONDS: f32 = 0.002;

/// The level under which nobody hears the line (-120 dBFS).
const FAINT: f32 = 1e-6;

/// The comb filter of one side.
#[derive(Debug, Clone)]
pub(super) struct CombSide {
    comb: Comb,
    line: Box<[f32]>,
    now: CombCoefficients,
    to: CombCoefficients,
    /// The part of the way to the new values for each frame.
    part: f32,
    /// The frames since the last sound went into the line, and since the last
    /// sound that a person can hear.
    silent: usize,
    faint: usize,
}

impl CombSide {
    /// Make a comb for a sample rate in Hz. It allocates.
    pub(super) fn new(rate: f32) -> Self {
        Self {
            comb: Comb::default(),
            line: vec![0.0; comb_line_length(rate)].into_boxed_slice(),
            now: CombCoefficients::default(),
            to: CombCoefficients::default(),
            part: 1.0 - (-1.0 / (GLIDE_SECONDS * rate)).exp(),
            silent: usize::MAX,
            faint: usize::MAX,
        }
    }

    /// Go to new coefficients. `is_start` sets them at once.
    pub(super) fn aim(&mut self, to: CombCoefficients, is_start: bool) {
        self.to = to;
        if is_start {
            self.now = to;
        }
    }

    #[inline]
    pub(super) fn process(&mut self, input: f32) -> f32 {
        if self.now != self.to {
            self.now = near(self.now, self.to, self.part);
        }
        let out = self.comb.process_with(input, &mut self.line, &self.now);
        let count = |frames: usize, is_quiet: bool| {
            if is_quiet {
                frames.saturating_add(1)
            } else {
                0
            }
        };
        self.silent = count(self.silent, is_silent(out));
        self.faint = count(self.faint, out.abs() <= FAINT);
        out
    }

    /// Tell if the line holds only silence and the pitch does not move.
    pub(super) fn is_clear(&self) -> bool {
        self.silent >= self.line.len() && self.now == self.to
    }

    /// Tell if the line holds a sound that a person can hear.
    pub(super) fn has_sound(&self) -> bool {
        self.faint < self.line.len()
    }

    /// Fill the line with silence.
    pub(super) fn clear(&mut self) {
        if self.silent < self.line.len() {
            self.line.fill(0.0);
        }
        self.comb = Comb::default();
        (self.silent, self.faint) = (usize::MAX, usize::MAX);
    }
}
