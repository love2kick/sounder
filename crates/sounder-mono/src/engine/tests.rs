//! Tests of the engine of Mono that read its private state.

use sounder_dsp::lfo::LfoShape;
use sounder_synths::testing::{engine_with, render};

use super::*;
use crate::Mono;

/// The sample rate of the tests.
const RATE: f32 = 48_000.0;

#[test]
fn the_lfo_runs_on_without_a_voice() {
    let mut engine = engine_with::<Mono>(RATE, &[]);
    let mut lfo = engine.lfo1;
    let (out, _) = render(&mut engine, 30_000);
    assert!(out.iter().all(|x| *x == 0.0));
    for _ in 0..30_000 {
        lfo.next_value(
            LfoShape::Sine,
            engine.values[index::LFO1_RATE],
            None,
            &TransportInfo::default(),
            RATE,
        );
    }
    // The phase and the random state are the same to the bit.
    assert_eq!(format!("{:?}", engine.lfo1), format!("{lfo:?}"));
}
