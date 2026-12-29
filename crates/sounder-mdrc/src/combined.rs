//! Our own model of the waves that play together.
//!
//! The wave switches of the chip are plain transistors, so two waves pull on the same 12 lines
//! (interview with the designer, forum study of the circuit). The study names two more facts: the
//! triangle switch joins a line with the saw bit below it, and the pulse switch joins all lines.
//!
//! The model is a network of conductances with a voltage for each line:
//!
//! - Each wave pulls a line up to 1 with a weak conductance, or down to 0 with a strong one.
//! - Triangle with saw joins each line with the line below it. Pulse joins all lines with one
//!   point, and the pulse driver pulls this point up.
//! - The top bit of the saw also drives the 11 fold switches of the triangle. They are a load
//!   to 0 on its line. If the line falls to 0, the fold switches get 0 too: the second half of
//!   the period is then equal to the first half.
//!
//! A line over the threshold is 1. The four numbers of a version are own values, set by the
//! known marks: the 6581 loses the top bit of the saw and sounds an octave higher, triangle with
//! pulse keeps its octave, and the 8580 is louder.

use crate::waves::{self, Waves};

/// The number of output lines.
const LINES: usize = 12;

/// The highest line. With the saw, it also drives the fold of the triangle.
const TOP_LINE: u32 = 11;

/// The conductance to 0 of the fold switches on the top saw line (own value, both versions).
const FOLD_LOAD: f64 = 1.5;

/// The conductances of one chip version, and its threshold.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Network {
    /// The pull to 1 of a wave.
    pub(crate) up: f64,
    /// The pull to 0 of a wave.
    pub(crate) down: f64,
    /// The conductance of a wave switch between two lines.
    pub(crate) coupling: f64,
    /// The voltage from which a line is 1.
    pub(crate) threshold: f64,
}

impl Network {
    /// The 6581: a weak pull up.
    pub(crate) const MOS_6581: Self = Self {
        up: 0.5,
        down: 4.0,
        coupling: 1.0,
        threshold: 0.5,
    };

    /// The 8580: a strong pull up.
    pub(crate) const MOS_8580: Self = Self {
        up: 1.4,
        down: 4.0,
        coupling: 1.5,
        threshold: 0.45,
    };

    /// Give the output lines of `waves` for the 12 top bits of the phase, with the pulse at 1.
    fn lines(&self, waves: Waves, top: u32, ring: u32) -> u16 {
        let lines = self.settled_lines(waves, top, ring);
        let lost = waves.has(Waves::SAW) && (top & !u32::from(lines)) >> TOP_LINE & 1 == 1;
        if lost {
            self.settled_lines(waves, top & !(1 << TOP_LINE), ring)
        } else {
            lines
        }
    }

    /// Give the output lines when the fold switches see the top bit of `top`.
    fn settled_lines(&self, waves: Waves, top: u32, ring: u32) -> u16 {
        let phase = top << 12;
        let mut pull = [0.0; LINES];
        let mut current = [0.0; LINES];
        let mut add = |bits: u32| {
            for (line, (pull, current)) in pull.iter_mut().zip(&mut current).enumerate() {
                if bits >> line & 1 == 1 {
                    *pull += self.up;
                    *current += self.up;
                } else {
                    *pull += self.down;
                }
            }
        };
        let joined = |on: bool| if on { self.coupling } else { 0.0 };
        if waves.has(Waves::SAW) {
            add(waves::saw(phase));
        }
        if waves.has(Waves::TRIANGLE) {
            add(waves::triangle(phase, ring));
        }
        if waves.has(Waves::SAW) {
            pull[TOP_LINE as usize] += FOLD_LOAD;
        }
        let next = joined(waves.has(Waves::SAW) && waves.has(Waves::TRIANGLE));
        let common = joined(waves.has(Waves::PULSE));
        let voltages = self.solve(&pull, &current, next, common);
        let ones = voltages.iter().zip(0..);
        ones.fold(0, |lines, (voltage, line)| {
            lines | u16::from(*voltage > self.threshold) << line
        })
    }

    /// Give the voltage of each line.
    ///
    /// `next` joins two lines side by side, `common` joins each line with the point of the pulse.
    /// The lines alone are a chain, so one pass up and one pass down solve them. The voltage of
    /// the common point is the one unknown that stays: each line is `fixed + share × common`.
    fn solve(
        &self,
        pull: &[f64; LINES],
        current: &[f64; LINES],
        next: f64,
        common: f64,
    ) -> [f64; LINES] {
        let mut factor = [0.0; LINES];
        let mut fixed = [0.0; LINES];
        let mut share = [0.0; LINES];
        for line in 0..LINES {
            let (below, above) = (line > 0, line + 1 < LINES);
            let joins = f64::from(u8::from(below) + u8::from(above));
            let mut own = pull[line] + common + joins * next;
            let mut from_below = (0.0, 0.0);
            if below {
                own -= next * factor[line - 1];
                from_below = (next * fixed[line - 1], next * share[line - 1]);
            }
            factor[line] = next / own;
            fixed[line] = (current[line] + from_below.0) / own;
            share[line] = (common + from_below.1) / own;
        }
        for line in (0..LINES - 1).rev() {
            fixed[line] += factor[line] * fixed[line + 1];
            share[line] += factor[line] * share[line + 1];
        }
        let fixed_sum: f64 = fixed.iter().sum();
        let share_sum: f64 = share.iter().sum();
        let point =
            (self.up + common * fixed_sum) / (self.up + common * (LINES as f64 - share_sum));
        std::array::from_fn(|line| fixed[line] + share[line] * point)
    }
}

/// The output lines of one set of waves, with the pulse at 1.
///
/// The index is the 12 top bits of the phase, and the top bit of the ring source above them.
pub(crate) struct CombinedTable(Box<[u16; 8192]>);

impl CombinedTable {
    fn new(network: &Network, waves: Waves) -> Self {
        Self(Box::new(std::array::from_fn(|index| {
            let index = index as u32;
            network.lines(waves, index & 0xFFF, index >> 12 << 23)
        })))
    }

    /// Give the output lines for the phase of the voice and the phase of its ring source.
    #[inline]
    pub(crate) fn lines(&self, phase: u32, ring: u32) -> u32 {
        let index = (phase >> 12 & 0xFFF) | (ring >> 11 & 0x1000);
        u32::from(self.0[index as usize])
    }
}

/// The tables of the four sets of two or three waves without noise.
pub(crate) struct CombinedWaves([CombinedTable; 4]);

impl CombinedWaves {
    /// The sets in the order of the tables.
    pub(crate) const SETS: [Waves; 4] = [
        Waves::from_bits(3),
        Waves::from_bits(5),
        Waves::from_bits(6),
        Waves::from_bits(7),
    ];

    /// Calculate the tables of a chip version.
    pub(crate) fn new(network: &Network) -> Self {
        Self(Self::SETS.map(|waves| CombinedTable::new(network, waves)))
    }

    /// Give the table of `waves`. The noise does not count. One wave alone has no table.
    pub(crate) fn of(&self, waves: Waves) -> Option<&CombinedTable> {
        let waves = waves.without(Waves::NOISE);
        let index = Self::SETS.iter().position(|set| *set == waves)?;
        Some(&self.0[index])
    }
}

#[cfg(test)]
mod tests;
