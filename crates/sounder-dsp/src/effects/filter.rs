//! A resonant filter effect: low-pass, high-pass, band-pass or notch.

use super::{Ramps, mix};
use crate::device::Device;
use crate::filter::Svf;
use crate::param::{ParamInfo, Unit};

/// The parameter index of the filter type.
pub const TYPE: usize = 0;
/// The parameter index of the cutoff frequency.
pub const CUTOFF: usize = 1;
/// The parameter index of the resonance.
pub const RESONANCE: usize = 2;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 3;

/// The length of the crossfade after a change of the filter type, in seconds.
const TYPE_FADE_SECONDS: f32 = 0.01;

/// The parameters of the filter effect.
pub static PARAMS: [ParamInfo; 4] = [
    ParamInfo::stepped("Type", &["Low-pass", "High-pass", "Band-pass", "Notch"], 0),
    ParamInfo::log("Cutoff", 20.0, 20_000.0, 2_000.0, Unit::Hertz),
    ParamInfo::linear("Resonance", 0.0, 1.0, 0.2, Unit::Percent),
    ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
];

/// The filter effect.
#[derive(Debug, Clone)]
pub struct FilterEffect {
    rate: f32,
    ramps: Ramps<4>,
    filters: [Svf; 2],
    /// The filter type now and before the last change.
    kind: usize,
    previous: usize,
    /// The part of the new type in the output: 0 after a type change, 1 after the crossfade.
    fade: f32,
    /// The change of `fade` for each frame.
    fade_step: f32,
}

impl FilterEffect {
    /// Make a filter for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        let kind = ramps.get(TYPE) as usize;
        Self {
            rate,
            ramps,
            filters: [Svf::new(); 2],
            kind,
            previous: kind,
            fade: 1.0,
            fade_step: 1.0 / (TYPE_FADE_SECONDS * rate).max(1.0),
        }
    }
}

/// Give the gain of a filter effect with the values `params` in dB at a frequency in Hz.
///
/// The state variable filter is the bilinear transform of an analog second
/// order filter, with the cutoff prewarped. Thus the analog response with
/// `s = j tan(pi f / rate) / tan(pi cutoff / rate)` is exact. The user
/// interface draws the curve with it.
pub fn response_db(params: &[f32], hz: f32, rate: f32) -> f32 {
    let value = |index: usize| {
        PARAMS[index].clamp(params.get(index).copied().unwrap_or(PARAMS[index].default))
    };
    let cutoff = f64::from(value(CUTOFF).clamp(10.0, rate * 0.49));
    let rate = f64::from(rate);
    let k = f64::from(crate::filter::damping(value(RESONANCE)));
    let w = (std::f64::consts::PI * f64::from(hz) / rate).tan()
        / (std::f64::consts::PI * cutoff / rate).tan();
    // H(jw) = N / (1 - w^2 + j k w). The numerators: low 1, band j w, high -w^2, notch 1 - w^2.
    let (den_re, den_im) = (1.0 - w * w, k * w);
    let (num_re, num_im) = match value(TYPE) as usize {
        1 => (-w * w, 0.0),
        2 => (0.0, w),
        3 => (1.0 - w * w, 0.0),
        _ => (1.0, 0.0),
    };
    let den = den_re * den_re + den_im * den_im;
    // The wet response, then the mix with the dry signal (1 + 0j).
    let wet_re = (num_re * den_re + num_im * den_im) / den;
    let wet_im = (num_im * den_re - num_re * den_im) / den;
    let mix = f64::from(value(MIX));
    let re = 1.0 + (wet_re - 1.0) * mix;
    let im = wet_im * mix;
    (10.0 * (re * re + im * im).max(1e-12).log10()) as f32
}

impl Device for FilterEffect {
    fn at_rest(&self) -> bool {
        // The filter decays to silence in silence.
        true
    }

    fn skip_silence(&mut self, _frames: usize) -> bool {
        self.ramps.is_idle() && self.fade >= 1.0 && self.filters.iter().all(Svf::is_clear)
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
        let kind = self.ramps.get(TYPE) as usize;
        if index == TYPE && kind != self.kind {
            // The SVF gives all outputs from one state: crossfade from the old output to the new one.
            self.previous = self.kind;
            self.kind = kind;
            self.fade = 0.0;
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let cutoff = self.ramps.get(CUTOFF);
        let resonance = self.ramps.get(RESONANCE);
        let (kind, previous, fade) = (self.kind, self.previous, self.fade);
        self.fade = (self.fade + self.fade_step).min(1.0);
        let rate = self.rate;
        let mut filter = |side: usize, input: f32| {
            let out = self.filters[side].process_all(input, cutoff, resonance, rate);
            let select = |kind: usize| match kind {
                1 => out.high,
                2 => out.band,
                3 => out.low + out.high,
                _ => out.low,
            };
            if fade < 1.0 {
                select(previous) * (1.0 - fade) + select(kind) * fade
            } else {
                select(kind)
            }
        };
        let wet = (filter(0, left), filter(1, right));
        mix((left, right), wet, self.ramps.get(MIX))
    }

    fn reset(&mut self) {
        self.filters = [Svf::new(); 2];
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;
    use crate::param::defaults;

    const RATE: f32 = 48_000.0;

    fn gain(kind: f32, hz: f32) -> f32 {
        let mut values = defaults(&PARAMS);
        values[TYPE] = kind;
        values[CUTOFF] = 1_000.0;
        values[RESONANCE] = 0.0;
        let mut filter = FilterEffect::new(RATE, &values);
        let mut peak = 0.0_f32;
        for n in 0..48_000 {
            let input = (2.0 * PI * hz * n as f32 / RATE).sin();
            let (out, _) = filter.process(input, input);
            if n > 24_000 {
                peak = peak.max(out.abs());
            }
        }
        peak
    }

    #[test]
    fn types_pass_their_band() {
        assert!(gain(0.0, 100.0) > 0.9 && gain(0.0, 10_000.0) < 0.05);
        assert!(gain(1.0, 100.0) < 0.05 && gain(1.0, 10_000.0) > 0.9);
        assert!(gain(2.0, 1_000.0) > gain(2.0, 100.0) * 5.0);
        assert!(gain(3.0, 1_000.0) < 0.05 && gain(3.0, 100.0) > 0.9);
    }

    #[test]
    fn response_matches_signal_gain() {
        for kind in 0..4 {
            let mut values = defaults(&PARAMS);
            values[TYPE] = kind as f32;
            values[CUTOFF] = 1_000.0;
            values[RESONANCE] = 0.0;
            for hz in [100.0, 700.0, 3_000.0] {
                let measured = 20.0 * gain(kind as f32, hz).log10();
                let calculated = response_db(&values, hz, RATE);
                assert!(
                    (measured - calculated).abs() < 0.5,
                    "type {kind} at {hz} Hz: {measured} {calculated}"
                );
            }
        }
    }

    #[test]
    fn type_change_has_no_step() {
        let mut values = defaults(&PARAMS);
        values[CUTOFF] = 1_000.0;
        let mut filter = FilterEffect::new(RATE, &values);
        let input = |n: usize| (2.0 * PI * 200.0 * n as f32 / RATE).sin();
        let mut last = 0.0;
        for n in 0..4_800 {
            last = filter.process(input(n), input(n)).0;
        }
        // Low-pass to high-pass: at 200 Hz the output goes from nearly full to nearly 0.
        filter.set_param(TYPE, 1.0);
        let mut max_step = 0.0_f32;
        for n in 4_800..6_000 {
            let out = filter.process(input(n), input(n)).0;
            max_step = max_step.max((out - last).abs());
            last = out;
        }
        // A 200 Hz sine of amplitude 1 moves at most 2 * pi * 200 / 48000 = 0.026 for each frame.
        assert!(max_step < 0.05, "step: {max_step}");
    }
}
