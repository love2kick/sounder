//! All chips of one synth and their way to the sample rate of the project.

use crate::chip::Chip;
use crate::clock::Clock;
use crate::rate_converter::{MAX_FRAMES, MAX_INPUT, RateConverter};
use crate::tables::Version;

/// A set of chips with one rate converter for their stereo sum.
pub struct ChipBank {
    chips: Box<[Chip]>,
    /// The left and the right level of each chip.
    levels: Box<[[f32; 2]]>,
    /// The rate converter of each clock, PAL first.
    converters: [RateConverter; 2],
    clock: Clock,
    /// The samples of one chip.
    chip: Box<[f32; MAX_INPUT]>,
    /// The sum of the chips, left and right.
    sum: Box<[[f32; MAX_INPUT]; 2]>,
}

impl ChipBank {
    /// Make `chips` silent chips with the level 1 for an output of `sample_rate` Hz.
    ///
    /// This allocates memory and calculates tables. All other functions are safe on the audio
    /// thread.
    pub fn new(chips: usize, version: Version, sample_rate: f64) -> Self {
        Self {
            chips: (0..chips as u32)
                .map(|seed| Chip::with_seed(version, seed))
                .collect(),
            levels: vec![[1.0; 2]; chips].into(),
            converters: [Clock::Pal, Clock::Ntsc]
                .map(|clock| RateConverter::new(clock.sample_rate(), sample_rate)),
            clock: Clock::Pal,
            chip: Box::new([0.0; MAX_INPUT]),
            sum: Box::new([[0.0; MAX_INPUT]; 2]),
        }
    }

    /// Change the clock of all chips. The frequency registers keep their values.
    ///
    /// The other rate converter starts without the last 0.5 ms of the sound.
    pub fn set_clock(&mut self, clock: Clock) {
        if clock != self.clock {
            self.clock = clock;
            self.converters[clock as usize].clear();
            for chip in &mut self.chips {
                chip.set_clock(clock);
            }
        }
    }

    /// Give the chip with this index.
    pub fn chip_mut(&mut self, index: usize) -> Option<&mut Chip> {
        self.chips.get_mut(index)
    }

    /// Set the left and the right level of a chip. An index without a chip does nothing.
    pub fn set_levels(&mut self, index: usize, levels: [f32; 2]) {
        if let Some(chip) = self.levels.get_mut(index) {
            *chip = levels;
        }
    }

    /// Write the next frames. Both sides have the same length.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let sides = left
            .chunks_mut(MAX_FRAMES)
            .zip(right.chunks_mut(MAX_FRAMES));
        for (left, right) in sides {
            self.render_part(left, right);
        }
    }

    /// Write at most [`MAX_FRAMES`] frames.
    fn render_part(&mut self, left: &mut [f32], right: &mut [f32]) {
        let converter = &mut self.converters[self.clock as usize];
        let count = converter.input_len(left.len());
        let [sum_left, sum_right] = &mut *self.sum;
        let (sum_left, sum_right) = (&mut sum_left[..count], &mut sum_right[..count]);
        let samples = &mut self.chip[..count];
        sum_left.fill(0.0);
        sum_right.fill(0.0);
        for (chip, [level_left, level_right]) in self.chips.iter_mut().zip(&self.levels) {
            chip.render(samples);
            for ((x, left), right) in samples.iter().zip(&mut *sum_left).zip(&mut *sum_right) {
                *left += x * level_left;
                *right += x * level_right;
            }
        }
        converter.convert([sum_left, sum_right], [left, right]);
    }
}

#[cfg(test)]
mod tests;
