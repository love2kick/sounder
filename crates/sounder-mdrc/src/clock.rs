//! The clock of the chip and the pitch of a frequency register.

/// The chip cycles in one sample of a chip.
pub const CYCLES_PER_SAMPLE: usize = 4;

/// The size of the phase: 24 bits (data sheet).
const PHASE_STEPS: f64 = 16_777_216.0;

/// The clock of the chip: it depends on the television system of the computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clock {
    /// 985,248.6 Hz.
    #[default]
    Pal,
    /// 1,022,727.3 Hz.
    Ntsc,
}

impl Clock {
    /// Give the chip cycles in one second.
    ///
    /// The crystal and the divider come from the service manual and a register page.
    pub fn hz(self) -> f64 {
        match self {
            Self::Pal => 17_734_475.0 / 18.0,
            Self::Ntsc => 14_318_182.0 / 14.0,
        }
    }

    /// Give the rate of the samples of a chip in Hz.
    pub fn sample_rate(self) -> f64 {
        self.hz() / CYCLES_PER_SAMPLE as f64
    }

    /// Give the frequency register that is nearest to `hz`.
    ///
    /// The highest register is 3848 Hz (PAL) or 3995 Hz (NTSC). A higher frequency gives it.
    pub fn register(self, hz: f64) -> u16 {
        // The conversion from `f64` stops at the ends of `u16`.
        (hz * PHASE_STEPS / self.hz()).round() as u16
    }

    /// Give the frequency of a register in Hz (data sheet: register × clock / 2^24).
    pub fn frequency(self, register: u16) -> f64 {
        f64::from(register) * self.hz() / PHASE_STEPS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_note_is_within_half_a_register_step() {
        for clock in [Clock::Pal, Clock::Ntsc] {
            let step = clock.frequency(1);
            let top = clock.frequency(u16::MAX);
            for note in 0..128 {
                let hz = 440.0 * 2.0_f64.powf(f64::from(note - 69) / 12.0);
                let register = clock.register(hz);
                if hz <= top {
                    assert!((clock.frequency(register) - hz).abs() <= step / 2.0 + 1e-9);
                } else {
                    assert_eq!(register, u16::MAX, "note {note}");
                }
            }
        }
    }

    #[test]
    fn the_clocks_have_the_values_of_the_crystals() {
        assert!((Clock::Pal.hz() - 985_248.6).abs() < 0.1);
        assert!((Clock::Ntsc.hz() - 1_022_727.3).abs() < 0.1);
        assert!((Clock::Pal.sample_rate() - 246_312.0).abs() < 1.0);
    }
}
