//! A resonant filter effect: low-pass, high-pass, band-pass and notch with 12 or
//! 24 dB/octave, two comb filters and a filter with vowels, with a drive before it.
//!
//! The filter is in the module `filter_core`, which the [auto filter](super::auto_filter) uses
//! too. With the default values it has the samples of the filter before project version 44.

pub use super::filter_core::Shape;
use super::filter_core::{self, FilterCore, STEP_FRAMES, Sides};
use super::{FLOOR_DB, Ramps, mix};
use crate::device::Device;
use crate::filter::{SvfCoefficients, damping};
use crate::param::{ParamInfo, Unit};
use crate::trace::{FilterMove, TracePoint};

/// The parameter index of the filter type.
pub const TYPE: usize = 0;
/// The parameter index of the cutoff frequency.
pub const CUTOFF: usize = 1;
/// The parameter index of the resonance.
pub const RESONANCE: usize = 2;
/// The parameter index of the dry and wet mix.
pub const MIX: usize = 3;
/// The parameter index of the slope.
pub const SLOPE: usize = 4;
/// The parameter index of the drive.
pub const DRIVE: usize = 5;

const COUNT: usize = 6;

const fn params(kind: ParamInfo) -> [ParamInfo; COUNT] {
    [
        kind,
        ParamInfo::log("Cutoff", 20.0, 20_000.0, 2_000.0, Unit::Hertz),
        ParamInfo::linear("Resonance", 0.0, 1.0, 0.2, Unit::Percent),
        ParamInfo::linear("Mix", 0.0, 1.0, 1.0, Unit::Percent),
        filter_core::SLOPE_PARAM,
        filter_core::DRIVE_PARAM,
    ]
}

/// The parameters of the filter effect.
pub static PARAMS: [ParamInfo; COUNT] = params(filter_core::type_param(true));

/// The parameters of a filter of an older project whose type a modulator, a
/// MIDI controller or a key moves: [`PARAMS`] with the first four types. They
/// move a value as a part of its range, so the old range keeps the sound.
pub static OLD_RANGE_PARAMS: [ParamInfo; COUNT] = params(filter_core::type_param(false));

/// The filter effect.
#[derive(Debug, Clone)]
pub struct FilterEffect {
    rate: f32,
    ramps: Ramps<COUNT>,
    core: FilterCore,
    /// The coefficients of the four old filters for the values of now.
    exact: [SvfCoefficients; 2],
    /// Tells if `exact` or the target of the filter does not have the values of now.
    is_stale: bool,
    /// The frames until the next target of the filter.
    countdown: u32,
    is_traced: bool,
}

impl FilterEffect {
    /// Make a filter for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        let kind = filter_core::kind(ramps.get(TYPE), ramps.get(SLOPE));
        let mut device = Self {
            rate,
            core: FilterCore::new(kind, ramps.get(DRIVE), rate),
            ramps,
            exact: [SvfCoefficients::default(); 2],
            is_stale: true,
            countdown: 0,
            is_traced: false,
        };
        device.core.start(&device.values());
        device
    }

    /// Give the cutoff and the resonance of now for both sides.
    fn values(&self) -> Sides {
        [(self.ramps.get(CUTOFF), self.ramps.get(RESONANCE)); 2]
    }

    /// Move the values one frame.
    #[inline]
    fn advance(&mut self) {
        let mut moved = 0_u32;
        if self.ramps.advance_each(|index, _| moved |= 1 << index) {
            self.is_stale |= moved & (1 << CUTOFF | 1 << RESONANCE) != 0;
            if moved & (1 << DRIVE) != 0 {
                self.core.set_drive(self.ramps.get(DRIVE));
            }
        }
    }

    /// Calculate the coefficients of the old filters, if the values changed.
    #[inline]
    fn update_exact(&mut self) {
        if self.is_stale {
            self.is_stale = false;
            let [(cutoff, resonance), _] = self.values();
            self.exact = [SvfCoefficients::new(cutoff, damping(resonance), self.rate); 2];
        }
    }
}

/// Give the values of the curve of a filter effect with the values `params`.
pub fn shape(params: &[f32]) -> Shape {
    Shape::of(&PARAMS, params, [TYPE, SLOPE, CUTOFF, RESONANCE, MIX])
}

impl Device for FilterEffect {
    fn at_rest(&self) -> bool {
        // The filter decays to silence in silence. Only a comb holds a sound.
        !self.core.has_echo()
    }

    fn has_echo(&self) -> bool {
        self.core.has_echo()
    }

    fn skip_silence(&mut self, _frames: usize) -> bool {
        self.ramps.is_idle() && self.core.is_clear()
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
        if matches!(index, TYPE | SLOPE) {
            let kind = filter_core::kind(self.ramps.get(TYPE), self.ramps.get(SLOPE));
            self.core.want(kind, false);
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.advance();
        if self.core.must_change() {
            let values = self.values();
            self.core.change(&values);
        }
        let wet = if self.core.is_exact() {
            self.update_exact();
            self.core.process_exact(left, right, &self.exact)
        } else {
            if self.countdown == 0 {
                self.countdown = STEP_FRAMES;
                if self.is_stale {
                    self.is_stale = false;
                    let values = self.values();
                    self.core.aim(&values);
                }
            }
            self.countdown -= 1;
            let wet = self.core.process(left, right);
            // The cross-fade to an old filter is over.
            self.is_stale |= self.core.is_exact();
            wet
        };
        mix((left, right), wet, self.ramps.get(MIX))
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        if self.core.is_plain() && self.ramps.is_idle() {
            self.update_exact();
            self.core
                .run_plain(frames, &self.exact, self.ramps.get(MIX));
        } else {
            for frame in frames {
                *frame = self.process(frame.0, frame.1);
            }
        }
    }

    fn set_traced(&mut self, on: bool) {
        self.is_traced = on;
    }

    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        self.is_traced.then(|| TracePoint {
            seconds,
            // The filter does not measure its input.
            level: FLOOR_DB,
            filter: FilterMove {
                cutoff: [self.ramps.get(CUTOFF); 2],
                ..FilterMove::NONE
            },
            ..TracePoint::SILENCE
        })
    }

    fn reset(&mut self) {
        self.core.reset();
    }
}

#[cfg(test)]
mod tests;
