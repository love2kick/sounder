//! Values for the panel of the synth: the wave of an oscillator, the response
//! of the filters, the LFO shapes and the modulations of the matrix.
//!
//! These functions run in the user interface thread. They read the parameter
//! values of the project, so they show the settings without the modulation.

use sounder_core::wave::TableData;

use super::warp::{Remap, TableRef, Warp, Warper, WaveRead};
use super::{
    AMOUNT, FILTER_BALANCE, FILTER_ROUTING, FILTER_TYPE, FILTER1, FILTER2, FilterKind, LFO_PARAMS,
    LFO_RATE, LFO_SHAPE, LFO_SYNC, LFO1, PARAMS, RESONANCE, SHAPE, SLOT_ON1, SLOTS, SOURCE, TABLE,
    TARGET, TARGETS, USER_TABLE, WARP1_AMOUNT, WARP1_MODE, WARP2_AMOUNT, WARP2_MODE, WAVE, Wave,
    osc_param, slot_param, warp_param,
};
use crate::filter::{
    CombCoefficients, Diode, DrawnCoefficients, Formant, Ladder, Phaser, SallenKey, StackedSvf,
    drawn_gains, morph_gains,
};
use crate::lfo::{self, Lfo, LfoShape};
use crate::wavetable;

/// The phase step of the wave pictures: small, so the edges stay sharp.
const PICTURE_INCREMENT: f32 = 1.0 / 2048.0;

/// Give the value of parameter `index` in `params`, or its default.
fn value(params: &[f32], index: usize) -> f32 {
    PARAMS[index].clamp(params.get(index).copied().unwrap_or(PARAMS[index].default))
}

/// Fill `out` with one cycle of oscillator `osc` (0 to 2), from -1 to 1.
pub fn wave_cycle(params: &[f32], osc: usize, out: &mut [f32]) {
    wave_cycle_with(params, osc, None, &[], out);
}

/// Fill `out` with one cycle of oscillator `osc` like [`wave_cycle`], with
/// its user table `table`, its remap curve `remap` and its warps. The
/// picture takes 0 for the source of the FM, AM and RM warps.
pub fn wave_cycle_with(
    params: &[f32],
    osc: usize,
    table: Option<&TableData>,
    remap: &[[f32; 2]],
    out: &mut [f32],
) {
    let wave = Wave::from_step(value(params, osc_param(osc, WAVE)));
    let shape = value(params, osc_param(osc, SHAPE));
    let tables = wavetable::tables();
    let table = match (value(params, osc_param(osc, TABLE)) as usize, table) {
        (USER_TABLE, Some(table)) => TableRef::Raw(table),
        (index, _) => TableRef::Builtin(&tables[index.min(tables.len() - 1)]),
    };
    let modes =
        [WARP1_MODE, WARP2_MODE].map(|m| Warp::from_step(value(params, warp_param(osc, m))));
    let amounts = [WARP1_AMOUNT, WARP2_AMOUNT].map(|m| value(params, warp_param(osc, m)));
    let warped = modes
        .iter()
        .zip(amounts)
        .any(|(mode, amount)| *mode != Warp::Off && amount > 0.0);
    let remap = Remap::new(remap);
    let (warp_table, position) = wave.warp_table(table, shape);
    let warped_sample = |t: f32| match warp_table {
        TableRef::Builtin(table) => picture_warp(table, position, modes, &remap, t, amounts),
        TableRef::User(bank) => picture_warp(bank, position, modes, &remap, t, amounts),
        TableRef::Raw(table) => picture_warp(table, position, modes, &remap, t, amounts),
    };
    let count = out.len().max(1) as f32;
    for (n, sample) in out.iter_mut().enumerate() {
        let t = n as f32 / count;
        *sample = if warped {
            warped_sample(t)
        } else {
            wave.sample(t, PICTURE_INCREMENT, shape, table)
        };
    }
}

/// Give the warped value at `t` for a picture: the source of the FM, AM and RM is 0.
fn picture_warp<T: WaveRead>(
    table: &T,
    position: f32,
    modes: [Warp; 2],
    remap: &Remap,
    t: f32,
    amounts: [f32; 2],
) -> f32 {
    let warper = Warper {
        table,
        position,
        modes,
        remap,
        source: 0.0,
        source_increment: 0.0,
    };
    warper.sample(t, PICTURE_INCREMENT, amounts)
}

/// Give the gain in dB of filter `first` (the first parameter of filter 1 or 2) at `hz`.
/// `None` if the filter is off.
fn one_filter_db(
    params: &[f32],
    first: usize,
    drawn: &[[f32; 2]],
    hz: f32,
    rate: f32,
) -> Option<f32> {
    let step = value(params, first + FILTER_TYPE) as usize;
    let step = if first == FILTER1 {
        step
    } else {
        step.checked_sub(1)?
    };
    let cutoff = value(params, first + super::CUTOFF);
    let resonance = value(params, first + RESONANCE);
    Some(match FilterKind::from_step(step) {
        FilterKind::Svf(tap, steep) => {
            StackedSvf::response_db(tap, steep, hz, cutoff, resonance, rate)
        }
        FilterKind::Ladder => Ladder::response_db(hz, cutoff, resonance, rate),
        FilterKind::Formant => {
            // The same vowel as the voice: the cutoff on its log scale.
            let vowel = (cutoff / 20.0).max(1.0).log2() / 1_000.0_f32.log2();
            Formant::response_db(hz, vowel, resonance, rate)
        }
        kind => {
            let morph = value(params, super::morph_param(first));
            match kind {
                FilterKind::Morph => {
                    StackedSvf::response_mix_db(morph_gains(morph), hz, cutoff, resonance, rate)
                }
                FilterKind::Diode => Diode::response_db(hz, cutoff, resonance, rate),
                FilterKind::SallenKey => SallenKey::response_db(hz, cutoff, resonance, rate),
                FilterKind::Comb(negative) => {
                    CombCoefficients::new(cutoff, resonance, negative, morph, rate)
                        .response_db(hz, rate)
                }
                FilterKind::Phaser => Phaser::response_db(hz, cutoff, resonance, rate),
                FilterKind::Vowel => {
                    let shift = (cutoff / 1_000.0).clamp(0.25, 4.0);
                    Formant::response_db_shifted(hz, morph, resonance, shift, rate)
                }
                _ => {
                    let points = if drawn.is_empty() {
                        &sounder_core::route::DEFAULT_RESPONSE[..]
                    } else {
                        drawn
                    };
                    DrawnCoefficients::new(cutoff, &drawn_gains(points), rate).response_db(hz, rate)
                }
            }
        }
    })
}

/// Give the gain in dB at `hz` of both filters with their routing, without
/// the drive, the key tracking and the envelope.
pub fn filter_response_db(params: &[f32], hz: f32, rate: f32) -> f32 {
    filter_response_db_with(params, &[&[], &[]], hz, rate)
}

/// Give the gain in dB at `hz` of both filters like [`filter_response_db`]
/// with the drawn response of each filter (no points: the default response).
pub fn filter_response_db_with(
    params: &[f32],
    drawn: &[&[[f32; 2]]; 2],
    hz: f32,
    rate: f32,
) -> f32 {
    let first = one_filter_db(params, FILTER1, drawn[0], hz, rate).unwrap_or(0.0);
    let Some(second) = one_filter_db(params, FILTER2, drawn[1], hz, rate) else {
        return first;
    };
    if value(params, FILTER_ROUTING) < 0.5 {
        return first + second;
    }
    // Parallel: the balance mixes the two outputs.
    let balance = value(params, FILTER_BALANCE);
    let gain = |db: f32| 10.0_f32.powf(db / 20.0);
    let mixed = gain(first) * (1.0 - balance) + gain(second) * balance;
    20.0 * mixed.max(1e-6).log10()
}

/// Give the value (-1 to 1) of LFO `lfo` (0 or 1) at `phase` (cycles).
pub fn lfo_value(params: &[f32], lfo: usize, phase: f32) -> f32 {
    let shape = LfoShape::from_step(value(params, LFO1 + lfo * LFO_PARAMS + LFO_SHAPE));
    Lfo::new(0.0, 1).value_at(shape, phase)
}

/// Give the rate of LFO `lfo` (0 or 1) in cycles per second at `tempo` (BPM).
pub fn lfo_cycle_hz(params: &[f32], lfo: usize, tempo: f64) -> f32 {
    let first = LFO1 + lfo * LFO_PARAMS;
    match lfo::sync_beats(value(params, first + LFO_SYNC)) {
        Some(beats) => (tempo / 60.0 / beats) as f32,
        None => value(params, first + LFO_RATE),
    }
}

/// One used slot of the modulation matrix.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Modulation {
    /// The slot, from 0.
    pub slot: usize,
    /// The source step (see [`super::SOURCE_NAMES`]).
    pub source: usize,
    /// The parameter index of the target.
    pub target: usize,
    /// The amount from -1 to 1. It is also the change of the knob position:
    /// a linear target moves by `amount × range`, a log target by
    /// `amount × octaves of the range`.
    pub amount: f32,
}

/// Give the slots with a source, a target and an amount that is not 0.
pub fn modulations(params: &[f32]) -> impl Iterator<Item = Modulation> + '_ {
    (0..SLOTS).filter_map(move |slot| {
        let source = value(params, slot_param(slot, SOURCE)) as usize;
        let target = value(params, slot_param(slot, TARGET)) as usize;
        let amount = value(params, slot_param(slot, AMOUNT));
        let on = value(params, SLOT_ON1 + slot) > 0.5;
        (on && source > 0 && target > 0 && amount != 0.0).then(|| Modulation {
            slot,
            source,
            target: TARGETS[target - 1],
            amount,
        })
    })
}

/// Give the first slot with no source and no target, or `None` if all slots are used.
pub fn free_slot(params: &[f32]) -> Option<usize> {
    (0..SLOTS).find(|&slot| {
        value(params, slot_param(slot, SOURCE)) < 0.5
            && value(params, slot_param(slot, TARGET)) < 0.5
    })
}

/// Give the target step of parameter `index`, or `None` if the matrix cannot modulate it.
pub fn target_step(index: usize) -> Option<usize> {
    TARGETS.iter().position(|&t| t == index).map(|n| n + 1)
}

#[cfg(test)]
mod tests {
    use super::super::{CUTOFF, OSCILLATORS, PARAM_COUNT};
    use super::*;

    fn defaults() -> Vec<f32> {
        PARAMS.iter().map(|p| p.default).collect()
    }

    #[test]
    fn wave_cycles_have_their_shapes() {
        let mut params = defaults();
        let mut out = [0.0; 64];
        // Saw: rises over the cycle.
        wave_cycle(&params, 0, &mut out);
        assert!(out[8] < out[32] && out[32] < out[56]);
        // Square: two levels.
        params[osc_param(0, WAVE)] = 1.0;
        wave_cycle(&params, 0, &mut out);
        assert!(out[16] > 0.5 && out[48] < -0.5);
        for osc in 0..OSCILLATORS {
            wave_cycle(&params, osc, &mut out);
            assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 1.5));
        }
    }

    #[test]
    fn filter_curve_follows_cutoff_and_routing() {
        let mut params = defaults();
        params[FILTER1 + FILTER_TYPE] = 1.0; // Low 24
        params[FILTER1 + CUTOFF] = 1_000.0;
        let low = filter_response_db(&params, 100.0, 48_000.0);
        let high = filter_response_db(&params, 8_000.0, 48_000.0);
        assert!(low.abs() < 1.0, "{low}");
        assert!(high < -60.0, "{high}");
        // Ladder and formant give finite curves.
        for step in [7.0, 8.0] {
            params[FILTER1 + FILTER_TYPE] = step;
            assert!(filter_response_db(&params, 500.0, 48_000.0).is_finite());
        }
        // A serial high-pass after the low-pass takes the bass away.
        params[FILTER1 + FILTER_TYPE] = 0.0;
        params[FILTER2 + FILTER_TYPE] = 3.0; // High 12
        params[FILTER2 + CUTOFF] = 500.0;
        assert!(filter_response_db(&params, 50.0, 48_000.0) < -20.0);
        params[FILTER_ROUTING] = 1.0;
        params[FILTER_BALANCE] = 0.0;
        assert!(filter_response_db(&params, 50.0, 48_000.0).abs() < 1.0);
    }

    #[test]
    fn matrix_lists_used_slots_and_free_slots() {
        let mut params = defaults();
        // The defaults use slots 1 to 3 for MPE and aftertouch on the cutoff.
        let used: Vec<_> = modulations(&params).collect();
        assert_eq!(used.len(), 3);
        assert!(used.iter().all(|m| m.target == FILTER1 + CUTOFF));
        assert_eq!(free_slot(&params), Some(3));
        assert_eq!(target_step(FILTER1 + CUTOFF), Some(23));
        assert_eq!(target_step(PARAM_COUNT - 1), None);
        params[slot_param(3, SOURCE)] = 4.0;
        assert_eq!(free_slot(&params), Some(4));
    }

    #[test]
    fn lfo_rate_follows_the_tempo_when_synced() {
        let mut params = defaults();
        assert_eq!(lfo_cycle_hz(&params, 0, 120.0), 5.0);
        params[LFO1 + LFO_SYNC] = 5.0; // one beat
        assert!((lfo_cycle_hz(&params, 0, 120.0) - 2.0).abs() < 1e-6);
        assert!((lfo_value(&params, 0, 0.25) - 1.0).abs() < 1e-5);
    }
}
