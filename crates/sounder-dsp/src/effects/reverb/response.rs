//! The numbers of a reverb for the window. They come from the tables, the
//! gains and the filters that the engine uses, for the target values.

use super::output::cut_filter;
use super::shape::{self, Decay, Geometry, INJECT, LINES, Loss};
use super::{
    BALANCE, COUNT, Classic, DIFFUSION, HIGH_CUT, Kind, LOW_CUT, PARAMS, PRE_DELAY, SIZE, TYPE,
};
use crate::filter::SvfCoefficients;

/// The length of a step of the energy of the start of the tail in ms.
const STEP_MS: f32 = 0.25;
/// The length of the start of the tail in ms.
const START_MS: f32 = 10.0;

/// An early reflection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Early {
    /// The time after the dry sound.
    pub seconds: f32,
    /// The level against the dry sound.
    pub db: f32,
    /// Tells if it is on the right side.
    pub right: bool,
}

/// The pictures of a reverb: the decay over the frequency, the early
/// reflections and the start of the tail.
#[derive(Debug, Clone)]
pub struct Response {
    rate: f32,
    values: [f32; COUNT],
    kind: Kind,
    geometry: Geometry,
    decay: Decay,
    loss: Loss,
    level: f32,
    cuts: [Option<SvfCoefficients>; 2],
}

impl Response {
    /// Make the pictures for the values `params` (a missing value has its
    /// default) at a sample rate in Hz.
    pub fn new(params: &[f32], rate: f32) -> Self {
        let values: [f32; COUNT] = std::array::from_fn(|n| {
            let info = &PARAMS[n];
            info.clamp(params.get(n).copied().unwrap_or(info.default))
        });
        let kind = Kind::from_value(values[TYPE]);
        let geometry = Geometry::new(kind, values[SIZE], values[PRE_DELAY], rate);
        let decay = Decay::new(|index| values[index], rate);
        let (loss, level) = decay.loss(&geometry.lines.map(|frames| frames as f32));
        let cut = |index: usize, off_at: f32| {
            let hz = values[index];
            (kind != Kind::Classic && hz != off_at).then(|| cut_filter(hz, rate))
        };
        let cuts = [
            cut(LOW_CUT, PARAMS[LOW_CUT].min),
            cut(HIGH_CUT, PARAMS[HIGH_CUT].max),
        ];
        Self {
            rate,
            values,
            kind,
            geometry,
            decay,
            loss,
            level,
            cuts,
        }
    }

    /// Give the time in seconds in which the tail loses 60 dB at a frequency
    /// in Hz. Modulation makes it shorter above 8 kHz: this is not in the value.
    pub fn decay_seconds(&self, hz: f32) -> f32 {
        if self.kind == Kind::Classic {
            return Classic::decay_seconds(&self.values, hz, self.rate);
        }
        let low = one_pole(self.decay.low, hz, self.rate);
        let high = one_pole(self.decay.high, hz, self.rate);
        let loss = &self.loss;
        let shelf = |flat: f32, part: f32, (re, im): (f32, f32)| {
            f64::from((flat + part * re).powi(2) + (part * im).powi(2)).max(1e-40)
        };
        let db: f64 = (0..LINES)
            .map(|i| shelf(1.0, loss.low[i], low) * shelf(loss.through[i], loss.rest[i], high))
            .map(|power| 10.0 * power.log10())
            .sum();
        // A sound goes through all lines, so their losses and their times add up.
        let frames: usize = self.geometry.lines.iter().sum();
        -60.0 * frames as f32 / (self.rate * db as f32)
    }

    /// Give the early reflections of both sides. `Classic` has none.
    pub fn early(&self) -> impl Iterator<Item = Early> + '_ {
        let (gain, _) = shape::balance(self.values[BALANCE]);
        let sides = if self.kind == Kind::Classic || gain <= 0.0 {
            0
        } else {
            2
        };
        (self.geometry.taps.iter().enumerate().take(sides)).flat_map(move |(side, taps)| {
            taps.iter()
                .zip(shape::TAP_GAINS)
                .map(move |(frames, tap)| Early {
                    seconds: *frames as f32 / self.rate,
                    db: 20.0 * (gain * tap).log10(),
                    right: side == 1,
                })
        })
    }

    /// Give the time in seconds of the first sound of the tail after the dry sound.
    pub fn first_seconds(&self) -> f32 {
        if self.kind == Kind::Classic {
            self.values[PRE_DELAY] + Classic::first_seconds()
        } else {
            (self.geometry.pre_delay + self.geometry.lines[0]) as f32 / self.rate
        }
    }

    /// Give the time of [`Self::first_seconds`] and the level in dB of the energy of its first 10 ms for a short
    /// sound on both sides. Without a tail it gives `None`.
    pub fn tail_start(&self) -> Option<(f32, f32)> {
        if self.kind == Kind::Classic {
            let energy = Classic::start_energy(&self.values);
            return Some((self.first_seconds(), 10.0 * energy.log10()));
        }
        let (_, balance) = shape::balance(self.values[BALANCE]);
        if balance <= 0.0 {
            return None;
        }
        let steps = |frames: usize| (frames as f32 * 1_000.0 / (self.rate * STEP_MS)) as usize;
        let lines = self.geometry.lines.map(steps);
        let end = lines[0] + (START_MS / STEP_MS) as usize;
        let square = shape::diffusion(self.values[DIFFUSION]).powi(2);
        let sides = shape::allpass_frames(self.kind, self.rate).map(|filters| {
            let mut energy = vec![0.0; end];
            energy[0] = 1.0;
            for frames in filters {
                smear(
                    &mut energy,
                    steps(frames),
                    [square, (1.0 - square).powi(2), square],
                );
            }
            energy
        });
        // The energy goes through the lines. The matrix gives each line the same part.
        let gains = self.loss_squares();
        let mut inputs = vec![[0.0_f32; LINES]; end];
        let mut sum = 0.0;
        for now in 0..end {
            let mut back = 0.0;
            for (i, delay) in lines.iter().enumerate() {
                let output = now.checked_sub(*delay).map_or(0.0, |then| inputs[then][i]);
                back += output * gains[i];
                sum += output;
            }
            inputs[now] =
                std::array::from_fn(|i| sides[i % 2][now] * INJECT * INJECT + back / LINES as f32);
        }
        let energy = sum * (self.level * balance).powi(2);
        Some((self.first_seconds(), 10.0 * energy.max(1e-12).log10()))
    }

    /// Give the square of the gain of each line in the middle band.
    fn loss_squares(&self) -> [f32; LINES] {
        std::array::from_fn(|i| (self.loss.through[i] + self.loss.rest[i]).powi(2))
    }

    /// Give the gain in dB of the two cuts at a frequency in Hz.
    pub fn cut_db(&self, hz: f32) -> f32 {
        // The low cut has the high-pass output of its filter.
        (self.cuts.iter().zip([2, 0]))
            .filter_map(|(cut, output)| Some(cut.as_ref()?.powers(hz, self.rate)[output]))
            .map(|power| 10.0 * (power.max(1e-20) as f32).log10())
            .sum()
    }
}

/// Send energy through an allpass filter: the parts of its response at the
/// start and at the first delay, and the factor of each later one.
pub(super) fn smear(energy: &mut [f32], delay: usize, [first, second, factor]: [f32; 3]) {
    let input = energy.to_vec();
    // The energy in the line of the filter.
    let mut held = vec![0.0; energy.len()];
    for now in 0..energy.len() {
        let back = now.checked_sub(delay).map_or(0.0, |then| held[then]);
        held[now] = input[now] + factor * back;
        energy[now] = first * input[now] + second * back;
    }
}

/// Give the response of a one-pole low-pass filter as a complex number.
fn one_pole(a: f32, hz: f32, rate: f32) -> (f32, f32) {
    let (sin, cos) = (std::f32::consts::TAU * hz / rate).sin_cos();
    let (re, im) = (1.0 - (1.0 - a) * cos, (1.0 - a) * sin);
    let power = re * re + im * im;
    (a * re / power, -a * im / power)
}
