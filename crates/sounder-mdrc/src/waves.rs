//! The waves of a voice.

use std::ops::BitOr;

/// A set of waves that a voice plays together, in the order of the chip bits (data sheet).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Waves(u8);

impl Waves {
    /// No wave: the voice is silent.
    pub const OFF: Self = Self(0);
    /// The triangle.
    pub const TRIANGLE: Self = Self(1);
    /// The rising saw.
    pub const SAW: Self = Self(2);
    /// The pulse with a width.
    pub const PULSE: Self = Self(4);
    /// The noise.
    pub const NOISE: Self = Self(8);

    /// Give the set of the four low bits of `bits`.
    pub const fn from_bits(bits: u8) -> Self {
        Self(bits & 15)
    }

    /// Give the bits of the set, 0 to 15.
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Tell if the set has a wave of `other`.
    pub const fn has(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// Give the set without the waves of `other`.
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
}

impl BitOr for Waves {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Give the 12 bits of the saw: the top bits of the 24-bit phase (interview with the designer).
#[inline]
pub(crate) fn saw(phase: u32) -> u32 {
    phase >> 12
}

/// Give the 12 bits of the triangle.
///
/// The top bit of the phase inverts the 11 bits below it, and they move up by one line (interview
/// with the designer). With ring modulation, the top bit of `ring` changes the top bit first.
#[inline]
pub(crate) fn triangle(phase: u32, ring: u32) -> u32 {
    let fold = 0_u32.wrapping_sub((phase ^ ring) >> 23 & 1);
    ((phase >> 12 ^ fold) & 0x7FF) << 1
}

/// Give the lines of the pulse: all 12 lines are 1 from the phase `width` on.
#[inline]
pub(crate) fn pulse(phase: u32, width: u32) -> u32 {
    if phase >> 12 >= width { 0xFFF } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_waves_follow_the_rules_of_the_chip_over_a_full_period() {
        for top in 0..4096_u32 {
            for phase in [top << 12, top << 12 | 0xFFF] {
                assert_eq!(saw(phase), top);
                let rising = if top < 2048 { top } else { 4095 - top };
                assert_eq!(triangle(phase, 0), rising * 2);
                assert_eq!(triangle(phase, 0x80_0000), (2047 - rising) * 2);
                assert_eq!(pulse(phase, 1024) != 0, top >= 1024);
            }
        }
    }

    #[test]
    fn the_ends_of_the_pulse_width_are_a_constant_or_a_needle() {
        let high = |width| (0..4096_u32).filter(move |top| pulse(top << 12, width) != 0);
        assert_eq!(high(0).count(), 4096);
        assert_eq!(high(2048).count(), 2048);
        assert_eq!(high(4095).count(), 1);
    }

    #[test]
    fn a_set_has_the_waves_that_it_got() {
        let set = Waves::TRIANGLE | Waves::PULSE;
        assert_eq!(set.bits(), 5);
        assert!(set.has(Waves::PULSE) && !set.has(Waves::SAW));
        assert_eq!(set.without(Waves::PULSE), Waves::TRIANGLE);
        assert_eq!(Waves::from_bits(0x13), Waves::TRIANGLE | Waves::SAW);
    }
}
