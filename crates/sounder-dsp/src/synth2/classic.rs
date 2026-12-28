//! The change from the classic synth to version 2.

use super::param_table::PARAMS;
use super::params::{
    AMP_ENV, ATTACK, CUTOFF, DECAY, ENV_AMOUNT, FILTER_ENV, FILTER_TYPE, FILTER1, FINE, KEY_TRACK,
    LEVEL, POLYPHONY, RELEASE, RESONANCE, SLOTS, SOURCE, SUSTAIN, TARGET, VELOCITY, VOLUME, WAVE,
    osc_param, slot_param,
};

/// Give the parameter values of synth version 2 with the sound of a classic synth
/// ([`crate::synth`]) with the values `classic`, as close as the two synths allow.
///
/// Missing classic values get their defaults.
pub fn from_classic(classic: &[f32]) -> Vec<f32> {
    use crate::synth as old;
    let c =
        |i: usize| old::PARAMS[i].clamp(classic.get(i).copied().unwrap_or(old::PARAMS[i].default));
    let mut values = crate::param::defaults(&PARAMS);
    let mut set = |index: usize, value: f32| values[index] = PARAMS[index].clamp(value);
    let mix = c(old::OSC2_MIX);
    // The classic waves are saw, square, triangle and sine: the same steps.
    set(osc_param(0, WAVE), c(old::WAVEFORM));
    set(osc_param(1, WAVE), c(old::WAVEFORM));
    set(osc_param(0, LEVEL), 1.0 - mix);
    set(osc_param(1, LEVEL), mix);
    set(osc_param(1, FINE), c(old::DETUNE));
    set(osc_param(2, LEVEL), 0.0);
    set(FILTER1 + FILTER_TYPE, 0.0);
    set(FILTER1 + CUTOFF, c(old::CUTOFF));
    set(FILTER1 + RESONANCE, c(old::RESONANCE));
    set(FILTER1 + KEY_TRACK, 0.0);
    set(FILTER1 + ENV_AMOUNT, c(old::FILTER_ENV));
    set(AMP_ENV + ATTACK, c(old::ATTACK));
    set(AMP_ENV + DECAY, c(old::DECAY));
    set(AMP_ENV + SUSTAIN, c(old::SUSTAIN));
    set(AMP_ENV + RELEASE, c(old::RELEASE));
    set(AMP_ENV + VELOCITY, 0.85);
    set(FILTER_ENV + ATTACK, c(old::ATTACK));
    set(FILTER_ENV + DECAY, c(old::FILTER_DECAY));
    set(FILTER_ENV + SUSTAIN, c(old::FILTER_SUSTAIN));
    set(FILTER_ENV + RELEASE, c(old::RELEASE));
    set(FILTER_ENV + VELOCITY, 0.0);
    set(VOLUME, c(old::VOLUME));
    set(POLYPHONY, 6.0);
    for slot in 0..SLOTS {
        set(slot_param(slot, SOURCE), 0.0);
        set(slot_param(slot, TARGET), 0.0);
    }
    values
}

/// Give the parameter of synth version 2 that takes the role of each classic parameter
/// (for automation and MIDI learn after [`from_classic`]).
pub fn classic_param_map(classic: usize) -> Option<usize> {
    use crate::synth as old;
    Some(match classic {
        old::WAVEFORM => osc_param(0, WAVE),
        old::DETUNE => osc_param(1, FINE),
        old::OSC2_MIX => osc_param(1, LEVEL),
        old::CUTOFF => FILTER1 + CUTOFF,
        old::RESONANCE => FILTER1 + RESONANCE,
        old::FILTER_ENV => FILTER1 + ENV_AMOUNT,
        old::FILTER_DECAY => FILTER_ENV + DECAY,
        old::FILTER_SUSTAIN => FILTER_ENV + SUSTAIN,
        old::ATTACK => AMP_ENV + ATTACK,
        old::DECAY => AMP_ENV + DECAY,
        old::SUSTAIN => AMP_ENV + SUSTAIN,
        old::RELEASE => AMP_ENV + RELEASE,
        old::VOLUME => VOLUME,
        _ => return None,
    })
}
