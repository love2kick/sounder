//! The cutoff of the filter for its 11-bit register.

use crate::model::{CUTOFF_RANGE, Curve, Model};
use crate::tables::{Tables, Version};

/// The highest cutoff register.
pub(crate) const HIGHEST_REGISTER: u16 = 0x7FF;

impl Version {
    /// Give the cutoff in Hz of a register, 0 to 2047. A higher value has its lowest 11 bits.
    ///
    /// `character` goes from -1 (dark) to 1 (bright). Only the 6581 uses it. The curve of the 6581
    /// goes down at some registers, as its uneven converter does.
    pub fn cutoff_hz(self, register: u16, character: f32) -> f64 {
        let register = usize::from(register & HIGHEST_REGISTER);
        let voltage = f64::from(Tables::of(self).cutoff[register]);
        let hz = match Model::of(self).curve {
            Curve::Straight { floor, top } => floor + (top - floor) * voltage,
            Curve::Transistor {
                floor,
                tops,
                threshold,
                threshold_move,
                bend,
            } => {
                let character = clean(character, -1.0);
                let threshold = threshold + threshold_move * character;
                let open = |voltage: f64| soft_plus((voltage - threshold) / bend);
                floor + (top(tops, character) - floor) * open(voltage) / open(1.0)
            }
        };
        hz.clamp(CUTOFF_RANGE.0, CUTOFF_RANGE.1)
    }

    /// Give the register, 0 to 2047, whose cutoff is nearest to `hz`: for a handle on a picture.
    ///
    /// It looks at all registers, because the curve of the 6581 is not even.
    pub fn cutoff_register(self, hz: f64, character: f32) -> u16 {
        let distance = |register: &u16| (self.cutoff_hz(*register, character) / hz).ln().abs();
        let nearest = (0..=HIGHEST_REGISTER).min_by(|a, b| distance(a).total_cmp(&distance(b)));
        nearest.unwrap_or(0)
    }
}

/// Give a setting between `lowest` and 1. A value that is not a number gives 0.
pub(crate) fn clean(value: f32, lowest: f64) -> f64 {
    if value.is_nan() {
        0.0
    } else {
        f64::from(value).clamp(lowest, 1.0)
    }
}

/// Give the value at `character` (-1 to 1) of the curve through the three values.
fn top([dark, middle, bright]: [f64; 3], character: f64) -> f64 {
    let slope = (bright - dark) / 2.0;
    let bend = (bright + dark) / 2.0 - middle;
    middle + (slope + bend * character) * character
}

/// Give `ln(1 + e^x)`: the usual smooth form of a transistor that opens.
fn soft_plus(x: f64) -> f64 {
    // The larger part outside the logarithm: no number is too large.
    x.max(0.0) + (-x.abs()).exp().ln_1p()
}

#[cfg(test)]
mod tests;
