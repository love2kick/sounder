//! A distortion with up to 4 bands. Each band has its own gate, dynamics,
//! feedback, type, drive, filter, level, width, pan and mix.
//!
//! The input goes through a crossover ([`Splits`]). Each band goes through a
//! curve ([`Curve`]) at two or four times the sample rate ([`fourfold`]), a DC blocker, a gain that keeps
//! the level, a filter, and its width, level and pan. A gate, dynamics and a
//! feedback ([`dynamics`]) can work before the curve. All paths have a delay of
//! [`LATENCY`] whole frames: a band without distortion is the band of the
//! input, and the dry signal of each mix has the phase of the bands.
//!
//! Values change in steps of [`PART`] frames with a line between them. A
//! change of a type, of a state or of the number of bands has a fade
//! ([`Switch`]). A device that is at rest does none of this work.

use sounder_core::level::db_to_gain;

use super::crossover::{BandParts, Crossover, MAX_BANDS, MAX_SPLITS, Splits};
use super::tone::DC_CUTOFF;
use super::{Ramps, level_db};
use crate::device::Device;
use crate::oversample::{self, FrameDelay, PART};
use crate::smoothed::{Glide, Switch};
use band::Band;

mod band;
mod chain;
mod curve;
mod dynamics;
mod fourfold;
mod params;
mod response;

pub use curve::{Curve, Kind};
pub use params::*;
pub use response::{Response, Transfer};

/// The latency in frames.
pub const LATENCY: u32 = oversample::LATENCY as u32;

/// The time in seconds in which the shown level falls to about 1/3.
const WATCH_SECONDS: f32 = 0.25;

/// The samples of both channels of a part of a block.
type Stereo = [[f32; PART]; 2];

/// A bit for each parameter that moved.
type Changes = u128;

/// The distortion.
#[derive(Debug, Clone)]
pub struct Distortion {
    rate: f32,
    ramps: Ramps<PARAM_COUNT>,
    splits: Splits,
    crossovers: [Crossover; 2],
    bands: [Band; BANDS],
    /// The number of bands that run.
    running: usize,
    /// The fade of a change of the number of bands, to the delayed input.
    whole: Switch,
    delays: [FrameDelay; 2],
    input: Glide,
    /// The gains of the sum of the bands, of the dry signal, and of the
    /// delayed input during a change of the number of bands.
    wet: Glide,
    dry: Glide,
    bare: Glide,
    /// The band (from 0) that sounds alone.
    solo: Option<usize>,
    /// The band (from 0) whose level the window shows, and its peak after the drive.
    watch: Option<usize>,
    peak: f32,
    /// Tells that each input so far had the same left and right sample: only
    /// the left channel runs.
    mono: bool,
    /// The number of frames of the lines that are done, or `None` if no value moves.
    line: Option<usize>,
    /// Tells if a step or the solo changed, or if a fade runs.
    switching: bool,
}

impl Distortion {
    /// Make a distortion for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let mut device = Self {
            rate,
            ramps: Ramps::new(&PARAMS, params, rate),
            splits: Splits::new([1_000.0; MAX_SPLITS], 1, rate),
            crossovers: [Crossover::default(); 2],
            bands: std::array::from_fn(|n| Band::new(n, rate)),
            running: 0,
            whole: Switch::new(true, rate),
            delays: [FrameDelay::new(); 2],
            input: Glide::at(1.0),
            wet: Glide::at(1.0),
            dry: Glide::at(0.0),
            bare: Glide::at(0.0),
            solo: None,
            watch: None,
            peak: 0.0,
            mono: true,
            line: None,
            switching: false,
        };
        device.start_bands();
        device.plan(0, true);
        device.settle();
        // No sound was there before: the first sound goes into the loops at once.
        (device.bands.iter_mut()).for_each(|band| band.feedback.rest());
        device
    }

    /// Give the number of bands that the parameters want.
    fn wanted_bands(&self) -> usize {
        bands_of_value(self.ramps.get(COUNT))
    }

    /// Start the wanted number of bands from a clear state. Nobody hears them now.
    fn start_bands(&mut self) {
        let before = self.running;
        self.running = self.wanted_bands();
        self.crossovers = [Crossover::default(); 2];
        for band in self.bands.iter_mut().skip(before) {
            band.reset();
        }
    }

    /// Tell if a value changes from frame to frame.
    fn is_moving(&self) -> bool {
        self.switching || !self.ramps.is_idle()
    }

    /// Move all values by the frames of one part and set the lines to them.
    fn start_line(&mut self) {
        let mut changed: Changes = 0;
        for _ in 0..PART {
            if !self.ramps.advance_each(|index, _| changed |= 1 << index) {
                break;
            }
        }
        let same = self.running == self.wanted_bands();
        let mut fresh = false;
        if self.whole.is_off() {
            if !same {
                self.start_bands();
                fresh = true;
            }
            self.whole.set(true);
        } else {
            self.whole.set(same);
        }
        self.plan(changed, fresh);
        self.line = Some(0);
        self.switching = self.whole.is_fading()
            || self.running != self.wanted_bands()
            || (self.bands[..self.running].iter()).any(|band| band.is_fading(&self.ramps));
    }

    /// Set the values for the end of the next part (see [`Band::plan`]).
    fn plan(&mut self, changed: Changes, fresh: bool) {
        let split = (1 << SPLIT | 1 << (SPLIT + 1) | 1 << (SPLIT + 2)) & changed != 0;
        if split || fresh {
            let hz = std::array::from_fn(|n| self.ramps.get(SPLIT + n));
            self.splits = Splits::new(hz, self.running, self.rate);
        }
        for (n, band) in self.bands[..self.running].iter_mut().enumerate() {
            let solo = self.solo.is_some_and(|solo| solo != n);
            band.plan(&self.ramps, (changed, solo, fresh), self.rate);
        }
        let whole = self.whole.skip(PART);
        let mix = self.ramps.get(MIX);
        let output = db_to_gain(self.ramps.get(OUTPUT)) * mix;
        self.input.to = db_to_gain(self.ramps.get(INPUT));
        self.wet.to = output * whole;
        self.dry.to = (1.0 - mix) * whole;
        self.bare.to = (output + 1.0 - mix) * (1.0 - whole);
    }

    /// End the lines of all values.
    fn settle(&mut self) {
        self.line = None;
        for glide in [
            &mut self.input,
            &mut self.wet,
            &mut self.dry,
            &mut self.bare,
        ] {
            glide.settle();
        }
        for band in &mut self.bands[..self.running] {
            band.settle();
        }
    }

    /// Process at most [`PART`] frames, `start` frames after the start of the lines.
    fn process_part(&mut self, start: usize, part: &mut [(f32, f32)]) {
        let frames = part.len();
        if self.mono && part.iter().any(|(left, right)| left != right) {
            // The first stereo input: the right state starts as a copy of the left one.
            self.mono = false;
            self.crossovers[1] = self.crossovers[0];
            self.delays[1] = self.delays[0];
            for band in &mut self.bands {
                band.delays[1] = band.delays[0];
                band.chains[1] = band.chains[0];
                band.feedback.copy_left();
            }
        }
        let used = if self.mono { 1 } else { 2 };
        let mut input: Stereo = [[0.0; PART]; 2];
        for (n, (left, right)) in part.iter().enumerate() {
            input[0][n] = *left;
            input[1][n] = *right;
        }
        let mut split = [[[0.0; PART]; MAX_BANDS]; 2];
        let mut bare: Stereo = [[0.0; PART]; 2];
        for channel in 0..used {
            let input = &mut input[channel][..frames];
            self.input.apply(start, input);
            self.delays[channel].process(input, &mut bare[channel][..frames]);
            self.crossovers[channel].process(&self.splits, input, &mut split[channel]);
        }
        if self.mono {
            bare[1] = bare[0];
        }
        let mut peaks = [0.0; PART];
        if (self.bands[..self.running].iter()).any(|band| band.shaping && band.gate.running) {
            dynamics::peaks(&input[..used], &mut peaks[..frames]);
        }

        let mut wet: Stereo = [[0.0; PART]; 2];
        let mut dry: Stereo = [[0.0; PART]; 2];
        let mixes = !self.dry.is_zero();
        for (n, band) in self.bands[..self.running].iter_mut().enumerate() {
            let input = [split[0][n], split[1][n]];
            let through = mixes.then_some(&mut dry);
            let part = (&input, &peaks, start, frames);
            band.process(part, self.mono, &mut wet, through);
        }
        self.watch(&split, frames, used);
        for channel in 0..2 {
            let out = &mut wet[channel][..frames];
            self.wet.apply(start, out);
            self.dry.add(start, &dry[channel], out);
            self.bare.add(start, &bare[channel], out);
        }
        for (n, frame) in part.iter_mut().enumerate() {
            *frame = (wet[0][n], wet[1][n]);
        }
    }

    /// Follow the peak of the band that the window shows.
    fn watch(&mut self, split: &[BandParts; 2], frames: usize, used: usize) {
        let Some(n) = self.watch.filter(|n| *n < self.running) else {
            return;
        };
        let band = &self.bands[n];
        let peak = if band.shaping && band.is_active() {
            band.peak
        } else {
            let channels = split[..used].iter().flat_map(|bands| &bands[n][..frames]);
            channels.fold(0.0_f32, |peak, x| peak.max(x.abs()))
        };
        let drive = self.bands[n].tone.drive.to;
        let fall = 1.0 - frames as f32 / (WATCH_SECONDS * self.rate);
        self.peak = (peak * drive).max(self.peak * fall);
    }

    /// Start the lines soon: a step or the solo changed.
    fn switch(&mut self) {
        self.switching = true;
    }
}

/// Give the band (from 0) of a number from 1, or `None`.
fn band_number(value: f32) -> Option<usize> {
    (value.max(0.0) as usize)
        .checked_sub(1)
        .filter(|n| *n < BANDS)
}

impl Device for Distortion {
    fn at_rest(&self) -> bool {
        // The filters decay to silence: the engine skips blocks only after
        // silence longer than the latency of the device. The gates and the
        // loops need more time.
        self.bands[..self.running].iter().all(Band::at_rest)
    }

    fn has_echo(&self) -> bool {
        (self.bands[..self.running].iter()).any(|band| band.is_active() && band.feedback.has_echo())
    }

    fn skip_silence(&mut self, frames: usize) -> bool {
        // A mono input runs only the left channel.
        let used = if self.mono { 1 } else { 2 };
        let clear = self.line.is_none()
            && !self.is_moving()
            && self.delays[..used].iter().all(FrameDelay::is_clear)
            && self.crossovers[..used].iter().all(Crossover::is_clear)
            && (self.bands[..self.running].iter()).all(|band| band.is_clear(used));
        if clear {
            self.peak = 0.0;
            for band in &mut self.bands[..self.running] {
                band.idle(frames);
            }
        }
        clear
    }

    /// Change parameter `index`, the band to listen to ([`SOLO`]) or the band
    /// that the window shows ([`WATCH`]).
    fn set_param(&mut self, index: usize, value: f32) {
        match index {
            SOLO => {
                let solo = band_number(value);
                if solo != self.solo {
                    self.solo = solo;
                    self.switch();
                }
            }
            WATCH => {
                self.watch = band_number(value);
                for (n, band) in self.bands.iter_mut().enumerate() {
                    band.watched = self.watch == Some(n);
                }
                self.peak = 0.0;
            }
            _ => {
                let before = self.ramps.target_of(index);
                self.ramps.set(index, value);
                let is_step = PARAMS.get(index).is_some_and(|p| !p.steps.is_empty());
                if is_step && self.ramps.target_of(index) != before {
                    self.switch();
                }
            }
        }
    }

    /// Set all parameters. A new project state ends the solo, if it has no
    /// value for [`SOLO`].
    fn set_params(&mut self, params: &[f32]) {
        for (index, value) in params.iter().enumerate().take(PARAM_COUNT) {
            self.set_param(index, *value);
        }
        self.set_param(SOLO, params.get(SOLO).copied().unwrap_or(0.0));
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut frame = [(left, right)];
        self.process_frames(&mut frame);
        frame[0]
    }

    fn process_block(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (left, right) in left.chunks_mut(PART).zip(right.chunks_mut(PART)) {
            let mut frames = [(0.0, 0.0); PART];
            let frames = &mut frames[..left.len()];
            for ((frame, l), r) in frames.iter_mut().zip(&*left).zip(&*right) {
                *frame = (*l, *r);
            }
            self.process_frames(frames);
            for ((frame, l), r) in frames.iter().zip(left).zip(right) {
                (*l, *r) = *frame;
            }
        }
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        let mut rest = frames;
        while !rest.is_empty() {
            if self.line.is_none() && self.is_moving() {
                self.start_line();
            }
            let start = self.line.unwrap_or(0);
            let count = rest.len().min(PART - start);
            let (part, after) = rest.split_at_mut(count);
            self.process_part(start, part);
            if let Some(line) = &mut self.line {
                *line += count;
                if *line == PART {
                    self.settle();
                }
            }
            rest = after;
        }
    }

    fn display_value(&self) -> f32 {
        self.watch.map_or(f32::NAN, |_| level_db(self.peak))
    }

    fn latency(&self) -> u32 {
        LATENCY
    }

    fn reset(&mut self) {
        self.crossovers = [Crossover::default(); 2];
        self.delays = [FrameDelay::new(); 2];
        for band in &mut self.bands {
            band.reset();
        }
        self.mono = true;
        self.peak = 0.0;
    }
}

#[cfg(test)]
mod tests;
