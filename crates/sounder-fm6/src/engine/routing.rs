//! The routing of a control block of FM6: the matrix, the algorithm as a matrix and the waves.

use sounder_dsp::wavetable;

use super::Fm6Engine;
use crate::algorithms::{ALGORITHMS, OPERATORS, OpWave, Routing, feedback_amount};
use crate::{PARAM_COUNT, index};

/// The routing of one control block: what all voices share.
pub(super) struct BlockRouting {
    /// Tells if the voices use the free routing (the matrix, or an
    /// algorithm with a wave that is not the sine).
    pub(super) free: bool,
    /// The free routing (the matrix, or the algorithm as a matrix).
    pub(super) routing: Routing,
    /// The waves of the operators.
    pub(super) waves: [OpWave<'static>; OPERATORS],
    /// Tells if each voice has its own routing (a Mod kit route on the matrix).
    pub(super) voice_routing: bool,
    /// Tells if each voice has its own waves (a Mod kit route on a shape).
    pub(super) voice_waves: bool,
    /// Tells if each voice calculates its settings in each block (a Mod kit
    /// route on a level or a fine tune).
    pub(super) voice_settings: bool,
}

/// Give the free routing of the matrix parameters of `values`.
pub(super) fn matrix_routing(values: &[f32; PARAM_COUNT]) -> Routing {
    let amounts =
        std::array::from_fn(|to| std::array::from_fn(|from| values[index::fm(from + 1, to + 1)]));
    Routing::new(amounts, std::array::from_fn(|op| values[index::OUT1 + op]))
}

/// Give the waves of the operators of `values`.
pub(super) fn op_waves(values: &[f32; PARAM_COUNT]) -> [OpWave<'static>; OPERATORS] {
    let tables = wavetable::tables();
    std::array::from_fn(|op| {
        let step = values[index::WAVE1 + op].round().max(0.0) as usize;
        match step.checked_sub(1).and_then(|table| tables.get(table)) {
            Some(table) => OpWave::Table(table, values[index::SHAPE1 + op]),
            None => OpWave::Sine,
        }
    })
}

impl Fm6Engine {
    /// Give the routing of the current control block.
    pub(super) fn block_routing(&self) -> BlockRouting {
        let v = &self.values;
        let matrix = v[index::ROUTING] >= 0.5;
        let waves = op_waves(v);
        let sines = waves[..6].iter().all(|wave| matches!(wave, OpWave::Sine));
        let free = matrix || !sines;
        let routing = if !free {
            Routing::default()
        } else if matrix {
            matrix_routing(v)
        } else {
            let algorithm = &ALGORITHMS[(v[index::ALGORITHM].round() as usize).min(31)];
            Routing::of_algorithm(algorithm, feedback_amount(v[index::FEEDBACK]))
        };
        let kit = &self.kit;
        let any = |first: usize, count: usize| (first..first + count).any(|i| kit.modulates(i));
        let any_op = |field: usize| (1..=OPERATORS).any(|op| kit.modulates(index::op(op, field)));
        BlockRouting {
            free,
            routing,
            waves,
            voice_routing: matrix
                && kit.is_on()
                && (any(index::MATRIX, OPERATORS * OPERATORS) || any(index::OUT1, OPERATORS)),
            voice_waves: free && kit.is_on() && any(index::SHAPE1, OPERATORS),
            voice_settings: kit.is_on() && (any_op(index::LEVEL) || any_op(index::FINE)),
        }
    }
}
