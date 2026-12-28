//! Tests of the synth version 2.

use std::sync::Arc;

use sounder_core::midi::BEND_MAX;
use sounder_modkit::Route;

use super::frame::{QUIET, Values};
use super::osc::Copies;
use super::param_table::TARGET_FILTER1_CUTOFF;
use super::*;
use crate::analysis::{magnitude, peak, rms, zero_crossing_pitch};
use crate::param::defaults;

mod routes;
mod set_params;
mod voices;

const RATE: f32 = 48_000.0;

/// Give the values of an open, plain patch: oscillator 1 only, filter wide open,
/// no envelope on the filter, no matrix, full sustain.
fn plain(changes: &[(usize, f32)]) -> Vec<f32> {
    let mut values = defaults(&PARAMS);
    for slot in 0..SLOTS {
        values[slot_param(slot, SOURCE)] = 0.0;
    }
    values[osc_param(1, LEVEL)] = 0.0;
    values[FILTER1 + FILTER_TYPE] = 0.0;
    values[FILTER1 + CUTOFF] = 20_000.0;
    values[FILTER1 + KEY_TRACK] = 0.0;
    values[FILTER1 + ENV_AMOUNT] = 0.0;
    values[FILTER1 + RESONANCE] = 0.0;
    values[AMP_ENV + SUSTAIN] = 1.0;
    values[AMP_ENV + VELOCITY] = 0.0;
    for (index, value) in changes {
        values[*index] = *value;
    }
    values
}

fn synth(changes: &[(usize, f32)]) -> Synth2 {
    Synth2::new(RATE, &plain(changes))
}

fn render(synth: &mut Synth2, frames: usize) -> (Vec<f32>, Vec<f32>) {
    (0..frames).map(|_| synth.next_frame()).unzip()
}

fn left(synth: &mut Synth2, frames: usize) -> Vec<f32> {
    render(synth, frames).0
}

/// Give the pitch in Hz of 0.5 s after 0.1 s of a note.
fn pitch_of(synth: &mut Synth2) -> f32 {
    left(synth, 4_800);
    zero_crossing_pitch(&left(synth, 24_000), RATE).unwrap()
}
