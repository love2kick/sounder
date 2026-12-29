//! The digital-to-analog converters of the chip: a ladder of resistors.

/// The resistors of a converter ladder.
///
/// A good ladder has two resistor sizes with the ratio 2, and one more resistor at its low end.
/// Then each bit has twice the weight of the bit below it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ladder {
    /// The resistor to a bit, relative to the resistor between two bits.
    ratio: f64,
    /// The low end has its last resistor.
    closed: bool,
}

impl Ladder {
    /// The ladder of the 6581.
    ///
    /// A forum study of the circuit says that the last resistor is missing and that the steps are
    /// uneven, without numbers. The ratio is an own value: the step from 2047 to 2048 goes down.
    pub(crate) const MOS_6581: Self = Self {
        ratio: 2.15,
        closed: false,
    };

    /// The ladder of the 8580: straight (forum study).
    pub(crate) const EVEN: Self = Self {
        ratio: 2.0,
        closed: true,
    };

    /// Give the weight of each bit, the lowest first. The sum of all weights is 1.
    pub(crate) fn weights<const BITS: usize>(self) -> [f64; BITS] {
        let weights: [f64; BITS] = std::array::from_fn(|bit| self.voltage(bit, BITS));
        let sum: f64 = weights.iter().sum();
        weights.map(|weight| weight / sum)
    }

    /// Give the voltage at the high end when only `bit` has a voltage of 1.
    fn voltage(self, bit: usize, bits: usize) -> f64 {
        // One source with one inner resistor replaces the ladder below the present bit.
        let mut conductance = if self.closed { 1.0 / self.ratio } else { 0.0 };
        let mut voltage = 0.0;
        for index in 0..bits {
            let source = if index == bit { 1.0 } else { 0.0 };
            let sum = conductance + 1.0 / self.ratio;
            voltage = (voltage * conductance + source / self.ratio) / sum;
            // The resistor to the next bit has the size 1.
            conductance = 1.0 / (1.0 / sum + 1.0);
        }
        voltage
    }
}

/// Give the output of a converter for each input, 0 to 1. `N` is 2 to the power of `BITS`.
pub(crate) fn table<const BITS: usize, const N: usize>(weights: &[f64; BITS]) -> Box<[f32; N]> {
    Box::new(std::array::from_fn(|input| {
        let bits = weights.iter().enumerate();
        bits.filter(|(bit, _)| input >> bit & 1 == 1)
            .map(|(_, weight)| weight)
            .sum::<f64>() as f32
    }))
}

#[cfg(test)]
mod tests;
