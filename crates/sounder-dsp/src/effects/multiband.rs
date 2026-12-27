//! A three-band compressor with Linkwitz-Riley crossovers.
//!
//! Two crossovers of the fourth order (two Butterworth sections in a row)
//! split the signal into low, mid and high bands. The low band also goes
//! through the all-pass of the second crossover, so the three bands add up
//! to a flat response when no band compresses. Each band has its own
//! threshold, ratio and gain, and its own part of the common attack and
//! release. The detector of each band uses the louder side.
//!
//! Each band can also lift its quiet sound ([`LiftCurve`]). While the
//! compression up, "Amount", the solo and the levels for the window are not in
//! use, the device runs a plain path.

use std::f32::consts::SQRT_2;

use sounder_core::level::db_to_gain;

use super::{Ramps, level_db, time_coefficient};
use crate::device::Device;
use crate::filter::{Svf, SvfCoefficients};
use crate::smoothed::Switch;
use crate::trace::{BandLevel, TRACE_BANDS, TracePoint};

mod lift;
mod params;

use lift::Lift;
pub use lift::LiftCurve;
pub use params::{
    AMOUNT, ATTACK, BAND, BAND_NAMES, BANDS, BandPlaces, HIGH_SPLIT, LOW_SPLIT, OUTPUT, PARAMS,
    RELEASE, SOLO, UP_FLOOR, UP_LIMIT, band_of,
};
use params::{COUNT, OLD_COUNT};

const _: () = assert!(TRACE_BANDS == BANDS);

/// The gain up in dB that counts as none, when the compression up goes off.
const NO_LIFT_DB: f32 = 1e-4;

/// The crossover filters of one channel.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Crossover {
    low: [Svf; 2],
    rest: [Svf; 2],
    mid: [Svf; 2],
    high: [Svf; 2],
    all_pass: Svf,
}

impl Crossover {
    /// Split one sample into the low, mid and high bands.
    pub(crate) fn split(
        &mut self,
        x: f32,
        first: &SvfCoefficients,
        second: &SvfCoefficients,
    ) -> [f32; 3] {
        let low = self.low[0].process_with(x, first).low;
        let low = self.low[1].process_with(low, first).low;
        let rest = self.rest[0].process_with(x, first).high;
        let rest = self.rest[1].process_with(rest, first).high;
        let mid = self.mid[0].process_with(rest, second).low;
        let mid = self.mid[1].process_with(mid, second).low;
        let high = self.high[0].process_with(rest, second).high;
        let high = self.high[1].process_with(high, second).high;
        // The all-pass of the second crossover: input - 2 k band.
        let band = self.all_pass.process_with(low, second).band;
        [low - 2.0 * second.k * band, mid, high]
    }
}

/// The multiband compressor.
#[derive(Debug, Clone)]
pub struct Multiband {
    rate: f32,
    ramps: Ramps<COUNT>,
    crossovers: [Crossover; 2],
    /// The frequencies of the filters in Hz.
    splits: [f32; 2],
    filters: [SvfCoefficients; 2],
    /// The reduction of each band in dB, 0 or less.
    reduction: [f32; BANDS],
    lifts: [Lift; BANDS],
    attack: [f32; BANDS],
    release: [f32; BANDS],
    /// The bands that sound: all, or one with a solo.
    heard: [Switch; BANDS],
    is_traced: bool,
    /// The levels of the bands since the last point.
    seen: [BandLevel; BANDS],
    /// Tells if a function that the plain path does not have runs.
    is_full: bool,
}

impl Multiband {
    /// Make a multiband compressor for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        let splits = [ramps.get(LOW_SPLIT), ramps.get(HIGH_SPLIT)];
        let mut device = Self {
            rate,
            splits,
            filters: splits.map(|hz| SvfCoefficients::new(hz, SQRT_2, rate)),
            ramps,
            crossovers: [Crossover::default(); 2],
            reduction: [0.0; BANDS],
            lifts: [Lift::new(rate); BANDS],
            attack: [0.0; BANDS],
            release: [0.0; BANDS],
            heard: [Switch::new(true, rate); BANDS],
            is_traced: false,
            seen: [BandLevel::SILENCE; BANDS],
            is_full: false,
        };
        device.update_times();
        device.choose_path();
        device
    }

    fn update_times(&mut self) {
        for (n, place) in BAND.iter().enumerate() {
            let coefficient = |all: usize, part: usize| {
                let seconds = self.ramps.target(all) * self.ramps.target(part);
                time_coefficient(seconds, self.rate)
            };
            self.attack[n] = coefficient(ATTACK, place.attack);
            self.release[n] = coefficient(RELEASE, place.release);
        }
    }

    /// Calculate the filter of a crossover that moved. The others keep their values.
    fn move_splits(&mut self) {
        for (n, index) in [LOW_SPLIT, HIGH_SPLIT].into_iter().enumerate() {
            let hz = self.ramps.get(index);
            if hz != self.splits[n] {
                self.splits[n] = hz;
                self.filters[n] = SvfCoefficients::new(hz, SQRT_2, self.rate);
            }
        }
    }

    /// Give the wanted reduction in dB of band `band` for a level in dB (hard knee).
    #[inline]
    fn target(&self, band: usize, level: f32) -> f32 {
        let over = level - self.ramps.get(BAND[band].threshold);
        let ratio = self.ramps.get(BAND[band].ratio);
        if over > 0.0 {
            (1.0 / ratio - 1.0) * over
        } else {
            0.0
        }
    }

    /// Go back to the plain path if no function needs the full one.
    fn choose_path(&mut self) {
        let differs = |index: usize, neutral: f32| {
            self.ramps.get(index) != neutral || self.ramps.target(index) != neutral
        };
        let lifts = BAND.iter().any(|place| differs(place.up_ratio, 1.0));
        let is_lifted = self.lifts.iter().any(|lift| lift.gain > NO_LIFT_DB);
        self.is_full = lifts
            || is_lifted
            || self.is_traced
            || differs(AMOUNT, 1.0)
            || !self.heard.iter().all(Switch::is_full);
        if !self.is_full {
            self.lifts.iter_mut().for_each(Lift::reset);
        }
    }

    /// Process one frame on the full path. It is not in line, so the plain path stays short.
    #[inline(never)]
    fn full_frame(&mut self, left: f32, right: f32) -> (f32, f32) {
        let out = self.step::<true>(left, right);
        self.choose_path();
        out
    }

    /// Process one frame. The plain path (`FULL` is false) gives the same
    /// samples as the full one while all functions of the full one are off.
    #[inline]
    fn step<const FULL: bool>(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.ramps.advance() {
            self.move_splits();
        }
        let [first, second] = &self.filters;
        let bands_left = self.crossovers[0].split(left, first, second);
        let bands_right = self.crossovers[1].split(right, first, second);
        let mut out = (0.0, 0.0);
        for band in 0..BANDS {
            let (l, r) = (bands_left[band], bands_right[band]);
            let level = level_db(l.abs().max(r.abs()));
            let target = self.target(band, level);
            let current = self.reduction[band];
            let coefficient = if target < current {
                self.attack[band]
            } else {
                self.release[band]
            };
            self.reduction[band] = target + coefficient * (current - target);
            let mut change = self.reduction[band];
            if FULL {
                change = self.full_change(band, level);
            }
            let mut gain = db_to_gain(change + self.ramps.get(BAND[band].gain));
            if FULL {
                gain *= self.heard[band].next_level();
            }
            out.0 += l * gain;
            out.1 += r * gain;
        }
        let output = db_to_gain(self.ramps.get(OUTPUT));
        (out.0 * output, out.1 * output)
    }

    /// Move the compression up of a band one frame. Give the whole gain change in dB.
    #[inline]
    fn full_change(&mut self, band: usize, level: f32) -> f32 {
        let curve = LiftCurve::of(band, |index| self.ramps.get(index));
        self.lifts[band].step(level, &curve, self.attack[band], self.release[band]);
        let change = (self.reduction[band] + self.lifts[band].gain) * self.ramps.get(AMOUNT);
        if self.is_traced {
            self.seen[band].join(BandLevel { level, change });
        }
        change
    }

    /// Let one band (from 1) sound alone, or all bands (0).
    fn set_solo(&mut self, number: f32) {
        let solo = number.round() as usize;
        for (n, heard) in self.heard.iter_mut().enumerate() {
            heard.set(!(1..=BANDS).contains(&solo) || solo == n + 1);
        }
    }
}

impl Device for Multiband {
    /// Change parameter `index`, or the band that sounds alone ([`SOLO`]).
    fn set_param(&mut self, index: usize, value: f32) {
        if index == SOLO {
            self.set_solo(value);
        } else if !self.ramps.set(index, value) {
            return;
        }
        let is_time = |place: &BandPlaces| [place.attack, place.release].contains(&index);
        if matches!(index, ATTACK | RELEASE) || BAND.iter().any(is_time) {
            self.update_times();
        }
        if index >= OLD_COUNT {
            self.choose_path();
        }
    }

    /// Set all parameters. A new project state ends the solo, if it has no
    /// value for [`SOLO`].
    fn set_params(&mut self, params: &[f32]) {
        for (index, value) in params.iter().take(COUNT).enumerate() {
            self.set_param(index, *value);
        }
        self.set_param(SOLO, params.get(SOLO).copied().unwrap_or(0.0));
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.is_full {
            self.full_frame(left, right)
        } else {
            self.step::<false>(left, right)
        }
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        if self.is_full {
            for frame in &mut *frames {
                *frame = self.step::<true>(frame.0, frame.1);
            }
            self.choose_path();
        } else {
            for frame in &mut *frames {
                *frame = self.step::<false>(frame.0, frame.1);
            }
        }
    }

    fn gain_reduction(&self) -> f32 {
        let most = self.reduction.into_iter().fold(0.0, f32::min);
        // The sum makes `0` from `-0`.
        most * self.ramps.get(AMOUNT) + 0.0
    }

    fn set_traced(&mut self, on: bool) {
        self.is_traced = on;
        self.seen = [BandLevel::SILENCE; BANDS];
        self.choose_path();
    }

    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        let bands = std::mem::replace(&mut self.seen, [BandLevel::SILENCE; BANDS]);
        self.is_traced.then(|| TracePoint {
            seconds,
            level: bands
                .iter()
                .fold(super::FLOOR_DB, |level, b| level.max(b.level)),
            reduction: bands.iter().fold(0.0, |least, b| b.change.min(least)),
            bands,
            ..TracePoint::SILENCE
        })
    }

    fn reset(&mut self) {
        self.crossovers = [Crossover::default(); 2];
        self.reduction = [0.0; BANDS];
        self.lifts.iter_mut().for_each(Lift::reset);
    }
}

#[cfg(test)]
mod tests;
