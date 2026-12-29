//! All chips of one synth and their way to the sample rate of the project.

use crate::chip::Chip;
use crate::clock::Clock;
use crate::probe::Probe;
use crate::rate_converter::{MAX_FRAMES, MAX_INPUT, RateConverter};
use crate::tables::Version;

/// The samples of a level glide, at a quarter of the clock: about 4 ms.
const LEVEL_GLIDE: u32 = 1_024;

/// The level from which the output of a chip is limited. Three full voices stay below it.
const LIMIT_FROM: f32 = 1.2;

/// The highest output of a chip. At the default level of the synth this is just below full scale.
const HIGHEST: f32 = 1.99;

/// The left and the right level of a chip.
#[derive(Clone, Copy, Debug)]
struct Levels {
    now: [f32; 2],
    target: [f32; 2],
    /// The samples until the levels are at the target.
    left: u32,
}

impl Levels {
    /// Make levels that stay.
    fn new(levels: [f32; 2]) -> Self {
        Self {
            now: levels,
            target: levels,
            left: 0,
        }
    }

    /// Add the samples with their levels to both sides of the sum.
    fn add(&mut self, samples: &[f32], sum: [&mut [f32]; 2]) {
        let [left, right] = sum;
        let gliding = samples.len().min(self.left as usize);
        for ((x, left), right) in samples[..gliding].iter().zip(&mut *left).zip(&mut *right) {
            for (now, target) in self.now.iter_mut().zip(self.target) {
                *now += (target - *now) / self.left as f32;
            }
            self.left -= 1;
            if self.left == 0 {
                // Without the rounding of the steps.
                self.now = self.target;
            }
            *left += x * self.now[0];
            *right += x * self.now[1];
        }
        let [level_left, level_right] = self.now;
        let sides = left[gliding..].iter_mut().zip(&mut right[gliding..]);
        for (x, (left, right)) in samples[gliding..].iter().zip(sides) {
            *left += x * level_left;
            *right += x * level_right;
        }
    }
}

/// Keep the samples of a chip in the range of [`HIGHEST`].
///
/// Only a high resonance goes above [`LIMIT_FROM`]. The samples below it do not change.
fn limit(samples: &mut [f32]) {
    if samples.iter().all(|x| x.abs() <= LIMIT_FROM) {
        return;
    }
    for x in samples {
        if x.abs() > LIMIT_FROM {
            let room = HIGHEST - LIMIT_FROM;
            let over = (x.abs() - LIMIT_FROM) / room;
            *x = (LIMIT_FROM + room * over / (1.0 + over)).copysign(*x);
        }
    }
}

/// A set of chips with one rate converter for their stereo sum.
pub struct ChipBank {
    chips: Box<[Chip]>,
    levels: Box<[Levels]>,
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
            levels: vec![Levels::new([1.0; 2]); chips].into(),
            converters: [Clock::Pal, Clock::Ntsc]
                .map(|clock| RateConverter::new(clock.sample_rate(), sample_rate)),
            clock: Clock::Pal,
            chip: Box::new([0.0; MAX_INPUT]),
            sum: Box::new([[0.0; MAX_INPUT]; 2]),
        }
    }

    /// Change the clock of all chips. The frequency registers keep their values.
    ///
    /// The other rate converter continues with the last samples, so a sound has no click.
    pub fn set_clock(&mut self, clock: Clock) {
        if clock != self.clock {
            let [pal, ntsc] = &mut self.converters;
            match clock {
                Clock::Pal => pal.take_over(ntsc),
                Clock::Ntsc => ntsc.take_over(pal),
            }
            self.clock = clock;
            for chip in &mut self.chips {
                chip.set_clock(clock);
            }
        }
    }

    /// Stop all sound at once: all chips are new chips of `version`. The clock and the levels stay.
    pub fn reset(&mut self, version: Version) {
        for (seed, chip) in (0..).zip(&mut self.chips) {
            *chip = Chip::with_seed(version, seed);
            chip.set_clock(self.clock);
        }
        for converter in &mut self.converters {
            converter.clear();
        }
    }

    /// Give all chips.
    pub fn chips(&self) -> &[Chip] {
        &self.chips
    }

    /// Give the chip with this index.
    pub fn chip_mut(&mut self, index: usize) -> Option<&mut Chip> {
        self.chips.get_mut(index)
    }

    /// Set the left and the right level of a chip. An index without a chip does nothing.
    pub fn set_levels(&mut self, index: usize, levels: [f32; 2]) {
        if let Some(chip) = self.levels.get_mut(index) {
            *chip = Levels::new(levels);
        }
    }

    /// Move the left and the right level of a chip to `levels` in about 4 ms.
    ///
    /// The same levels again change nothing. An index without a chip does nothing.
    pub fn glide_levels(&mut self, index: usize, levels: [f32; 2]) {
        if let Some(chip) = self.levels.get_mut(index)
            && chip.target != levels
        {
            chip.target = levels;
            chip.left = LEVEL_GLIDE;
        }
    }

    /// Write the next frames. Both sides have the same length.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.render_with(left, right, None);
    }

    /// Write the next frames. The probe reads the chip with the index `watched.0`.
    pub(crate) fn render_with(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        mut watched: Option<(usize, &mut Probe)>,
    ) {
        let sides = left
            .chunks_mut(MAX_FRAMES)
            .zip(right.chunks_mut(MAX_FRAMES));
        for (left, right) in sides {
            let watched = watched.as_mut().map(|(chip, probe)| (*chip, &mut **probe));
            self.render_part(left, right, watched);
        }
    }

    /// Write at most [`MAX_FRAMES`] frames.
    fn render_part(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        mut watched: Option<(usize, &mut Probe)>,
    ) {
        let converter = &mut self.converters[self.clock as usize];
        let count = converter.input_len(left.len());
        let [sum_left, sum_right] = &mut *self.sum;
        let (sum_left, sum_right) = (&mut sum_left[..count], &mut sum_right[..count]);
        let samples = &mut self.chip[..count];
        sum_left.fill(0.0);
        sum_right.fill(0.0);
        let chips = self.chips.iter_mut().zip(&mut self.levels);
        for (index, (chip, levels)) in chips.enumerate() {
            let rests = chip.is_resting() && levels.left == 0;
            let probe = watched.as_mut().filter(|(chip, _)| *chip == index);
            chip.render_with(samples, probe.map(|(_, probe)| &mut **probe));
            if rests {
                continue;
            }
            limit(samples);
            levels.add(samples, [&mut *sum_left, &mut *sum_right]);
        }
        converter.convert([sum_left, sum_right], [left, right]);
    }
}

#[cfg(test)]
mod tests;
