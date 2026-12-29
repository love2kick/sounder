//! A clipper: cuts the peaks at a ceiling, with a hard or a soft knee.
//!
//! The clip runs at 2 or 4 times the sample rate (see [`crate::Oversampler2x`]),
//! so its harmonics make less aliasing. The filter back to the sample rate can
//! put a sample over the ceiling: a last cut at the sample rate stops it. Thus
//! no output sample is over the ceiling, at any mix. The true peak between the
//! samples can be higher.
//!
//! The oversampling gives the latency (see [`latency`]). The dry path of the
//! mix has the same delay.

use sounder_core::level::{db_to_gain, gain_to_db};

use super::cut_peaks::CutPeaks;
use super::{FLOOR_DB, Ramps, level_db, mix, time_coefficient};
use crate::approx;
use crate::delay::DelayLine;
use crate::device::Device;
use crate::oversample::{self, Oversampler2x};
use crate::param::{ParamInfo, Snap, Unit};
use crate::trace::TracePoint;

/// The parameter index of the input gain.
pub const GAIN: usize = 0;
/// The parameter index of the ceiling.
pub const CEILING: usize = 1;
/// The parameter index of the knee: 0 is a hard clip, 1 bends from silence on.
pub const KNEE: usize = 2;
/// The parameter index of the oversampling (0 is 2x, 1 is 4x).
pub const OVERSAMPLING: usize = 3;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 4;

/// The parameters of the clipper.
pub static PARAMS: [ParamInfo; 5] = [
    ParamInfo::linear("Gain", -12.0, 36.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Ceiling", -24.0, 0.0, -0.3, Unit::Decibels).snapping(Snap::Ceiling),
    ParamInfo::linear("Knee", 0.0, 1.0, 0.2, Unit::Percent),
    ParamInfo::stepped("Oversampling", &["2x", "4x"], 0),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
];

/// The time in which the meters fall to 1/e of a peak, in seconds.
const METER_SECONDS: f32 = 0.08;

/// Tell if the values `params` select the 4 times oversampling.
fn is_4x(params: &[f32]) -> bool {
    params.get(OVERSAMPLING).copied().unwrap_or(0.0) >= 0.5
}

/// Give the latency in frames of a clipper with the values `params`.
///
/// One pass of the oversampler delays by 14.5 samples at its lower rate. The
/// clipper adds half a sample (see [`Channel::process`]), so the delay is a
/// whole number of frames: 15 in the 2x mode. In the 4x mode the outer pass
/// takes 14.5 frames and the inner pass 7.5.
pub fn latency(params: &[f32]) -> u32 {
    let outer = oversample::LATENCY as u32;
    if is_4x(params) {
        outer + outer / 2
    } else {
        outer
    }
}

/// Give the clipped value of `x`, where 1 is the ceiling. Below `start` the
/// curve is a straight line, over it the curve bends to 1.
#[inline]
fn shape(x: f32, start: f32) -> f32 {
    let level = x.abs();
    if level <= start {
        return x;
    }
    let room = 1.0 - start;
    // A very short knee is a hard clip: the division has no use there.
    let bent = if room < 1e-3 {
        level.min(1.0)
    } else {
        start + room * approx::tanh_fine((level - start) / room)
    };
    bent.copysign(x)
}

/// Give the output of a clipper with the values `params` for a constant input `x` (linear).
pub fn transfer(params: &[f32], x: f32) -> f32 {
    let value = |i: usize| PARAMS[i].clamp(params.get(i).copied().unwrap_or(PARAMS[i].default));
    let ceiling = db_to_gain(value(CEILING));
    let wet = shape(x * db_to_gain(value(GAIN)) / ceiling, 1.0 - value(KNEE)) * ceiling;
    (x + (wet - x) * value(MIX)).clamp(-ceiling, ceiling)
}

/// Give the output of the same clipper without its clip for a constant input `x` (linear).
pub fn uncut(params: &[f32], x: f32) -> f32 {
    let value = |i: usize| PARAMS[i].clamp(params.get(i).copied().unwrap_or(PARAMS[i].default));
    x * uncut_gain(db_to_gain(value(GAIN)), value(MIX))
}

/// Give the gain of the clipper without its clip for an input gain (linear) and a mix.
fn uncut_gain(gain: f32, mix: f32) -> f32 {
    1.0 + (gain - 1.0) * mix
}

/// One channel of the clipper.
#[derive(Debug, Clone, Copy, Default)]
struct Channel {
    outer: Oversampler2x,
    inner: Oversampler2x,
    /// The last shaped sample: a delay of one sample at the highest rate.
    held: f32,
}

impl Channel {
    /// Run `part` on the samples between the frames and give one sample.
    ///
    /// The shaped samples wait for one sample at the highest rate: then the
    /// delay of the pass is a whole number of samples of the next lower rate.
    #[inline]
    fn process(&mut self, x: f32, four: bool, mut part: impl FnMut(f32) -> f32) -> f32 {
        let Self { outer, inner, held } = self;
        let mut part = |x| std::mem::replace(held, part(x));
        if four {
            outer.process(x, |x| inner.process(x, &mut part))
        } else {
            outer.process(x, part)
        }
    }
}

/// The values that the parameters give.
#[derive(Debug, Clone, Copy)]
struct Gains {
    /// The gain that brings the ceiling to 1.
    pre: f32,
    ceiling: f32,
    /// The start of the knee, where 1 is the ceiling.
    start: f32,
    /// The gain of the device without its clip.
    uncut: f32,
}

impl Gains {
    fn new(ramps: &Ramps<5>) -> Self {
        let ceiling = db_to_gain(ramps.get(CEILING));
        let gain = db_to_gain(ramps.get(GAIN));
        Self {
            pre: gain / ceiling,
            ceiling,
            start: 1.0 - ramps.get(KNEE),
            uncut: uncut_gain(gain, ramps.get(MIX)),
        }
    }
}

/// The clipper.
#[derive(Debug, Clone)]
pub struct Clipper {
    ramps: Ramps<5>,
    gains: Gains,
    four: bool,
    /// Tells that each input so far had the same left and right sample: only
    /// the left channel runs (see [`Overdrive`](super::overdrive::Overdrive)).
    mono: bool,
    channels: [Channel; 2],
    dry: DelayLine,
    /// The peak before the clip, where 1 is the ceiling. It falls slowly.
    hot: f32,
    /// The peak of the input (linear). It falls slowly.
    level: f32,
    fall: f32,
    /// The peaks for the window, or `None` while no panel shows them.
    peaks: Option<CutPeaks>,
}

impl Clipper {
    /// Make a clipper for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        Self {
            gains: Gains::new(&ramps),
            ramps,
            four: is_4x(params),
            mono: true,
            channels: [Channel::default(); 2],
            dry: DelayLine::new(latency(params) as usize),
            hot: 0.0,
            level: 0.0,
            fall: time_coefficient(METER_SECONDS, rate),
            peaks: None,
        }
    }
}

impl Device for Clipper {
    fn at_rest(&self) -> bool {
        // The filters decay to silence, see the saturator.
        true
    }

    fn set_param(&mut self, index: usize, value: f32) {
        // The oversampling is fixed: a change needs a new device (the latency changes).
        if index != OVERSAMPLING {
            self.ramps.set(index, value);
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.ramps.advance() {
            self.gains = Gains::new(&self.ramps);
        }
        let Gains {
            pre,
            ceiling,
            start,
            uncut,
        } = self.gains;
        self.level = (self.level * self.fall).max(left.abs()).max(right.abs());
        let mut hot = self.hot * self.fall;
        if self.mono && left != right {
            self.mono = false;
            self.channels[1] = self.channels[0];
        }
        let four = self.four;
        let mut clip = |channel: &mut Channel, x: f32| {
            channel.process(x, four, |x| {
                let x = x * pre;
                hot = hot.max(x.abs());
                shape(x, start)
            }) * ceiling
        };
        let [first, second] = &mut self.channels;
        let wet_left = clip(first, left);
        let wet_right = if self.mono {
            wet_left
        } else {
            clip(second, right)
        };
        self.hot = hot;
        let dry = self.dry.process(left, right);
        let (l, r) = mix(dry, (wet_left, wet_right), self.ramps.get(MIX));
        let out = (l.clamp(-ceiling, ceiling), r.clamp(-ceiling, ceiling));
        if let Some(peaks) = &mut self.peaks {
            peaks.add((dry.0 * uncut, dry.1 * uncut), out);
        }
        out
    }

    fn latency(&self) -> u32 {
        self.dry.frames() as u32
    }

    /// The part of the peak that the clip cuts, in dB (0 or less).
    fn gain_reduction(&self) -> f32 {
        if self.hot <= self.gains.start.max(1e-4) {
            return 0.0;
        }
        gain_to_db(shape(self.hot, self.gains.start) / self.hot).min(0.0)
    }

    /// The peak of the input in dB, for the dot on the transfer curve.
    fn display_value(&self) -> f32 {
        if self.level > 0.0 {
            level_db(self.level)
        } else {
            FLOOR_DB
        }
    }

    fn set_traced(&mut self, on: bool) {
        self.peaks = on.then(CutPeaks::default);
    }

    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        self.peaks.as_mut().map(|peaks| peaks.take(seconds))
    }

    fn reset(&mut self) {
        self.channels = [Channel::default(); 2];
        self.mono = true;
        self.dry = DelayLine::new(self.dry.frames());
        self.hot = 0.0;
        self.level = 0.0;
    }
}

#[cfg(test)]
mod tests;
