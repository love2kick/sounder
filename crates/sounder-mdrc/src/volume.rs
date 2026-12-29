//! The 4-bit volume of the chip.

use crate::model::VOLUME_GLIDE;

/// The highest volume register.
pub(crate) const HIGHEST_VOLUME: u8 = 15;

/// Give the gain of a volume register, 0 to 1.
pub(crate) fn gain(volume: u8) -> f64 {
    f64::from(volume) / f64::from(HIGHEST_VOLUME)
}

/// A gain that jumps or glides to a new value.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Volume {
    gain: f64,
    target: f64,
    /// The samples until the gain is at the target.
    left: u32,
}

impl Volume {
    /// Make a gain that stays at `gain`.
    pub(crate) fn new(gain: f64) -> Self {
        Self {
            gain,
            target: gain,
            left: 0,
        }
    }

    /// Go to `target` in a straight line.
    pub(crate) fn glide_to(&mut self, target: f64) {
        self.target = target;
        self.left = VOLUME_GLIDE;
    }

    /// Tell if the gain moves.
    pub(crate) fn is_gliding(&self) -> bool {
        self.left > 0
    }

    /// Apply the gain to the next samples.
    pub(crate) fn apply(&mut self, samples: &mut [f64]) {
        let (gliding, steady) = samples.split_at_mut(samples.len().min(self.left as usize));
        for sample in gliding {
            self.gain += (self.target - self.gain) / f64::from(self.left);
            self.left -= 1;
            *sample *= self.gain;
        }
        for sample in steady {
            *sample *= self.gain;
        }
    }
}

#[cfg(test)]
mod tests;
