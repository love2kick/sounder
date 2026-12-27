//! The utility effect: gain, pan, stereo width, the choice and the polarity of the sides, a mono
//! sound under a frequency and a filter against a constant offset (DC).
//!
//! The order: polarity of the inputs, choice of the sides, DC filter, width, bass mono, gain and
//! pan. With the default values of the new parameters the device has the samples of the utility
//! before project version 52.

use sounder_core::level::db_to_gain;

use super::Ramps;
use crate::device::Device;
use crate::pan::constant_power_pan;
use crate::param::{ParamInfo, Unit};
use crate::trace::TracePoint;

mod sides;
mod stereo;

use sides::{BassMono, DcFilter, Matrix};
use stereo::StereoMeter;

/// The parameter index of the gain.
pub const GAIN: usize = 0;
/// The parameter index of the pan.
pub const PAN: usize = 1;
/// The parameter index of the stereo width.
pub const WIDTH: usize = 2;
/// The parameter index of the choice of the sides (see [`CHANNELS_STEPS`]).
pub const CHANNELS: usize = 3;
/// The parameter index of the polarity of the left input.
pub const INVERT_LEFT: usize = 4;
/// The parameter index of the polarity of the right input.
pub const INVERT_RIGHT: usize = 5;
/// The parameter index of the switch of the mono sound under a frequency.
pub const BASS_MONO: usize = 6;
/// The parameter index of the frequency of [`BASS_MONO`].
pub const BASS_FREQ: usize = 7;
/// The parameter index of the switch of the DC filter.
pub const DC_FILTER: usize = 8;

/// What both sides of the output get.
///
/// `Mid` is the sum of the sides, `Side` their difference (with the other polarity on the right).
/// Two chains of a rack with `Mid` and `Side` add up to the input.
pub const CHANNELS_STEPS: [&str; 6] = ["Stereo", "Left", "Right", "Swapped", "Mid", "Side"];

const COUNT: usize = 9;

/// The steps of a switch.
const OFF_ON: &[&str] = &["Off", "On"];

/// The parameters of the utility effect.
pub static PARAMS: [ParamInfo; COUNT] = [
    ParamInfo::linear("Gain", -36.0, 24.0, 0.0, Unit::Decibels),
    ParamInfo::linear("Pan", -1.0, 1.0, 0.0, Unit::Percent),
    ParamInfo::linear("Width", 0.0, 2.0, 1.0, Unit::Percent),
    ParamInfo::stepped("Channels", &CHANNELS_STEPS, 0),
    ParamInfo::stepped("Invert left", OFF_ON, 0),
    ParamInfo::stepped("Invert right", OFF_ON, 0),
    ParamInfo::stepped("Bass mono", OFF_ON, 0),
    ParamInfo::log("Bass mono freq", 30.0, 500.0, 120.0, Unit::Hertz),
    ParamInfo::stepped("DC filter", OFF_ON, 0),
];

/// The utility effect.
#[derive(Debug, Clone)]
pub struct Utility {
    ramps: Ramps<COUNT>,
    /// The linear gain, and the gains of the pan for the left and for the right side.
    gains: [f32; 3],
    matrix: Matrix,
    dc: DcFilter,
    bass: BassMono,
    /// The measurement for the window, while a panel shows it.
    meter: Option<StereoMeter>,
    rate: f32,
}

impl Utility {
    /// Make a utility for a sample rate in Hz with the parameter values `params`.
    pub fn new(rate: f32, params: &[f32]) -> Self {
        let ramps = Ramps::new(&PARAMS, params, rate);
        let is_on = |index| ramps.get(index) >= 0.5;
        let mut device = Self {
            matrix: Matrix::new(wanted_matrix(&ramps), rate),
            dc: DcFilter::new(is_on(DC_FILTER), rate),
            bass: BassMono::new(is_on(BASS_MONO), ramps.get(BASS_FREQ), rate),
            ramps,
            gains: [1.0; 3],
            meter: None,
            rate,
        };
        device.update_gains(true, true);
        device
    }

    /// Calculate the gains for the gain and for the pan of now.
    #[inline]
    fn update_gains(&mut self, gain: bool, pan: bool) {
        if gain {
            self.gains[0] = db_to_gain(self.ramps.get(GAIN));
        }
        if pan {
            (self.gains[1], self.gains[2]) = constant_power_pan(self.ramps.get(PAN));
        }
    }

    /// Move the values one frame.
    #[inline]
    fn advance(&mut self) {
        let mut moved = 0_u32;
        if self.ramps.advance_each(|index, _| moved |= 1 << index) {
            self.update_gains(moved & 1 << GAIN != 0, moved & 1 << PAN != 0);
            if moved & (1 << BASS_FREQ) != 0 {
                self.bass.set_frequency(self.ramps.get(BASS_FREQ));
            }
        }
    }

    /// Tell if only gain, pan and width work, and no fade of another part runs.
    #[inline]
    fn is_plain(&self) -> bool {
        self.matrix.is_neutral() && self.dc.is_off() && self.bass.is_off()
    }

    /// Process one frame with the values of now.
    #[inline]
    fn frame(&mut self, left: f32, right: f32) -> (f32, f32) {
        if self.is_plain() {
            return plain(left, right, self.ramps.get(WIDTH), self.gains);
        }
        let (left, right) = self.matrix.process(left, right);
        let (left, right) = self.dc.process(left, right);
        let mid = 0.5 * (left + right);
        let side = 0.5 * (left - right) * self.ramps.get(WIDTH);
        let (mid, side) = self.bass.process(mid, side);
        let [gain, pan_left, pan_right] = self.gains;
        (
            (mid + side) * gain * pan_left,
            (mid - side) * gain * pan_right,
        )
    }
}

/// Give a frame after width, gain and pan. Width: 0 is mono, 1 changes nothing, 2 doubles the side
/// signal.
#[inline(always)]
fn plain(left: f32, right: f32, width: f32, [gain, pan_left, pan_right]: [f32; 3]) -> (f32, f32) {
    let mid = 0.5 * (left + right);
    let side = 0.5 * (left - right) * width;
    (
        (mid + side) * gain * pan_left,
        (mid - side) * gain * pan_right,
    )
}

/// Give the gains from the inputs to the sides for the steps of the parameters.
fn wanted_matrix(ramps: &Ramps<COUNT>) -> [f32; 4] {
    let sign = |index| {
        if ramps.target(index) >= 0.5 {
            -1.0
        } else {
            1.0
        }
    };
    let (l, r) = (sign(INVERT_LEFT), sign(INVERT_RIGHT));
    match ramps.target(CHANNELS) as usize {
        0 => [l, 0.0, 0.0, r],
        1 => [l, 0.0, l, 0.0],
        2 => [0.0, r, 0.0, r],
        3 => [0.0, r, l, 0.0],
        4 => [0.5 * l, 0.5 * r, 0.5 * l, 0.5 * r],
        _ => [0.5 * l, -0.5 * r, -0.5 * l, 0.5 * r],
    }
}

/// Give the frequency under which a utility with the values `params` is mono, or `None`.
pub fn bass_mono_hz(params: &[f32]) -> Option<f32> {
    let value = |index: usize| params.get(index).copied().unwrap_or(PARAMS[index].default);
    (value(BASS_MONO) >= 0.5).then(|| value(BASS_FREQ))
}

impl Device for Utility {
    fn at_rest(&self) -> bool {
        self.dc.is_clear() && self.bass.is_clear()
    }

    fn skip_silence(&mut self, _frames: usize) -> bool {
        self.ramps.is_idle()
            && self.meter.is_none()
            && (self.is_plain()
                || self.matrix.is_still()
                    && self.dc.is_still()
                    && self.bass.is_still()
                    && self.at_rest())
    }

    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
        let is_on = self.ramps.target_of(index).is_some_and(|on| on >= 0.5);
        match index {
            CHANNELS | INVERT_LEFT | INVERT_RIGHT => self.matrix.set(wanted_matrix(&self.ramps)),
            BASS_MONO => self.bass.set_on(is_on),
            DC_FILTER => self.dc.set_on(is_on),
            _ => {}
        }
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.advance();
        let out = self.frame(left, right);
        if let Some(meter) = &mut self.meter {
            meter.add(out.0, out.1);
        }
        out
    }

    fn process_frames(&mut self, frames: &mut [(f32, f32)]) {
        if self.is_plain() && self.ramps.is_idle() {
            let (width, gains) = (self.ramps.get(WIDTH), self.gains);
            for frame in &mut *frames {
                *frame = plain(frame.0, frame.1, width, gains);
            }
        } else if self.is_plain() {
            for frame in &mut *frames {
                self.advance();
                *frame = plain(frame.0, frame.1, self.ramps.get(WIDTH), self.gains);
            }
        } else {
            for frame in &mut *frames {
                self.advance();
                *frame = self.frame(frame.0, frame.1);
            }
        }
        if let Some(meter) = &mut self.meter {
            for frame in frames.iter() {
                meter.add(frame.0, frame.1);
            }
        }
    }

    fn set_traced(&mut self, on: bool) {
        self.meter = on.then(|| StereoMeter::new(self.rate));
    }

    fn take_trace(&mut self, seconds: f32) -> Option<TracePoint> {
        self.meter.as_mut().map(|meter| meter.take(seconds))
    }

    fn reset(&mut self) {
        self.dc.reset();
        self.bass.reset();
    }
}

#[cfg(test)]
mod tests;
