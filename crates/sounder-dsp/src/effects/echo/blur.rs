//! The diffusion in the loop: allpass filters that make a cloud from each repeat.
//!
//! The loop reads the line earlier by the length of the filters, so the
//! middle of each repeat stays at its time. A filter with the coefficient 0
//! is a pure delay. Thus the filters fill for this time before they sound:
//! their output is then the sound of the direct read, and the start has no gap.

use super::shape;
use crate::effects::line::{ALLPASSES, GUARD, Line, allpass, silence_after};
use crate::oversample::PART;
use crate::smoothed::{Glide, Switch, approach};

/// The time in seconds in which the coefficient goes from 0 to 1.
const RISE_SECONDS: f32 = 0.02;

/// The diffusion filters of both sides.
#[derive(Debug, Clone)]
pub(super) struct Blur {
    rate: f32,
    lines: [[Line; ALLPASSES]; 2],
    frames: [[usize; ALLPASSES]; 2],
    runs: bool,
    /// Tells if the lines can hold a sound.
    used: bool,
    /// The frames until the filters are full.
    empty: usize,
    fade: Switch,
    coefficient: Glide,
    /// The part of the filtered sound.
    pub(super) level: Glide,
    /// The bits of all frames that went into a filter in this part, and the
    /// frames since the last sound went into one.
    written: u32,
    silent: usize,
}

impl Blur {
    pub(super) fn new(rate: f32) -> Self {
        let frames = shape::blur_frames(rate);
        Self {
            rate,
            lines: frames.map(|side| side.map(Line::new)),
            frames,
            runs: false,
            used: false,
            empty: 0,
            fade: Switch::new(false, rate),
            coefficient: Glide::at(0.0),
            level: Glide::at(0.0),
            written: 0,
            silent: usize::MAX,
        }
    }

    /// Give the frames by which the filters of a side are late.
    pub(super) fn late(&self, side: usize) -> f32 {
        self.frames[side].iter().sum::<usize>() as f32
    }

    /// Tell if the filters need the sound of the loop.
    pub(super) fn runs(&self) -> bool {
        self.runs
    }

    /// Set the values for the end of the next part. `wanted` is the
    /// coefficient, or 0 for no filter.
    pub(super) fn plan(&mut self, wanted: f32) {
        self.level.settle();
        self.coefficient.settle();
        let on = wanted > 0.0;
        if on && !self.runs {
            self.runs = true;
            self.coefficient = Glide::at(0.0);
            // The lines can hold an old sound: it must go out first.
            self.empty = (self.late(0).max(self.late(1)) as usize).next_multiple_of(PART) + PART;
            self.silent = 0;
        }
        if !self.runs {
            return;
        }
        self.empty = self.empty.saturating_sub(PART);
        self.fade.set(on && self.empty == 0);
        self.level.to = self.fade.skip(PART);
        if on && self.empty == 0 {
            let step = PART as f32 / (RISE_SECONDS * self.rate);
            self.coefficient.to = approach(self.coefficient.to, wanted, step);
        }
        if !on && self.level.is_zero() {
            self.stop();
        }
    }

    fn stop(&mut self) {
        self.runs = false;
        self.fade = Switch::new(false, self.rate);
        (self.written, self.silent) = (0, usize::MAX);
    }

    /// Start with the coefficient `wanted` and no sound.
    pub(super) fn start(&mut self, wanted: f32) {
        if wanted > 0.0 {
            self.clear();
        }
        self.runs = wanted > 0.0;
        self.empty = 0;
        self.coefficient = Glide::at(wanted);
        self.fade = Switch::new(self.runs, self.rate);
        self.level = Glide::at(if self.runs { 1.0 } else { 0.0 });
    }

    /// Remove all sound.
    pub(super) fn clear(&mut self) {
        if std::mem::take(&mut self.used) {
            self.lines
                .as_flattened_mut()
                .iter_mut()
                .for_each(Line::clear);
        }
        (self.written, self.silent) = (0, usize::MAX);
    }

    /// Tell if no sound is in the filters.
    pub(super) fn is_clear(&self) -> bool {
        self.silent >= self.frames.as_flattened().iter().max().unwrap_or(&0) + GUARD
    }

    /// Tell if no value moves to the coefficient `wanted`.
    pub(super) fn is_at(&self, wanted: f32) -> bool {
        self.runs == (wanted > 0.0)
            && (!self.runs || self.fade.is_full() && self.coefficient.to == wanted)
    }

    /// Filter the samples of a side in place. They start `start` frames
    /// after the start of the part.
    pub(super) fn process(&mut self, side: usize, start: usize, samples: &mut [f32]) {
        self.used = true;
        let coefficients = self.coefficient.line(start);
        for (line, frames) in self.lines[side].iter_mut().zip(self.frames[side]) {
            self.written |= allpass(line, frames, &coefficients, samples);
        }
    }

    /// Count the silence at the end of each whole part.
    pub(super) fn end_part(&mut self) {
        if self.runs {
            self.silent = silence_after(self.silent, &mut self.written);
        }
    }
}
