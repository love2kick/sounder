//! Redux: a bit depth reduction and a sample rate reduction (sample and hold).
//!
//! The rate reduction holds one input frame for each period of the new rate,
//! with an optional random jitter of the period. The bit reduction rounds
//! each sample to the steps of the bit depth. The aliasing is the sound of the
//! effect: two high cuts can make it softer, one before the steps and one after
//! them. They are off with the default values.
//!
//! The dither adds noise before the rounding, so a quiet sound fades into noise
//! and not into silence. The noise has a fixed start value: two exports have the
//! same samples. A silent input stays silent, and a mono input stays mono.

use super::cut::{Cut, Stereo, cut_filter};
use super::{Ramps, mix};
use crate::device::Device;
use crate::oversample::PART;
use crate::param::{ParamInfo, Snap, Unit};
use crate::silence::is_silence;

/// The parameter index of the bit depth.
pub const BITS: usize = 0;
/// The parameter index of the new sample rate.
pub const RATE: usize = 1;
/// The parameter index of the jitter of the sample period.
pub const JITTER: usize = 2;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 3;
/// The parameter index of the high cut before the steps.
pub const CUT_BEFORE: usize = 4;
/// The parameter index of the high cut after the steps.
pub const CUT_AFTER: usize = 5;
/// The parameter index of the dither.
pub const DITHER: usize = 6;

/// The number of parameters.
const COUNT: usize = 7;

/// The frequency in Hz that turns a cut off: the end of its range.
pub const CUT_OFF: f32 = 20_000.0;

const OLD: [ParamInfo; 4] = [
    ParamInfo::linear("Bits", 1.0, 16.0, 8.0, Unit::None).snapping(Snap::Ratio),
    ParamInfo::log("Rate", 200.0, 48_000.0, 11_025.0, Unit::Hertz),
    ParamInfo::linear("Jitter", 0.0, 1.0, 0.0, Unit::Percent),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
];

/// The first four parameters: a redux of a patch has only these.
pub static OLD_PARAMS: [ParamInfo; 4] = OLD;

const fn cut(name: &'static str) -> ParamInfo {
    ParamInfo::log(name, 200.0, CUT_OFF, CUT_OFF, Unit::Hertz)
}

/// The parameters of the redux effect. The first four are the ones of
/// [`OLD_PARAMS`]. The defaults of the others do not change the sound.
pub static PARAMS: [ParamInfo; COUNT] = [
    OLD[BITS],
    OLD[RATE],
    OLD[JITTER],
    OLD[MIX],
    cut("High cut before"),
    cut("High cut after"),
    ParamInfo::linear("Dither", 0.0, 1.0, 0.0, Unit::Percent),
];

/// The start values of the random numbers of the jitter and of the dither.
const SEEDS: (u32, u32) = (0x9E37_79B9, 0x6C07_8965);

/// The redux effect.
#[derive(Debug, Clone)]
pub struct Redux {
    rate: f32,
    ramps: Ramps<COUNT>,
    /// The part of the current hold period that has passed.
    phase: f32,
    held: (f32, f32),
    /// The noise of this hold period, from -1 to 1.
    noise: f32,
    /// The number of steps from 0 to a full sample.
    steps: f32,
    /// The seeds of the jitter and of the dither. The jitter has its own one,
    /// so the dither does not move the hold clock.
    seed: u32,
    dither_seed: u32,
    /// The cuts before and after the steps.
    cuts: [Cut; 2],
    /// The number of frames since the last plan of the cuts, or `None` while both are off.
    line: Option<usize>,
}

impl Redux {
    /// Make a redux effect for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        Self {
            rate,
            phase: 1.0,
            held: (0.0, 0.0),
            noise: 0.0,
            steps: steps(ramps.get(BITS)),
            seed: SEEDS.0,
            dither_seed: SEEDS.1,
            cuts: [CUT_BEFORE, CUT_AFTER]
                .map(|index| Cut::new(false, CUT_OFF, ramps.get(index), rate)),
            line: None,
            ramps,
        }
    }

    /// Move the hold clock one frame. A new period holds the input.
    fn hold(&mut self, left: f32, right: f32) {
        if self.phase >= 1.0 {
            self.phase -= 1.0;
            self.held = (left, right);
            let jitter = self.ramps.get(JITTER);
            if jitter > 0.0 {
                self.phase -= jitter * random(&mut self.seed) * 0.5;
            }
            if self.ramps.get(DITHER) > 0.0 && !is_silence(&[self.held]) {
                // Two random numbers give the triangular noise: the level of the error does
                // not follow the sound.
                self.noise = random(&mut self.dither_seed) - random(&mut self.dither_seed);
            } else {
                self.noise = 0.0;
            }
        }
        self.phase += (self.ramps.get(RATE) / self.rate).min(1.0);
    }

    /// Move the values one frame and give the held frame with its steps.
    #[inline]
    fn reduce(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.ramps.advance() {
            self.steps = steps(self.ramps.get(BITS));
        }
        self.hold(left, right);
        let steps = self.steps;
        if self.noise == 0.0 {
            return (quantize(self.held.0, steps), quantize(self.held.1, steps));
        }
        let noise = self.noise * self.ramps.get(DITHER) / steps;
        (
            quantize(self.held.0 + noise, steps),
            quantize(self.held.1 + noise, steps),
        )
    }

    /// Tell if a cut is on or fades out.
    fn has_cuts(&self) -> bool {
        (self.cuts.iter().zip([CUT_BEFORE, CUT_AFTER]))
            .any(|(cut, index)| self.ramps.target(index) != CUT_OFF || !cut.is_idle(CUT_OFF))
    }

    /// Process at most [`PART`] frames with the cuts, `start` frames after their plan.
    fn process_part(&mut self, start: usize, frames: &mut [(f32, f32)]) {
        let count = frames.len();
        let mut sides: Stereo = [[0.0; PART]; 2];
        for (n, (left, right)) in frames.iter().enumerate() {
            (sides[0][n], sides[1][n]) = (*left, *right);
        }
        self.cuts[0].process(start, count, &mut sides);
        let mut amounts = [0.0; PART];
        for (n, amount) in amounts[..count].iter_mut().enumerate() {
            (sides[0][n], sides[1][n]) = self.reduce(sides[0][n], sides[1][n]);
            *amount = self.ramps.get(MIX);
        }
        self.cuts[1].process(start, count, &mut sides);
        for (n, (frame, amount)) in frames.iter_mut().zip(amounts).enumerate() {
            *frame = mix(*frame, (sides[0][n], sides[1][n]), amount);
        }
    }
}

/// Give a random value from 0 to 1 (xorshift).
fn random(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed as f32 / u32::MAX as f32
}

/// Give the number of steps from 0 to a full sample for a bit depth.
fn steps(bits: f32) -> f32 {
    2.0_f32.powf(bits - 1.0)
}

/// Round a sample to steps. 16 bits and more change nearly nothing.
fn quantize(x: f32, steps: f32) -> f32 {
    (x * steps).round() / steps
}

impl Device for Redux {
    fn skip_silence(&mut self, frames: usize) -> bool {
        let silent = self.ramps.is_idle()
            && is_silence(&[self.held])
            && (self.cuts.iter().zip([CUT_BEFORE, CUT_AFTER]))
                .all(|(cut, index)| cut.is_clear() && cut.is_idle(self.ramps.target(index)));
        if silent {
            // The hold clock and its jitter run on.
            for _ in 0..frames {
                self.hold(0.0, 0.0);
            }
            // The next change of a cut starts at the same frame as without the skip.
            self.line = self.line.map(|line| (line + frames) % PART);
        }
        silent
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut frame = [(left, right)];
        self.process_frames(&mut frame);
        frame[0]
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        let mut rest = frames;
        while !rest.is_empty() {
            if self.line.is_none() && !self.has_cuts() {
                for frame in rest {
                    let wet = self.reduce(frame.0, frame.1);
                    *frame = mix(*frame, wet, self.ramps.get(MIX));
                }
                return;
            }
            let start = self.line.unwrap_or(0);
            if start == 0 {
                for (cut, index) in self.cuts.iter_mut().zip([CUT_BEFORE, CUT_AFTER]) {
                    cut.plan(self.ramps.target(index), self.rate);
                }
            }
            let count = rest.len().min(PART - start);
            let (part, after) = rest.split_at_mut(count);
            self.process_part(start, part);
            let end = (start + count) % PART;
            self.line = (end != 0 || self.has_cuts()).then_some(end);
            rest = after;
        }
    }

    fn reset(&mut self) {
        self.phase = 1.0;
        self.held = (0.0, 0.0);
        self.noise = 0.0;
        self.dither_seed = SEEDS.1;
        self.cuts.iter_mut().for_each(Cut::reset);
    }
}

/// The length of [`picture`] in seconds: two periods of its sine.
const PICTURE_SECONDS: f32 = 0.005;

/// The frequency in Hz of the sine of [`picture`].
const PICTURE_HZ: f32 = 400.0;

/// The number of periods that run before the picture starts: the filters are at rest then.
const PICTURE_START: usize = 4;

/// Give the input and the left output of each frame for the window: a full
/// sine through a device with the values `params` (a missing value has its
/// default) at a sample rate in Hz.
pub fn picture(params: &[f32], rate: f32) -> Vec<[f32; 2]> {
    let mut device = Redux::new(rate, params);
    let period = rate / PICTURE_HZ;
    let start = (PICTURE_START as f32 * period).round() as usize;
    let frames = (PICTURE_SECONDS * rate).ceil() as usize;
    let mut sound: Vec<(f32, f32)> = (0..start + frames)
        .map(|n| (std::f32::consts::TAU * (n as f32 - start as f32) / period).sin())
        .map(|x| (x, x))
        .collect();
    let input: Vec<f32> = sound[start..].iter().map(|frame| frame.0).collect();
    device.process_frames(&mut sound);
    (input.iter().zip(&sound[start..]))
        .map(|(input, out)| [*input, out.0])
        .collect()
}

/// Give the gain in dB of a cut of the device at a frequency `hz`. `cut` is the
/// value of [`CUT_BEFORE`] or [`CUT_AFTER`].
pub fn cut_db(cut: f32, hz: f32, rate: f32) -> f32 {
    if cut >= CUT_OFF {
        return 0.0;
    }
    let [low, ..] = cut_filter(cut, rate).powers(hz, rate);
    (10.0 * low.max(1e-20).log10()) as f32
}

#[cfg(test)]
mod tests;
