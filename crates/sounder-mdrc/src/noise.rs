//! The noise register of a voice.

/// The phase bit that moves the register by one step when it changes from 0 to 1.
///
/// Two forum studies name bit 19, one article names bit 20. The two differ by one octave.
pub(crate) const STEP_BIT: u32 = 1 << 19;

/// The register bits that go to the output lines 4 to 11 (register page).
const OUTPUT_BITS: [u32; 8] = [0, 2, 5, 9, 11, 14, 18, 20];

/// The 23 bits of the register.
const REGISTER: u32 = 0x7F_FFFF;

/// The 23-bit shift register that makes the noise.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Noise {
    register: u32,
}

impl Noise {
    /// Give the register at its start: all bits are 1 (own value).
    ///
    /// Each start other than 0 gives the same sequence from another place.
    pub(crate) fn new() -> Self {
        Self { register: REGISTER }
    }

    /// Move the register by one step. The new bit is bit 22 xor bit 17 (register page).
    #[inline]
    pub(crate) fn step(&mut self) {
        let bit = (self.register >> 22 ^ self.register >> 17) & 1;
        self.register = (self.register << 1 | bit) & REGISTER;
    }

    /// Give the 12 output lines. The 4 low lines are always 0.
    #[inline]
    pub(crate) fn lines(self) -> u32 {
        OUTPUT_BITS.iter().zip(4..).fold(0, |lines, (bit, line)| {
            lines | (self.register >> bit & 1) << line
        })
    }

    /// Set each output bit of the register to 0 where the line in `lines` is 0.
    ///
    /// Another wave on the same lines does this. A register with only zeros stays at 0.
    #[inline]
    pub(crate) fn pull(&mut self, lines: u32) {
        for (bit, line) in OUTPUT_BITS.iter().zip(4..) {
            self.register &= !((!lines >> line & 1) << bit);
        }
    }
}

#[cfg(test)]
mod tests;
