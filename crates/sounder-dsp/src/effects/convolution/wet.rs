//! The live functions of the wet sound: shelves, cuts, width and ducking.
//! They run in parts of [`PART`] frames, and only while one of them is on.

use sounder_core::level::db_to_gain;

use super::{
    COUNT, DUCKING, HIGH_CUT, HIGH_FREQ, HIGH_GAIN, LOW_CUT, LOW_FREQ, LOW_GAIN, PARAMS, WIDTH,
};
use crate::effects::cut::{Cut, Stereo, cut_filter};
use crate::effects::ducker::Ducker;
use crate::effects::{OnePole, Ramps, flush_tiny};
use crate::filter::SvfCoefficients;
use crate::oversample::PART;
use crate::smoothed::Glide;

/// The parameters that turn a function on: another value than the default.
const SWITCHES: [usize; 6] = [LOW_GAIN, HIGH_GAIN, LOW_CUT, HIGH_CUT, WIDTH, DUCKING];

/// A shelf of 6 dB per octave: a gain for the low or for the high part of a
/// one-pole filter. Its gain and its frequency can move without a click.
#[derive(Debug, Clone)]
struct Shelf {
    is_low: bool,
    coefficient: f32,
    gain: Glide,
    states: [OnePole; 2],
}

impl Shelf {
    fn new(is_low: bool, db: f32) -> Self {
        Self {
            is_low,
            coefficient: 0.0,
            gain: Glide::at(db_to_gain(db)),
            states: [OnePole::default(); 2],
        }
    }

    /// Set the values for the end of the next part.
    fn plan(&mut self, db: f32, hz: f32, rate: f32) {
        self.gain.settle();
        self.gain.to = db_to_gain(db);
        self.coefficient = OnePole::coefficient(hz, rate);
    }

    fn process(&mut self, sides: &mut Stereo) {
        if self.gain.from == 1.0 && self.gain.to == 1.0 {
            return;
        }
        let gain = self.gain.line(0);
        for (state, side) in self.states.iter_mut().zip(sides) {
            for (x, gain) in side.iter_mut().zip(gain) {
                let low = state.low(*x, self.coefficient);
                let part = if self.is_low { low } else { *x - low };
                *x += (gain - 1.0) * part;
            }
        }
    }

    fn reset(&mut self) {
        self.states = [OnePole::default(); 2];
    }
}

/// The functions of the wet sound.
pub(super) struct Tone {
    rate: f32,
    shelves: [Shelf; 2],
    cuts: [Cut; 2],
    /// The width from 0 to 1.
    width: Glide,
    ducker: Ducker,
    /// The wet sound of the current part.
    out: Stereo,
    /// The peak since the last [`Self::take_peak`].
    peak: f32,
}

impl Tone {
    pub(super) fn new(ramps: &Ramps<COUNT>, rate: f32) -> Self {
        let cut = |index: usize| {
            let is_low = index == LOW_CUT;
            Cut::new(is_low, PARAMS[index].default, ramps.get(index), rate)
        };
        Self {
            rate,
            shelves: [
                Shelf::new(true, ramps.get(LOW_GAIN)),
                Shelf::new(false, ramps.get(HIGH_GAIN)),
            ],
            cuts: [cut(LOW_CUT), cut(HIGH_CUT)],
            width: Glide::at(ramps.get(WIDTH)),
            ducker: Ducker::new(rate),
            out: [[0.0; PART]; 2],
            peak: 0.0,
        }
    }

    /// Tell if a function is on or fades out. If not, the wet sound needs no work.
    pub(super) fn is_on(&self, ramps: &Ramps<COUNT>) -> bool {
        let is_off = |index: usize| {
            let off = PARAMS[index].default;
            ramps.get(index) == off && ramps.target(index) == off
        };
        let settled = || {
            (self.shelves.iter()).all(|shelf| shelf.gain.to == 1.0)
                && [LOW_CUT, HIGH_CUT]
                    .iter()
                    .zip(&self.cuts)
                    .all(|(index, cut)| cut.is_idle(PARAMS[*index].default))
                && self.width.to == 1.0
                && self.ducker.is_clear()
        };
        !(SWITCHES.into_iter().all(is_off) && settled())
    }

    /// Change the sum of the head `heads` and of the tail `tails` for the next
    /// [`PART`] frames. `dry` is the input that belongs to them.
    pub(super) fn process(
        &mut self,
        ramps: &Ramps<COUNT>,
        heads: [&[f32]; 2],
        tails: [&[f32]; 2],
        dry: [&[f32]; 2],
    ) {
        let bands = [(LOW_GAIN, LOW_FREQ), (HIGH_GAIN, HIGH_FREQ)];
        for (shelf, (gain, freq)) in self.shelves.iter_mut().zip(bands) {
            shelf.plan(ramps.get(gain), ramps.get(freq), self.rate);
        }
        for (cut, index) in self.cuts.iter_mut().zip([LOW_CUT, HIGH_CUT]) {
            cut.plan(ramps.target(index), self.rate);
        }
        self.width.settle();
        self.width.to = ramps.get(WIDTH);
        self.ducker.plan(ramps.get(DUCKING));
        if ramps.get(DUCKING) != 0.0 {
            let input: [(f32, f32); PART] = std::array::from_fn(|n| (dry[0][n], dry[1][n]));
            self.ducker.follow(&input);
        }

        let out = &mut self.out;
        for ((out, head), tail) in out.iter_mut().zip(heads).zip(tails) {
            for ((out, head), tail) in out.iter_mut().zip(head).zip(tail) {
                *out = flush_tiny(head + tail);
            }
        }
        self.shelves.iter_mut().for_each(|shelf| shelf.process(out));
        for cut in &mut self.cuts {
            cut.process(0, PART, out);
        }
        if self.width.from != 1.0 || self.width.to != 1.0 {
            let width = self.width.line(0);
            let [left, right] = out;
            for ((left, right), width) in left.iter_mut().zip(right).zip(width) {
                let middle = 0.5 * (*left + *right);
                *left = middle + (*left - middle) * width;
                *right = middle + (*right - middle) * width;
            }
        }
        for side in out {
            self.ducker.gain.apply(0, side);
            self.peak = side.iter().fold(self.peak, |peak, x| peak.max(x.abs()));
        }
    }

    /// Give the frame `n` of the part.
    #[inline]
    pub(super) fn frame(&self, n: usize) -> (f32, f32) {
        (self.out[0][n], self.out[1][n])
    }

    /// The change of the wet sound by the ducking in dB, 0 or less.
    pub(super) fn reduction(&self) -> f32 {
        self.ducker.reduction
    }

    /// Give the peak of the parts since the last call.
    pub(super) fn take_peak(&mut self) -> f32 {
        std::mem::take(&mut self.peak)
    }

    pub(super) fn reset(&mut self) {
        self.shelves.iter_mut().for_each(Shelf::reset);
        self.cuts.iter_mut().for_each(Cut::reset);
        self.ducker.reset();
        self.out = [[0.0; PART]; 2];
        self.peak = 0.0;
    }
}

/// The curve of the shelves and the cuts of the wet sound, from the
/// coefficients of the engine. The window draws it.
#[derive(Debug, Clone)]
pub struct Response {
    rate: f32,
    /// The gain factor and the coefficient of the low and the high shelf.
    shelves: [(f32, f32); 2],
    cuts: [Option<SvfCoefficients>; 2],
}

impl Response {
    /// Make the curve for the parameter values (a missing value has its
    /// default) at a sample rate in Hz.
    pub fn new(values: &[f32], rate: f32) -> Self {
        let value = |index: usize| {
            let info = &PARAMS[index];
            info.clamp(values.get(index).copied().unwrap_or(info.default))
        };
        let shelf = |gain: usize, freq: usize| {
            (
                db_to_gain(value(gain)),
                OnePole::coefficient(value(freq), rate),
            )
        };
        Self {
            rate,
            shelves: [shelf(LOW_GAIN, LOW_FREQ), shelf(HIGH_GAIN, HIGH_FREQ)],
            cuts: [LOW_CUT, HIGH_CUT].map(|index| {
                let hz = value(index);
                (hz != PARAMS[index].default).then(|| cut_filter(hz, rate))
            }),
        }
    }

    /// Give the gain of the wet sound in dB at a frequency in Hz.
    pub fn db(&self, hz: f32) -> f32 {
        let [low, high] = self.shelves.map(|(gain, a)| {
            let (re, im) = OnePole::response(a, hz, self.rate);
            (gain, re, im)
        });
        // The low shelf is 1 + (g - 1) L, the high shelf g + (1 - g) L.
        let low_power = (1.0 + (low.0 - 1.0) * low.1).powi(2) + ((low.0 - 1.0) * low.2).powi(2);
        let high_power =
            (high.0 + (1.0 - high.0) * high.1).powi(2) + ((1.0 - high.0) * high.2).powi(2);
        let cuts: f64 = (self.cuts.iter().zip([2, 0]))
            .filter_map(|(cut, output)| Some(cut.as_ref()?.powers(hz, self.rate)[output]))
            .product();
        let power = f64::from(low_power * high_power) * cuts;
        10.0 * (power.max(1e-20) as f32).log10()
    }
}
