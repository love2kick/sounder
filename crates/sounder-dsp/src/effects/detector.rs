//! The detector of the compressors: the side-chain filter, the peak or RMS
//! level, the switch to listen to the side-chain, and the levels for the window.
//!
//! With the default values, without Listen and without a panel, a device does
//! not run its detector: it measures the peak itself.

use super::cut::cut_filter;
use super::{FLOOR_DB, flush_tiny, level_db, mix, time_coefficient};
use crate::filter::{Svf, SvfCoefficients};
use crate::param::{ParamInfo, Unit};
use crate::smoothed::Switch;
use crate::trace::TracePoint;

/// The time of the RMS level in seconds.
const RMS_SECONDS: f32 = 0.01;

/// The mean power under which the RMS level counts as silence (-120 dB).
const SILENT_POWER: f32 = 1e-12;

/// The frequency in Hz that turns the low cut off.
pub(crate) const LOW_OFF: f32 = 20.0;

/// The frequency in Hz that turns the high cut off.
pub(crate) const HIGH_OFF: f32 = 20_000.0;

/// The parameter of the detector type: the highest or the mean level.
pub(super) const KIND: ParamInfo = ParamInfo::stepped("Detector", &["Peak", "RMS"], 0);

/// The parameter of the low cut of the side-chain.
pub(super) const LOW_CUT: ParamInfo =
    ParamInfo::log("Side-chain low cut", LOW_OFF, 2_000.0, LOW_OFF, Unit::Hertz);

/// The parameter of the high cut of the side-chain.
pub(super) const HIGH_CUT: ParamInfo = ParamInfo::log(
    "Side-chain high cut",
    200.0,
    HIGH_OFF,
    HIGH_OFF,
    Unit::Hertz,
);

/// The values of the detector parameters at one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Settings {
    /// Tells if the detector takes the RMS level, not the peak.
    pub(super) is_rms: bool,
    /// The frequencies of the low cut and of the high cut in Hz.
    pub(super) cuts: [f32; 2],
}

impl Settings {
    /// Tell if the detector gives the peak of its input.
    pub(super) fn is_plain(&self) -> bool {
        !self.is_rms && self.cuts == [LOW_OFF, HIGH_OFF]
    }
}

/// One cut of the side-chain.
#[derive(Debug, Clone)]
pub(crate) struct SideCut {
    is_low: bool,
    /// The frequency in Hz that turns the cut off.
    off_at: f32,
    /// The frequency in Hz of the filter now, or `None` while the cut is off.
    hz: Option<f32>,
    filter: SvfCoefficients,
    states: [Svf; 2],
}

impl SideCut {
    /// Make a low cut or a high cut that is off at the frequency `off_at`.
    pub(crate) fn new(is_low: bool, off_at: f32, rate: f32) -> Self {
        Self {
            is_low,
            off_at,
            hz: None,
            filter: cut_filter(off_at, rate),
            states: [Svf::new(); 2],
        }
    }

    /// Turn the filter off and forget its sound.
    pub(crate) fn rest(&mut self) {
        if self.hz.take().is_some() {
            self.states = [Svf::new(); 2];
        }
    }

    /// Filter a frame with the cut at `hz`. The end of the range is nearly the
    /// input, so the cut goes on and off without a fade.
    #[inline]
    pub(crate) fn process(&mut self, frame: (f32, f32), hz: f32, rate: f32) -> (f32, f32) {
        if hz == self.off_at {
            self.rest();
            return frame;
        }
        if self.hz != Some(hz) {
            self.hz = Some(hz);
            // The frequency moves at each frame of a ramp.
            self.filter = SvfCoefficients::fast(hz, std::f32::consts::SQRT_2, rate);
        }
        let [left, right] = &mut self.states;
        let left = left.process_with(frame.0, &self.filter);
        let right = right.process_with(frame.1, &self.filter);
        if self.is_low {
            (left.high, right.high)
        } else {
            (left.low, right.low)
        }
    }
}

/// The detector of a compressor.
#[derive(Debug, Clone)]
pub(super) struct Detector {
    rate: f32,
    cuts: [SideCut; 2],
    /// The mean power of each side.
    power: [f32; 2],
    rms: f32,
    /// The frame of the side-chain after the filter.
    heard: (f32, f32),
    listen: Switch,
    is_traced: bool,
    /// The levels since the last point.
    seen: TracePoint,
}

impl Detector {
    /// Make the detector for a sample rate in Hz.
    pub(super) fn new(rate: f32) -> Self {
        Self {
            rate,
            cuts: [
                SideCut::new(true, LOW_OFF, rate),
                SideCut::new(false, HIGH_OFF, rate),
            ],
            power: [0.0; 2],
            rms: time_coefficient(RMS_SECONDS, rate),
            heard: (0.0, 0.0),
            listen: Switch::new(false, rate),
            is_traced: false,
            seen: TracePoint::SILENCE,
        }
    }

    /// Tell if the device must use the detector, also with plain [`Settings`].
    pub(super) fn is_needed(&self) -> bool {
        self.is_traced || !self.listen.is_off()
    }

    /// Give the level in dB of a side-chain frame.
    #[inline]
    pub(super) fn level(&mut self, side: (f32, f32), settings: Settings) -> f32 {
        let mut frame = side;
        for (cut, hz) in self.cuts.iter_mut().zip(settings.cuts) {
            frame = cut.process(frame, hz, self.rate);
        }
        self.heard = frame;
        if !settings.is_rms {
            self.power = [0.0; 2];
            return level_db(frame.0.abs().max(frame.1.abs()));
        }
        for (power, x) in self.power.iter_mut().zip([frame.0, frame.1]) {
            *power = flush_tiny(x * x + self.rms * (*power - x * x));
        }
        let power = self.power[0].max(self.power[1]);
        if power > SILENT_POWER {
            10.0 * power.log10()
        } else {
            FLOOR_DB
        }
    }

    /// Keep the levels of a frame for the window, and give the output of the
    /// device: `out`, or the side-chain while the user listens to it.
    #[inline]
    pub(super) fn finish(&mut self, out: (f32, f32), level: f32, reduction: f32) -> (f32, f32) {
        self.seen.level = self.seen.level.max(level);
        self.seen.reduction = self.seen.reduction.min(reduction);
        if self.listen.is_off() {
            return out;
        }
        mix(out, self.heard, self.listen.next_level())
    }

    /// Turn the listening to the side-chain on or off.
    pub(super) fn set_listen(&mut self, on: bool) {
        self.listen.set(on);
    }

    /// Turn the points for the window on or off.
    pub(super) fn set_traced(&mut self, on: bool) {
        self.is_traced = on;
        self.seen = TracePoint::SILENCE;
    }

    /// Give the levels since the last call with the reduction of now, or
    /// `None` if the window does not show them.
    pub(super) fn take_trace(&mut self, seconds: f32, reduction: f32) -> Option<TracePoint> {
        let seen = std::mem::replace(&mut self.seen, TracePoint::SILENCE);
        self.is_traced.then_some(TracePoint {
            seconds,
            level: seen.level,
            reduction: seen.reduction.min(reduction),
            ..TracePoint::SILENCE
        })
    }

    /// Forget the sound in the filters and in the mean.
    pub(super) fn rest(&mut self) {
        self.cuts.iter_mut().for_each(SideCut::rest);
        self.power = [0.0; 2];
    }

    /// Tell if silence gives the level of silence from now on, and no fade runs.
    pub(super) fn is_quiet(&self) -> bool {
        let is_clear = |cut: &SideCut| cut.states.iter().all(Svf::is_clear);
        self.power == [0.0; 2] && !self.listen.is_fading() && self.cuts.iter().all(is_clear)
    }
}

#[cfg(test)]
mod tests;
