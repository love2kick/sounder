//! The conversions between the parameter values, the voice format of the reference and the state
//! text of the plugin.

use sounder_synths::params::{encode_extra, encode_state};

use crate::algorithms::{ALGORITHMS, OPERATORS, Routing, feedback_amount};
use crate::patches::Patch;
use crate::sysex::{NAME_LENGTH, NAME_START, OPERATOR_SIZE, VOICE_SIZE, Voice};
use crate::{PARAM_COUNT, PARAMS, index};

/// Give the parameter changes that put the routing of algorithm step
/// `algorithm` (0 to 31) with the feedback `feedback` (0 to 7) into the
/// matrix and switch the routing to the matrix: (index, value).
pub fn matrix_values(algorithm: f32, feedback: f32) -> Vec<(usize, f32)> {
    let algorithm = &ALGORITHMS[(algorithm.round().max(0.0) as usize).min(31)];
    let routing = Routing::of_algorithm(algorithm, feedback_amount(feedback));
    let mut changes = vec![(index::ROUTING, 1.0)];
    for to in 0..OPERATORS {
        for from in 0..OPERATORS {
            changes.push((index::fm(from + 1, to + 1), routing.amount(from, to)));
        }
        changes.push((index::OUT1 + to, routing.out(to)));
    }
    changes
}

/// Give the parameter index of byte `byte` of a voice, or `None` for a name byte.
fn param_of_byte(byte: usize) -> Option<usize> {
    match byte {
        0..126 => {
            let op = 6 - byte / OPERATOR_SIZE;
            Some(index::op(op, byte % OPERATOR_SIZE))
        }
        126..NAME_START => Some(byte),
        _ => None,
    }
}

/// Give the offset between a byte of the voice format and the parameter value.
fn byte_offset(param: usize) -> f64 {
    if param < 126 && param % index::OP_SIZE == index::DETUNE {
        7.0
    } else if param == index::TRANSPOSE {
        24.0
    } else {
        0.0
    }
}

/// Give the parameter values of a voice. The parameters that a voice does not have get their defaults.
pub fn voice_values(voice: &Voice) -> Vec<f64> {
    let mut values: Vec<f64> = PARAMS.iter().map(|p| p.default).collect();
    for (byte, value) in voice.0.iter().enumerate() {
        if let Some(param) = param_of_byte(byte) {
            values[param] = PARAMS[param].clamp(f64::from(*value) - byte_offset(param));
        }
    }
    values
}

/// Give the voice of parameter values (rounded to the steps of the format) and a name.
pub fn values_voice(values: &[f64], name: &str) -> Voice {
    let mut data = [0; VOICE_SIZE];
    for (byte, slot) in data.iter_mut().enumerate().take(NAME_START) {
        if let Some(param) = param_of_byte(byte) {
            let value = values.get(param).copied().unwrap_or(PARAMS[param].default);
            *slot = (PARAMS[param].clamp(value) + byte_offset(param)).round() as u8;
        }
    }
    let mut voice = Voice(data).clamped();
    voice.set_name(name);
    voice
}

/// Give the extra state of a voice name: the character codes.
pub fn name_state(name: &str) -> [f32; NAME_LENGTH] {
    let mut voice = Voice([0; VOICE_SIZE]);
    voice.set_name(name);
    std::array::from_fn(|i| f32::from(voice.0[NAME_START + i]))
}

/// Read the voice name of the extra state. A state without a name gives an empty name.
pub fn state_name(values: &[f32]) -> String {
    values
        .iter()
        .take(NAME_LENGTH)
        .map(|&v| {
            let byte = v as u8;
            if (32..127).contains(&byte) {
                byte as char
            } else {
                ' '
            }
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Give the state text of a voice: the parameters and the name.
pub fn voice_state(voice: &Voice) -> String {
    encode_state(&PARAMS, &voice_values(voice)) + &encode_extra(&name_state(&voice.name()))
}

/// Give the state text of a patch.
pub fn patch_state(patch: &Patch) -> String {
    voice_state(&patch.voice())
}

/// Read the voice of a state text: the parameters and the name.
///
/// # Errors
///
/// Gives an error if the text is not a synth state.
pub fn state_voice(text: &str) -> Result<Voice, sounder_synths::params::StateError> {
    let params = sounder_synths::Params::new(&PARAMS);
    params.load(text)?;
    let values: Vec<f64> = (0..PARAM_COUNT).map(|i| params.get(i)).collect();
    let mut name = [0.0; NAME_LENGTH];
    sounder_synths::params::decode_extra(text, &mut name);
    Ok(values_voice(&values, &state_name(&name)))
}
