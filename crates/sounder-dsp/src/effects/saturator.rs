//! A saturator: a wave shaper with drive, eight curves and two times oversampling.
//!
//! One of the curves is free: a person draws it with 8 points (see
//! [`free_curve`](super::free_curve)). A tilt can change the tone of the wet sound before and
//! after the curve, and a filter can remove the offset (DC) of an uneven curve.
//! With the default values these parts do nothing.
//!
//! The shaper runs at twice the sample rate (see [`crate::Oversampler2x`]), so
//! the harmonics above half the sample rate do not come back as aliasing.
//! The oversampler delays the signal by half a frame less than [`LATENCY`]
//! frames. The dry path of the mix has the same delay ([`DryDelay`]).
//!
//! The [`Distortion`](super::distortion::Distortion) is the larger device, with bands.

use sounder_core::level::db_to_gain;

use super::tone::{DcFilter, Tilt};
use super::{Ramps, level_db, mix, shown_peak};
use crate::device::Device;
use crate::oversample::{self, DryDelay, Oversampler2x};
use crate::param::{ParamInfo, Unit};
use shape::{NAMES, OLD_STEPS, Shape, Shaper};

mod shape;

pub use super::free_curve::{INPUTS, POINTS};
pub use shape::FREE;

/// The parameter index of the drive.
pub const DRIVE: usize = 0;
/// The parameter index of the curve.
pub const CURVE: usize = 1;
/// The parameter index of the output gain.
pub const OUTPUT: usize = 2;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 3;
/// The parameter index of the tilt before the drive.
pub const TONE_BEFORE: usize = 4;
/// The parameter index of the tilt after the curve.
pub const TONE_AFTER: usize = 5;
/// The parameter index of the DC filter.
pub const DC_FILTER: usize = 6;
/// The parameter index of the first point of the free curve. The others
/// follow it in the order of [`INPUTS`].
pub const POINT: usize = 7;

/// The number of parameters.
const COUNT: usize = POINT + POINTS;

/// The latency of the saturator in frames: the delay of the oversampler, up to a whole frame.
pub const LATENCY: u32 = oversample::LATENCY as u32;

const OLD: [ParamInfo; 4] = [
    ParamInfo::linear("Drive", 0.0, 36.0, 6.0, Unit::Decibels),
    ParamInfo::stepped("Curve", NAMES.split_at(OLD_STEPS).0, 1),
    ParamInfo::linear("Output", -36.0, 12.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
];

/// The first four parameters with the first four curves: a saturator of a
/// patch has only these.
pub static OLD_PARAMS: [ParamInfo; 4] = OLD;

const fn tone(name: &'static str) -> ParamInfo {
    ParamInfo::linear(name, -12.0, 12.0, 0.0, Unit::Decibels)
}

const fn point(name: &'static str, n: usize) -> ParamInfo {
    ParamInfo::linear(name, -1.0, 1.0, INPUTS[n], Unit::Percent).in_group("Free curve")
}

const fn params(curve: ParamInfo) -> [ParamInfo; COUNT] {
    [
        OLD[DRIVE],
        curve,
        OLD[OUTPUT],
        OLD[MIX],
        tone("Tone before"),
        tone("Tone after"),
        ParamInfo::stepped("DC filter", &["Off", "On"], 0),
        point("Curve at -100 %", 0),
        point("Curve at -75 %", 1),
        point("Curve at -50 %", 2),
        point("Curve at -25 %", 3),
        point("Curve at 25 %", 4),
        point("Curve at 50 %", 5),
        point("Curve at 75 %", 6),
        point("Curve at 100 %", 7),
    ]
}

/// The parameters of the saturator. The first four are the ones of
/// [`OLD_PARAMS`] with more curves. The defaults of the others do not change the sound.
pub static PARAMS: [ParamInfo; COUNT] = params(ParamInfo::stepped("Curve", NAMES, 1));

/// The parameters of a saturator of an older project whose curve a modulator,
/// a MIDI controller or a key moves: [`PARAMS`] with the first four curves. They
/// move a value as a part of its range, so the old range keeps the sound.
pub static OLD_RANGE_PARAMS: [ParamInfo; COUNT] = params(OLD[CURVE]);

/// Give the drive and the output as gains.
fn gains(ramps: &Ramps<COUNT>) -> (f32, f32) {
    (db_to_gain(ramps.get(DRIVE)), db_to_gain(ramps.get(OUTPUT)))
}

/// The saturator.
#[derive(Debug, Clone)]
pub struct Saturator {
    rate: f32,
    ramps: Ramps<COUNT>,
    /// The drive and the output as gains, made again when a parameter moves.
    gains: (f32, f32),
    /// Tells that each input so far had the same left and right sample: only
    /// the left oversampler runs (see [`Overdrive`](super::overdrive::Overdrive)).
    mono: bool,
    oversamplers: [Oversampler2x; 2],
    dry: DryDelay,
    shaper: Shaper,
    /// Tells if the curve or a point changed since the last curve.
    is_changed: bool,
    before: Tilt,
    after: Tilt,
    dc: DcFilter,
    /// The peak before the drive in this block, and the one that the window shows.
    peak: f32,
    shown: f32,
}

impl Saturator {
    /// Make a saturator for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        Self {
            rate,
            gains: gains(&ramps),
            mono: true,
            oversamplers: [Oversampler2x::new(); 2],
            dry: DryDelay::new(),
            shaper: Shaper::new(Shape::new(|index| ramps.target(index)), rate),
            is_changed: false,
            before: Tilt::new(ramps.get(TONE_BEFORE), rate),
            after: Tilt::new(ramps.get(TONE_AFTER), rate),
            dc: DcFilter::new(ramps.get(DC_FILTER) >= 0.5, rate),
            peak: 0.0,
            shown: 0.0,
            ramps,
        }
    }

    /// Move all values one frame. Give the next curve and its part during a fade.
    #[inline]
    fn advance(&mut self) -> Option<(Shape, f32)> {
        let mut moved = 0_u32;
        if self.ramps.advance_each(|index, _| moved |= 1 << index) {
            self.gains = gains(&self.ramps);
            if moved & (1 << TONE_BEFORE) != 0 {
                self.before.set(self.ramps.get(TONE_BEFORE));
            }
            if moved & (1 << TONE_AFTER) != 0 {
                self.after.set(self.ramps.get(TONE_AFTER));
            }
        }
        if self.is_changed && !self.shaper.is_fading() {
            self.is_changed = false;
            let ramps = &self.ramps;
            self.shaper.go_to(Shape::new(|index| ramps.target(index)));
        }
        self.shaper.advance()
    }

    /// Tell if only the drive, the curve, the output and the mix work in the next
    /// block. The values change only between two blocks.
    fn is_plain(&self) -> bool {
        let is_off = |index| self.ramps.get(index) == 0.0 && self.ramps.target(index) == 0.0;
        !self.is_changed
            && !self.shaper.is_fading()
            && is_off(TONE_BEFORE)
            && is_off(TONE_AFTER)
            && self.dc.is_off()
    }

    /// Process a block with the curve `shape` and without the other functions:
    /// the samples of [`Device::process`] with less work.
    #[inline]
    fn process_plain(&mut self, frames: &mut [(f32, f32)], shape: impl Fn(f32) -> f32) {
        self.peak = (frames.iter()).fold(self.peak, |peak, (l, r)| peak.max(l.abs()).max(r.abs()));
        for frame in frames {
            if self.ramps.advance() {
                self.gains = gains(&self.ramps);
            }
            let (drive, output) = self.gains;
            let (left, right) = *frame;
            self.split_sides(left, right);
            let mut wet = [left, right];
            let used = if self.mono { 1 } else { 2 };
            for (sample, over) in wet[..used].iter_mut().zip(&mut self.oversamplers) {
                *sample = over.process(*sample, |x| shape(x * drive)) * output;
            }
            if self.mono {
                wet[1] = wet[0];
            }
            let amount = self.ramps.get(MIX);
            let dry = self.dry.process(left, right, amount);
            *frame = mix(dry, (wet[0], wet[1]), amount);
        }
    }

    /// Give the right side the state of the left side at the first stereo frame.
    #[inline]
    fn split_sides(&mut self, left: f32, right: f32) {
        if self.mono && left != right {
            self.mono = false;
            self.oversamplers[1] = self.oversamplers[0];
            self.before.copy_left();
            self.after.copy_left();
            self.dc.copy_left();
        }
    }
}

impl Device for Saturator {
    fn at_rest(&self) -> bool {
        // The filters decay to silence: the engine skips blocks only after
        // silence longer than the latency of the device.
        true
    }

    fn skip_silence(&mut self, frames: usize) -> bool {
        // A mono input runs only the left oversampler.
        let used = if self.mono { 1 } else { 2 };
        let is_silent = self.ramps.is_idle()
            && !self.is_changed
            && !self.shaper.is_fading()
            && self.oversamplers[..used]
                .iter()
                .all(Oversampler2x::is_clear)
            && self.dry.is_clear()
            && [&self.before, &self.after]
                .iter()
                .all(|tilt| tilt.is_clear())
            && self.dc.is_clear();
        if is_silent {
            self.shown = shown_peak(self.shown, 0.0, frames, self.rate);
        }
        is_silent
    }

    fn set_param(&mut self, index: usize, value: f32) {
        let old = self.ramps.target_of(index);
        self.ramps.set(index, value);
        match index {
            // The automation sets a value again at each read.
            CURVE | POINT..COUNT => self.is_changed |= self.ramps.target_of(index) != old,
            DC_FILTER => self.dc.set(self.ramps.get(DC_FILTER) >= 0.5),
            _ => {}
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let next = self.advance();
        let (drive, output) = self.gains;
        self.split_sides(left, right);
        let has_dc = self.dc.advance();
        let mut wet = [left, right];
        let used = if self.mono { 1 } else { 2 };
        for (side, sample) in wet[..used].iter_mut().enumerate() {
            let mut x = *sample;
            if self.before.is_on() {
                x = self.before.process(side, x);
            }
            self.peak = self.peak.max(x.abs());
            let (over, now) = (&mut self.oversamplers[side], &self.shaper.now);
            x = match &next {
                None => over.process(x, |x| now.at(x * drive)),
                Some((next, part)) => over.process(x, |x| {
                    let (from, to) = (now.at(x * drive), next.at(x * drive));
                    from + (to - from) * part
                }),
            } * output;
            if has_dc {
                x = self.dc.process(side, x);
            }
            if self.after.is_on() {
                x = self.after.process(side, x);
            }
            *sample = x;
        }
        if self.mono {
            wet[1] = wet[0];
        }
        let amount = self.ramps.get(MIX);
        let dry = self.dry.process(left, right, amount);
        mix(dry, (wet[0], wet[1]), amount)
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        if self.is_plain() {
            // One loop for each curve: the choice of the curve costs no time in a loop.
            match self.shaper.now {
                Shape::Soft => self.process_plain(frames, |x| Shape::Soft.at(x)),
                Shape::Tape => self.process_plain(frames, |x| Shape::Tape.at(x)),
                Shape::Hard => self.process_plain(frames, |x| Shape::Hard.at(x)),
                Shape::Fold => self.process_plain(frames, |x| Shape::Fold.at(x)),
                Shape::Shared(curve) => self.process_plain(frames, |x| curve.at(x)),
                Shape::Free(curve) => self.process_plain(frames, |x| curve.at(x)),
            }
        } else {
            for frame in &mut *frames {
                *frame = self.process(frame.0, frame.1);
            }
        }
        let peak = std::mem::take(&mut self.peak);
        self.shown = shown_peak(self.shown, peak, frames.len(), self.rate);
    }

    /// The peak of the sound before the drive in dB, for the live level on the curve.
    fn display_value(&self) -> f32 {
        level_db(self.shown)
    }

    fn latency(&self) -> u32 {
        LATENCY
    }

    fn reset(&mut self) {
        self.oversamplers = [Oversampler2x::new(); 2];
        self.mono = true;
        self.dry.reset();
        self.before.reset();
        self.after.reset();
        self.dc.reset();
        (self.peak, self.shown) = (0.0, 0.0);
    }
}

/// The curve of a saturator for the window, with the formulas of the engine.
/// The tone and the DC filter are not in it: they change with the frequency.
#[derive(Debug, Clone, Copy)]
pub struct Transfer {
    shape: Shape,
    /// The drive as a gain.
    pub drive: f32,
    output: f32,
    mix: f32,
}

impl Transfer {
    /// Make the curve for the values `params` (a missing value has its default).
    pub fn new(params: &[f32]) -> Self {
        let value = |index: usize| {
            let info = &PARAMS[index];
            info.clamp(params.get(index).copied().unwrap_or(info.default))
        };
        Self {
            shape: Shape::of(params),
            drive: db_to_gain(value(DRIVE)),
            output: db_to_gain(value(OUTPUT)),
            mix: value(MIX),
        }
    }

    /// Give the output of the curve alone for an input after the drive.
    pub fn shape(&self, x: f32) -> f32 {
        self.shape.at(x)
    }

    /// Give the output of the device for a constant input.
    pub fn at(&self, x: f32) -> f32 {
        let wet = self.shape.at(x * self.drive) * self.output;
        x + (wet - x) * self.mix
    }

    /// Give the output of the device without its curve for a constant input.
    pub fn straight(&self, x: f32) -> f32 {
        x * (1.0 + (self.drive * self.output - 1.0) * self.mix)
    }

    /// Give the points of the free curve that copy this curve: the parameter
    /// indices and their values.
    pub fn points(&self) -> [(usize, f32); POINTS] {
        std::array::from_fn(|n| {
            let index = POINT + n;
            (index, PARAMS[index].clamp(self.shape.at(INPUTS[n])))
        })
    }
}

#[cfg(test)]
mod tests;
