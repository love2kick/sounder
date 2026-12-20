//! The 32 operator routings (algorithms) of the reference, the free routing
//! of eight operators and the sine table.
//!
//! The routing of each algorithm is public data (the algorithm chart of the
//! reference manual). Operators are 0 to 5 here (operator 1 to 6). In every
//! algorithm a modulator has a higher number than the operator it modulates,
//! so the operators render from 6 down to 1 in one pass. Only the feedback can
//! go to a higher operator (algorithms 4 and 6): it uses the last output.
//!
//! The free routing ([`Routing`], phase 110) has eight operators and any
//! modulation from any operator to any operator with a level. The operators
//! render from 8 down to 1: a modulation from a higher operator reads its
//! output of this sample, a modulation from the same or a lower operator
//! (feedback) reads the mean of its last two outputs, as the feedback of
//! the algorithms. Each operator can play a built-in wavetable of Synth v2
//! in place of the sine ([`OpWave`]).

use std::sync::LazyLock;

use sounder_dsp::wavetable::Wavetable;

/// The routing of one algorithm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Algorithm {
    /// For each operator, a bit mask of the operators that modulate it (bit 0 = operator 1).
    pub modulators: [u8; 6],
    /// A bit mask of the carriers: the operators that go to the output.
    pub carriers: u8,
    /// The feedback: the output of the first operator goes into the phase of the second.
    pub feedback: (usize, usize),
}

/// Make an algorithm from the modulation pairs (modulator, target), the
/// carriers and the feedback, all with operator numbers 1 to 6.
const fn algorithm(
    pairs: &[(usize, usize)],
    carriers: &[usize],
    feedback: (usize, usize),
) -> Algorithm {
    let mut modulators = [0_u8; 6];
    let mut i = 0;
    while i < pairs.len() {
        let (from, to) = pairs[i];
        modulators[to - 1] |= 1 << (from - 1);
        i += 1;
    }
    let mut carrier_mask = 0_u8;
    let mut i = 0;
    while i < carriers.len() {
        carrier_mask |= 1 << (carriers[i] - 1);
        i += 1;
    }
    Algorithm {
        modulators,
        carriers: carrier_mask,
        feedback: (feedback.0 - 1, feedback.1 - 1),
    }
}

/// The 32 algorithms. Index 0 is algorithm 1.
pub const ALGORITHMS: [Algorithm; 32] = [
    algorithm(&[(2, 1), (4, 3), (5, 4), (6, 5)], &[1, 3], (6, 6)),
    algorithm(&[(2, 1), (4, 3), (5, 4), (6, 5)], &[1, 3], (2, 2)),
    algorithm(&[(2, 1), (3, 2), (5, 4), (6, 5)], &[1, 4], (6, 6)),
    algorithm(&[(2, 1), (3, 2), (5, 4), (6, 5)], &[1, 4], (4, 6)),
    algorithm(&[(2, 1), (4, 3), (6, 5)], &[1, 3, 5], (6, 6)),
    algorithm(&[(2, 1), (4, 3), (6, 5)], &[1, 3, 5], (5, 6)),
    algorithm(&[(2, 1), (4, 3), (5, 3), (6, 5)], &[1, 3], (6, 6)),
    algorithm(&[(2, 1), (4, 3), (5, 3), (6, 5)], &[1, 3], (4, 4)),
    algorithm(&[(2, 1), (4, 3), (5, 3), (6, 5)], &[1, 3], (2, 2)),
    algorithm(&[(2, 1), (3, 2), (5, 4), (6, 4)], &[1, 4], (3, 3)),
    algorithm(&[(2, 1), (3, 2), (5, 4), (6, 4)], &[1, 4], (6, 6)),
    algorithm(&[(2, 1), (4, 3), (5, 3), (6, 3)], &[1, 3], (2, 2)),
    algorithm(&[(2, 1), (4, 3), (5, 3), (6, 3)], &[1, 3], (6, 6)),
    algorithm(&[(2, 1), (4, 3), (5, 4), (6, 4)], &[1, 3], (6, 6)),
    algorithm(&[(2, 1), (4, 3), (5, 4), (6, 4)], &[1, 3], (2, 2)),
    algorithm(&[(2, 1), (3, 1), (5, 1), (4, 3), (6, 5)], &[1], (6, 6)),
    algorithm(&[(2, 1), (3, 1), (5, 1), (4, 3), (6, 5)], &[1], (2, 2)),
    algorithm(&[(2, 1), (3, 1), (4, 1), (5, 4), (6, 5)], &[1], (3, 3)),
    algorithm(&[(2, 1), (3, 2), (6, 4), (6, 5)], &[1, 4, 5], (6, 6)),
    algorithm(&[(3, 1), (3, 2), (5, 4), (6, 4)], &[1, 2, 4], (3, 3)),
    algorithm(&[(3, 1), (3, 2), (6, 4), (6, 5)], &[1, 2, 4, 5], (3, 3)),
    algorithm(&[(2, 1), (6, 3), (6, 4), (6, 5)], &[1, 3, 4, 5], (6, 6)),
    algorithm(&[(3, 2), (6, 4), (6, 5)], &[1, 2, 4, 5], (6, 6)),
    algorithm(&[(6, 3), (6, 4), (6, 5)], &[1, 2, 3, 4, 5], (6, 6)),
    algorithm(&[(6, 4), (6, 5)], &[1, 2, 3, 4, 5], (6, 6)),
    algorithm(&[(3, 2), (5, 4), (6, 4)], &[1, 2, 4], (6, 6)),
    algorithm(&[(3, 2), (5, 4), (6, 4)], &[1, 2, 4], (3, 3)),
    algorithm(&[(2, 1), (4, 3), (5, 4)], &[1, 3, 6], (5, 5)),
    algorithm(&[(4, 3), (6, 5)], &[1, 2, 3, 5], (6, 6)),
    algorithm(&[(4, 3), (5, 4)], &[1, 2, 3, 6], (5, 5)),
    algorithm(&[(6, 5)], &[1, 2, 3, 4, 5], (6, 6)),
    algorithm(&[], &[1, 2, 3, 4, 5, 6], (6, 6)),
];

/// The names of the algorithms for the parameter steps: the number and the
/// routing ("2>1" is operator 2 into operator 1, "fb6" the feedback).
pub const NAMES: [&str; 32] = [
    "1: 2>1 6>5>4>3 fb6",
    "2: 2>1 6>5>4>3 fb2",
    "3: 3>2>1 6>5>4 fb6",
    "4: 3>2>1 6>5>4 fb4>6",
    "5: 2>1 4>3 6>5 fb6",
    "6: 2>1 4>3 6>5 fb5>6",
    "7: 2>1 4>3 6>5>3 fb6",
    "8: 2>1 4>3 6>5>3 fb4",
    "9: 2>1 4>3 6>5>3 fb2",
    "10: 3>2>1 5>4 6>4 fb3",
    "11: 3>2>1 5>4 6>4 fb6",
    "12: 2>1 4>3 5>3 6>3 fb2",
    "13: 2>1 4>3 5>3 6>3 fb6",
    "14: 2>1 5>4>3 6>4 fb6",
    "15: 2>1 5>4>3 6>4 fb2",
    "16: 2>1 4>3>1 6>5>1 fb6",
    "17: 2>1 4>3>1 6>5>1 fb2",
    "18: 2>1 3>1 6>5>4>1 fb3",
    "19: 3>2>1 6>4 6>5 fb6",
    "20: 3>1 3>2 5>4 6>4 fb3",
    "21: 3>1 3>2 6>4 6>5 fb3",
    "22: 2>1 6>3 6>4 6>5 fb6",
    "23: 1 3>2 6>4 6>5 fb6",
    "24: 1 2 6>3 6>4 6>5 fb6",
    "25: 1 2 3 6>4 6>5 fb6",
    "26: 1 3>2 5>4 6>4 fb6",
    "27: 1 3>2 5>4 6>4 fb3",
    "28: 2>1 5>4>3 6 fb5",
    "29: 1 2 4>3 6>5 fb6",
    "30: 1 2 5>4>3 6 fb5",
    "31: 1 2 3 4 6>5 fb6",
    "32: 1 2 3 4 5 6 fb6",
];

/// The phase change in cycles that a modulator with output 1 gives: 2 cycles (4π).
pub const MODULATION_INDEX: f32 = 2.0;

/// The number of entries of the sine table (one cycle). A power of two.
const SINE_SIZE: usize = 4096;

/// One cycle of a sine with one guard entry at the end for the interpolation.
static SINE: LazyLock<Box<[f32]>> = LazyLock::new(|| {
    (0..=SINE_SIZE)
        .map(|i| (i as f32 / SINE_SIZE as f32 * std::f32::consts::TAU).sin())
        .collect()
});

/// Give the sine table. The first call makes it: call it outside the audio thread first.
pub fn sine_table() -> &'static [f32] {
    &SINE
}

/// Give the sine of a phase in cycles (any value, also negative) from the table of [`sine_table`].
#[inline]
pub fn sine_in(table: &[f32], phase: f32) -> f32 {
    let position = (phase - phase.floor()) * SINE_SIZE as f32;
    let index = (position as usize).min(SINE_SIZE - 1);
    let fraction = position - index as f32;
    table[index] + (table[index + 1] - table[index]) * fraction
}

/// Give the sine of a phase in cycles (any value, also negative).
pub fn sine(phase: f32) -> f32 {
    sine_in(sine_table(), phase)
}

/// The state of the six operators of one voice for the core render.
#[derive(Debug, Clone, Copy, Default)]
pub struct Operators {
    /// The phase of each operator in cycles, from 0 to 1.
    pub phases: [f32; 6],
    /// The last two outputs of the feedback source.
    pub feedback: [f32; 2],
}

impl Operators {
    /// Render one sample of the algorithm and give the sum of the carriers.
    ///
    /// `table` is the sine table of [`sine_table`]. `increments` are the phase steps in cycles for each sample, `gains` the
    /// output gains of the operators and `feedback` the feedback amount
    /// (the phase change in cycles for an average output of 1).
    #[inline]
    pub fn next(
        &mut self,
        table: &[f32],
        algorithm: &Algorithm,
        increments: &[f32; 6],
        gains: &[f32; 6],
        feedback: f32,
    ) -> f32 {
        let mut outputs = [0.0_f32; 6];
        let (fb_from, fb_to) = algorithm.feedback;
        for op in (0..6).rev() {
            let mut modulation = 0.0;
            let mut mask = algorithm.modulators[op];
            while mask != 0 {
                let source = mask.trailing_zeros() as usize;
                modulation += outputs[source];
                mask &= mask - 1;
            }
            modulation *= MODULATION_INDEX;
            if op == fb_to {
                modulation += feedback * 0.5 * (self.feedback[0] + self.feedback[1]);
            }
            // The increments are below 0.5, so one subtraction keeps the phase below 1.
            let mut phase = self.phases[op] + increments[op];
            if phase >= 1.0 {
                phase -= 1.0;
            }
            self.phases[op] = phase;
            outputs[op] = gains[op] * sine_in(table, self.phases[op] + modulation);
        }
        self.feedback[1] = self.feedback[0];
        self.feedback[0] = outputs[fb_from];
        let mut sum = 0.0;
        let mut mask = algorithm.carriers;
        while mask != 0 {
            sum += outputs[mask.trailing_zeros() as usize];
            mask &= mask - 1;
        }
        sum
    }
}

/// The number of operators of the free routing.
pub const OPERATORS: usize = 8;

/// A free routing of the operators. See the module documentation.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Routing {
    /// `amounts[to][from]`: the modulation of operator `to` by operator
    /// `from` (from 0). 1 is a phase change of [`MODULATION_INDEX`] cycles
    /// for an output of 1.
    amounts: [[f32; OPERATORS]; OPERATORS],
    /// The output level of each operator (0: not a carrier).
    outs: [f32; OPERATORS],
    /// For each operator, a bit mask of the operators that modulate it.
    sources: [u8; OPERATORS],
    /// A bit mask of the operators that sound or modulate: the others do not run.
    used: u8,
}

impl Routing {
    /// Make a routing from the modulation `amounts` (`amounts[to][from]`)
    /// and the output levels `outs`.
    pub fn new(amounts: [[f32; OPERATORS]; OPERATORS], outs: [f32; OPERATORS]) -> Self {
        let mask = |values: &[f32; OPERATORS]| {
            values
                .iter()
                .enumerate()
                .filter(|(_, value)| **value != 0.0)
                .fold(0_u8, |mask, (op, _)| mask | 1 << op)
        };
        let sources = amounts.each_ref().map(mask);
        let carriers = mask(&outs);
        // An operator runs when it sounds or modulates an operator that runs.
        let mut used = carriers;
        loop {
            let more = (0..OPERATORS)
                .filter(|op| used & 1 << op != 0)
                .fold(used, |all, op| all | sources[op]);
            if more == used {
                break;
            }
            used = more;
        }
        Self {
            amounts,
            outs,
            sources,
            used,
        }
    }

    /// Give the routing of `algorithm` with the feedback amount `feedback`
    /// (see [`feedback_amount`]) on operators 1 to 6.
    pub fn of_algorithm(algorithm: &Algorithm, feedback: f32) -> Self {
        let mut amounts = [[0.0; OPERATORS]; OPERATORS];
        for (to, row) in amounts.iter_mut().enumerate().take(6) {
            for (from, amount) in row.iter_mut().enumerate().take(6) {
                if algorithm.modulators[to] & 1 << from != 0 {
                    *amount = 1.0;
                }
            }
        }
        let (from, to) = algorithm.feedback;
        amounts[to][from] += feedback / MODULATION_INDEX;
        let outs = std::array::from_fn(|op| f32::from(algorithm.carriers >> op & 1));
        Self::new(amounts, outs)
    }

    /// Give the modulation of operator `to` by operator `from` (both from 0).
    pub fn amount(&self, from: usize, to: usize) -> f32 {
        self.amounts[to][from]
    }

    /// Give the output level of operator `op` (from 0).
    pub fn out(&self, op: usize) -> f32 {
        self.outs[op]
    }

    /// A bit mask of the operators with an output level: the carriers.
    pub fn carriers(&self) -> u8 {
        self.outs
            .iter()
            .enumerate()
            .filter(|(_, out)| **out != 0.0)
            .fold(0, |mask, (op, _)| mask | 1 << op)
    }
}

/// The wave of an operator: the sine or a built-in wavetable at a position.
#[derive(Clone, Copy)]
pub enum OpWave<'a> {
    /// The sine of [`sine_table`].
    Sine,
    /// A built-in table and the position in it (0 to 1).
    Table(&'a Wavetable, f32),
}

/// The state of the eight operators of one voice for the free routing.
#[derive(Debug, Clone, Copy, Default)]
pub struct FreeOperators {
    /// The phase of each operator in cycles, from 0 to 1.
    pub phases: [f32; OPERATORS],
    /// The last two outputs of each operator, for the feedback.
    last: [[f32; 2]; OPERATORS],
}

impl FreeOperators {
    /// Render one sample of `routing` and give the sum of the carriers.
    ///
    /// `sine` is the table of [`sine_table`], `waves` the wave of each
    /// operator, `increments` the phase steps in cycles (below 0.5) and
    /// `gains` the output gains of the operators.
    #[inline]
    pub fn next(
        &mut self,
        sine: &[f32],
        routing: &Routing,
        waves: &[OpWave<'_>; OPERATORS],
        increments: &[f32; OPERATORS],
        gains: &[f32; OPERATORS],
    ) -> f32 {
        let mut outputs = [0.0_f32; OPERATORS];
        let mut sum = 0.0;
        for op in (0..OPERATORS).rev() {
            if routing.used & 1 << op == 0 {
                continue;
            }
            let mut modulation = 0.0;
            let mut mask = routing.sources[op];
            while mask != 0 {
                let source = mask.trailing_zeros() as usize;
                let value = if source > op {
                    outputs[source]
                } else {
                    0.5 * (self.last[source][0] + self.last[source][1])
                };
                modulation += routing.amounts[op][source] * value;
                mask &= mask - 1;
            }
            let mut phase = self.phases[op] + increments[op];
            if phase >= 1.0 {
                phase -= 1.0;
            }
            self.phases[op] = phase;
            let at = phase + MODULATION_INDEX * modulation;
            let wave = match waves[op] {
                OpWave::Sine => sine_in(sine, at),
                OpWave::Table(table, position) => {
                    table.sample(at - at.floor(), position, increments[op])
                }
            };
            outputs[op] = gains[op] * wave;
            sum += routing.outs[op] * outputs[op];
        }
        for (last, output) in self.last.iter_mut().zip(outputs) {
            *last = [output, last[0]];
        }
        sum
    }
}

/// Give the feedback amount (phase change in cycles for an average output of 1) for feedback 0 to 7.
pub fn feedback_amount(feedback: f32) -> f32 {
    let feedback = feedback.round().clamp(0.0, 7.0);
    if feedback == 0.0 {
        0.0
    } else {
        (feedback - 7.0).exp2()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modulators_are_above_their_targets() {
        for (number, algorithm) in ALGORITHMS.iter().enumerate() {
            for (op, mask) in algorithm.modulators.iter().enumerate() {
                assert!(
                    u32::from(*mask) >> (op + 1) << (op + 1) == u32::from(*mask),
                    "algorithm {}",
                    number + 1
                );
            }
            assert_ne!(algorithm.carriers, 0);
            // A carrier is not a modulator, and each operator is used.
            let modulators = algorithm.modulators.iter().fold(0, |all, m| all | m);
            assert_eq!(
                modulators & algorithm.carriers,
                0,
                "algorithm {}",
                number + 1
            );
            assert_eq!(
                modulators | algorithm.carriers,
                0b11_1111,
                "algorithm {}",
                number + 1
            );
        }
    }

    #[test]
    fn an_algorithm_becomes_a_routing_with_its_feedback() {
        // Algorithm 4: 3>2>1, 6>5>4, carriers 1 and 4, feedback from 4 into 6.
        let routing = Routing::of_algorithm(&ALGORITHMS[3], feedback_amount(7.0));
        assert_eq!(routing.amount(1, 0), 1.0);
        assert_eq!(routing.amount(5, 4), 1.0);
        assert_eq!(routing.amount(3, 5), 0.5);
        assert_eq!(routing.amount(0, 1), 0.0);
        assert_eq!(routing.carriers(), 0b1001);
        assert_eq!(routing.used, 0b11_1111);
        // An operator that modulates no carrier does not run.
        let mut amounts = [[0.0; OPERATORS]; OPERATORS];
        amounts[0][7] = 0.5;
        amounts[3][6] = 0.5;
        let routing = Routing::new(amounts, [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(routing.used, 0b1000_0001);
    }

    #[test]
    fn the_free_routing_plays_an_algorithm_like_the_fixed_one() {
        let table = sine_table();
        for (number, algorithm) in ALGORITHMS.iter().enumerate() {
            let feedback = feedback_amount(6.0);
            let routing = Routing::of_algorithm(algorithm, feedback);
            let mut fixed = Operators::default();
            let mut free = FreeOperators::default();
            let increments6 = [0.010, 0.020, 0.0151, 0.030, 0.0072, 0.041];
            let gains6 = [0.9, 0.7, 0.8, 0.6, 0.5, 0.4];
            let increments = std::array::from_fn(|op| increments6.get(op).copied().unwrap_or(0.0));
            let gains = std::array::from_fn(|op| gains6.get(op).copied().unwrap_or(0.0));
            let waves = [OpWave::Sine; OPERATORS];
            for _ in 0..2_000 {
                let a = fixed.next(table, algorithm, &increments6, &gains6, feedback);
                let b = free.next(table, &routing, &waves, &increments, &gains);
                assert!((a - b).abs() < 1e-4, "algorithm {}: {a} {b}", number + 1);
            }
        }
    }

    #[test]
    fn names_start_with_the_number() {
        for (number, name) in NAMES.iter().enumerate() {
            assert!(name.starts_with(&format!("{}:", number + 1)), "{name}");
        }
    }

    #[test]
    fn sine_table_is_close_to_sin() {
        for i in 0..1000 {
            let phase = i as f32 / 333.0 - 1.0;
            let exact = (phase * std::f32::consts::TAU).sin();
            assert!((sine(phase) - exact).abs() < 1e-5, "{phase}");
        }
    }
}
