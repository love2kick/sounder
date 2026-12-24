//! The numbers of a delay for the window: its repeats and the filter of its
//! loop. They come from the times, the filters, the curve and the windows that
//! the engine uses, for the target values.

use super::shape::{self, Drive};
use super::{
    CHARACTER, COUNT, DIFFUSION, DRIVE, FEEDBACK, FREEZE, HIGH_CUT, LOW_CUT, MIX, MODULATION,
    PARAMS, PING_PONG, REVERSE, WIDTH,
};
use crate::effects::{OnePole, line};

/// The peak of the sound that the levels of the repeats are for (-12 dB).
const PEAK: f32 = 0.25;

/// The most repeats of a picture.
const MOST: usize = 32;

/// The gain under which a repeat has no place in a picture (-80 dB).
const QUIET: f32 = 1e-4;

/// The lowest and the highest frequency of a picture in Hz.
const HZ: (f32, f32) = (20.0, 20_000.0);

/// One repeat of a short sound on both sides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Repeat {
    /// The number of the repeat of its side, from 1. With Ping-pong both sides count together.
    pub number: usize,
    /// The time after the dry sound in seconds. In reverse it is the start of the window.
    pub seconds: f32,
    /// The gain against the sound on the left and on the right side, with the Mix.
    pub gains: [f32; 2],
    /// The frequencies in Hz where the repeat is 3 dB quieter than in its middle.
    pub band: (f32, f32),
    /// The standard deviation in seconds of the cloud that the diffusion makes.
    pub spread: f32,
}

/// The pictures of a delay: the repeats over the time and the filter of the loop.
#[derive(Debug, Clone)]
pub struct Response {
    rate: f32,
    values: [f32; COUNT],
    /// The time of each side in frames.
    times: [f32; 2],
    /// The coefficients of the low cut and of the high cut.
    cuts: (f32, f32),
    drive: Drive,
}

impl Response {
    /// Make the pictures for the values `params` (a missing value has its
    /// default) at a tempo in quarter notes per minute and a sample rate in Hz.
    pub fn new(params: &[f32], bpm: f64, rate: f32) -> Self {
        let values: [f32; COUNT] = std::array::from_fn(|n| {
            let info = &PARAMS[n];
            info.clamp(params.get(n).copied().unwrap_or(info.default))
        });
        Self {
            rate,
            times: shape::times(|index| values[index], bpm, rate),
            cuts: (
                OnePole::coefficient(values[LOW_CUT], rate),
                OnePole::coefficient(values[HIGH_CUT], rate),
            ),
            drive: Drive::new(values[DRIVE]),
            values,
        }
    }

    fn is_on(&self, index: usize) -> bool {
        self.values[index] > 0.5
    }

    /// Give the time of the left and of the right side in seconds.
    pub fn times(&self) -> [f32; 2] {
        self.times.map(|frames| frames / self.rate)
    }

    /// Tell if the times are long enough for the diffusion.
    pub fn has_diffusion(&self) -> bool {
        shape::has_blur(self.times, self.rate)
    }

    /// Give the length of a reverse window of each side in seconds.
    pub fn windows(&self) -> [f32; 2] {
        (self.times).map(|time| shape::window(time, self.rate).0 as f32 / self.rate)
    }

    /// Give the length of the loop of each side that Freeze holds in seconds.
    pub fn held(&self) -> [f32; 2] {
        shape::held(self.times, self.is_on(PING_PONG), self.rate)
            .map(|frames| frames as f32 / self.rate)
    }

    /// Give the gain of the dry sound.
    pub fn dry(&self) -> f32 {
        1.0 - self.values[MIX]
    }

    /// Give the gain of one read of the line of a side at a frequency in Hz.
    /// Between two frames it is a little quieter at high frequencies.
    fn read(&self, side: usize, hz: f32) -> f32 {
        let turn = 1.0 - (std::f32::consts::TAU * hz / self.rate).cos();
        if self.is_on(REVERSE) || self.is_on(FREEZE) {
            1.0
        } else if self.values[MODULATION] > 0.0 {
            // The mean of all places between two frames.
            (1.0 - turn / 3.0).sqrt()
        } else {
            let place = self.times[side].fract();
            (1.0 - 2.0 * place * (1.0 - place) * turn).max(0.0).sqrt()
        }
    }

    /// Give the gain of the two cuts at a frequency in Hz.
    fn filter(&self, hz: f32) -> f32 {
        let low = OnePole::response(self.cuts.0, hz, self.rate);
        let high = OnePole::response(self.cuts.1, hz, self.rate);
        (1.0 - low.0).hypot(low.1) * high.0.hypot(high.1)
    }

    /// Give the gain in dB of `passes` turns through the filter of the loop at
    /// a frequency in Hz, without the feedback.
    pub fn loop_db(&self, hz: f32, passes: usize) -> f32 {
        let gain = self.filter(hz) * self.read(0, hz);
        20.0 * passes as f32 * gain.max(1e-6).log10()
    }

    /// Give the frequency in Hz that the filter of the loop keeps best.
    pub fn middle_hz(&self) -> f32 {
        (self.values[LOW_CUT] * self.values[HIGH_CUT]).sqrt()
    }

    /// Give the band of repeat `number`: `gain` is its gain at a frequency.
    fn band(&self, gain: impl Fn(f32) -> f32) -> (f32, f32) {
        let middle = self.middle_hz();
        let limit = gain(middle) * std::f32::consts::FRAC_1_SQRT_2;
        let edge = |end: f32| {
            if gain(end) >= limit {
                return end;
            }
            let (mut inside, mut outside) = (middle, end);
            for _ in 0..16 {
                let hz = (inside * outside).sqrt();
                if gain(hz) >= limit {
                    inside = hz;
                } else {
                    outside = hz;
                }
            }
            inside
        };
        (edge(HZ.0), edge(HZ.1))
    }

    /// Give the repeats in the order of the time, until they are too quiet.
    pub fn repeats(&self) -> Vec<Repeat> {
        let reverse = self.is_on(REVERSE);
        let times = if reverse {
            self.windows()
        } else {
            self.times()
        };
        let equal = times[0] == times[1];
        let ping_pong = self.is_on(PING_PONG);
        let mut repeats = Vec::new();
        for first in 0..if ping_pong || equal { 1 } else { 2 } {
            self.chain(first, times, &mut repeats);
        }
        repeats.sort_by(|a, b| a.seconds.total_cmp(&b.seconds));
        repeats.truncate(MOST);
        repeats
    }

    /// Follow a sound through the loop from its first repeat on the side `first`.
    fn chain(&self, first: usize, times: [f32; 2], repeats: &mut Vec<Repeat>) {
        let ping_pong = self.is_on(PING_PONG);
        let both = !ping_pong && times[0] == times[1];
        let (width, mix) = (self.values[WIDTH], self.values[MIX]);
        let digital = self.values[CHARACTER];
        let curve = |x: f32| shape::curve(x, self.drive.blend, digital) * self.drive.level;
        let middle = self.middle_hz();
        let spread = self.spread();
        let mut in_line = curve(PEAK * self.drive.input);
        let mut seconds = 0.0;
        // The reads of each side that the repeat went through.
        let mut reads = [0; 2];
        for number in 1..=MOST {
            let side = if ping_pong {
                (first + number - 1) % 2
            } else {
                first
            };
            seconds += times[side];
            reads[side] += 1;
            let out = in_line * self.read(side, middle);
            let gain = out / PEAK * mix;
            if gain < QUIET {
                break;
            }
            let gains = match (both, side) {
                (true, _) => [gain; 2],
                (_, 0) => [gain * (1.0 + width) / 2.0, gain * (1.0 - width) / 2.0],
                _ => [gain * (1.0 - width) / 2.0, gain * (1.0 + width) / 2.0],
            };
            let passes = number as i32 - 1;
            let tone = |hz: f32| {
                self.filter(hz).powi(passes)
                    * self.read(0, hz).powi(reads[0])
                    * self.read(1, hz).powi(reads[1])
            };
            repeats.push(Repeat {
                number,
                seconds,
                gains,
                band: self.band(tone),
                spread: spread[side] * passes as f32,
            });
            let feedback = self.values[FEEDBACK] / self.drive.level;
            in_line = curve(out * self.filter(middle) * feedback);
        }
    }

    /// Give the standard deviation in seconds of one pass through the
    /// diffusion filters of each side.
    fn spread(&self) -> [f32; 2] {
        let off = self.is_on(REVERSE) || self.is_on(FREEZE) || !self.has_diffusion();
        let square = line::diffusion(self.values[DIFFUSION]).powi(2);
        shape::blur_frames(self.rate).map(|filters| {
            let squares: usize = filters.iter().map(|frames| frames * frames).sum();
            if off {
                0.0
            } else {
                (2.0 * square / (1.0 - square) * squares as f32).sqrt() / self.rate
            }
        })
    }
}
