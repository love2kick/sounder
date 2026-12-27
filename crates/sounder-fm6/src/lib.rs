//! FM6: an FM synth plugin with six operators in the algorithms of the
//! reference and eight operators in a free routing.
//!
//! The reference for the sound and the controls is a six-operator FM synth of
//! the 1980s (see `dev_plan.md`, phase 21). FM6 has:
//!
//! - Six sine operators in the 32 algorithms of the reference, with feedback
//!   ([`algorithms`]).
//! - The routing "Matrix" (phase 110): eight operators with a modulation
//!   level from each operator to each operator (the feedback of an operator
//!   is its modulation of itself) and an output level of each operator. Each
//!   operator plays the sine or a built-in wavetable at a position. A voice
//!   of the reference is the routing "Algorithm" with operators 7 and 8 off.
//! - The Mod kit ([`sounder_synths::kit`]): routes from the LFO, LFOs 2 to 8,
//!   the kit envelopes, the lanes and the controllers to the parameters of
//!   [`MOD_TARGETS`], per voice.
//! - For each operator: ratio or fixed frequency, fine tune, detune, output
//!   level, an envelope with 4 rates and 4 levels, keyboard level and rate
//!   scaling, velocity and amplitude modulation sensitivity.
//! - A pitch envelope, one LFO with 6 waves and a delay, transpose, 16 voices.
//! - The voice format of the reference: the parameters are its values, so a
//!   voice from a SysEx file loads without a conversion ([`sysex`]).
//! - An output with a 12-bit color as an option.
//!
//! [`envelope`] gives the times and the lines of the envelopes for a picture.
//!
//! The levels, rates and scaling curves follow the published emulation in
//! [`tables`].

pub mod algorithms;
pub mod designs;
pub mod envelope;
pub mod patches;
pub mod sysex;
pub mod tables;

use sounder_dsp::silence;
use sounder_dsp::wavetable;
use sounder_dsp::{SmoothedValue, TransportInfo};
use sounder_modkit::{Kit, Source, SourceValues};
use sounder_synths::kit::KitVoices;
use sounder_synths::params::{ParamSpec, encode_extra, encode_state};
use sounder_synths::{
    Expression, Glide, SynthDef, SynthEngine, VoiceAction, VoiceAllocator, VoiceMode, db_to_gain,
    note_frequency, set_smoothed,
};

use crate::algorithms::{
    ALGORITHMS, FreeOperators, OPERATORS, OpWave, Operators, Routing, feedback_amount,
};
use crate::patches::Patch;
use crate::sysex::{NAME_LENGTH, NAME_START, OPERATOR_SIZE, VOICE_SIZE, Voice};
use crate::tables::{FULL_LEVEL, MIN_LEVEL};

/// The plugin ID.
pub const ID: &str = "org.sounder.fm6";

/// The number of voices.
pub const VOICES: usize = 16;

/// The number of parameters.
pub const PARAM_COUNT: usize = 283;

/// The number of parameters of the voice format of the reference (and of
/// FM6 before phase 110).
const VOICE_PARAMS: usize = 152;

/// The parameter indices of FM6, in the order of [`PARAMS`]. The parameter ID is the index + 1.
///
/// The first 145 parameters have the order and the units of the voice format,
/// but operator 1 comes first (the format starts with operator 6).
pub mod index {
    /// The number of parameters of one operator.
    pub const OP_SIZE: usize = 21;

    /// Give the index of parameter `field` (for example [`LEVEL`]) of operator `op` (1 to 8).
    /// Operators 7 and 8 come after the parameters of the voice format.
    pub const fn op(op: usize, field: usize) -> usize {
        if op <= 6 {
            (op - 1) * OP_SIZE + field
        } else {
            OP7 + (op - 7) * OP_SIZE + field
        }
    }

    /// Envelope rate 1 of an operator. Rates 2 to 4 follow.
    pub const RATE1: usize = 0;
    /// Envelope level 1 of an operator. Levels 2 to 4 follow.
    pub const LEVEL1: usize = 4;
    /// The break point of the key level scaling.
    pub const BREAK_POINT: usize = 8;
    /// The key level scaling depth below the break point.
    pub const LEFT_DEPTH: usize = 9;
    /// The key level scaling depth above the break point.
    pub const RIGHT_DEPTH: usize = 10;
    /// The key level scaling curve below the break point.
    pub const LEFT_CURVE: usize = 11;
    /// The key level scaling curve above the break point.
    pub const RIGHT_CURVE: usize = 12;
    /// The keyboard rate scaling.
    pub const RATE_SCALING: usize = 13;
    /// The amplitude modulation sensitivity.
    pub const AMP_MOD_SENS: usize = 14;
    /// The velocity sensitivity.
    pub const VELOCITY_SENS: usize = 15;
    /// The output level.
    pub const LEVEL: usize = 16;
    /// The frequency mode: ratio or fixed.
    pub const MODE: usize = 17;
    /// The coarse frequency.
    pub const COARSE: usize = 18;
    /// The fine frequency.
    pub const FINE: usize = 19;
    /// The detune, -7 to 7.
    pub const DETUNE: usize = 20;

    /// Pitch envelope rate 1. Rates 2 to 4 follow.
    pub const PITCH_RATE1: usize = 126;
    /// Pitch envelope level 1. Levels 2 to 4 follow.
    pub const PITCH_LEVEL1: usize = 130;
    /// The algorithm (step 0 is algorithm 1).
    pub const ALGORITHM: usize = 134;
    /// The feedback, 0 to 7.
    pub const FEEDBACK: usize = 135;
    /// The oscillator key sync: the operator phases start at 0 with each note.
    pub const OSC_SYNC: usize = 136;
    /// The LFO speed.
    pub const LFO_SPEED: usize = 137;
    /// The LFO delay.
    pub const LFO_DELAY: usize = 138;
    /// The LFO pitch modulation depth.
    pub const LFO_PITCH: usize = 139;
    /// The LFO amplitude modulation depth.
    pub const LFO_AMP: usize = 140;
    /// The LFO key sync: the LFO starts again with each note.
    pub const LFO_SYNC: usize = 141;
    /// The LFO wave.
    pub const LFO_WAVE: usize = 142;
    /// The pitch modulation sensitivity.
    pub const PITCH_MOD_SENS: usize = 143;
    /// The transpose in semitones.
    pub const TRANSPOSE: usize = 144;
    /// The voice mode: poly, mono or legato.
    pub const VOICE_MODE: usize = 145;
    /// The glide time in seconds.
    pub const GLIDE: usize = 146;
    /// The pitch bend range in semitones.
    pub const BEND_RANGE: usize = 147;
    /// The pitch modulation depth that the mod wheel adds at full.
    pub const WHEEL_PITCH: usize = 148;
    /// The amplitude modulation depth that the mod wheel adds at full.
    pub const WHEEL_AMP: usize = 149;
    /// The output color: clean or 12-bit.
    pub const OUTPUT: usize = 150;
    /// The volume in dB.
    pub const VOLUME: usize = 151;
    /// The first parameter of operator 7. Operator 8 follows.
    pub const OP7: usize = 152;
    /// The routing: the algorithm of the reference or the free matrix.
    pub const ROUTING: usize = 194;
    /// The wave of operator 1 (see [`crate::OP_WAVES`]). Operators 2 to 8 follow.
    pub const WAVE1: usize = 195;
    /// The position in the table of operator 1, from 0 to 1. Operators 2 to 8 follow.
    pub const SHAPE1: usize = 203;
    /// The first modulation level of the matrix (see [`fm`]).
    pub const MATRIX: usize = 211;
    /// The output level of operator 1 in the matrix. Operators 2 to 8 follow.
    pub const OUT1: usize = 275;

    /// Give the index of the modulation level of operator `to` by operator
    /// `from` (both 1 to 8) in the matrix: the feedback when they are the same.
    pub const fn fm(from: usize, to: usize) -> usize {
        MATRIX + (to - 1) * 8 + from - 1
    }
}

/// Make the names of the parameters of operator `$n`.
macro_rules! op_names {
    ($n:literal) => {
        [
            concat!("Op ", $n, " rate 1"),
            concat!("Op ", $n, " rate 2"),
            concat!("Op ", $n, " rate 3"),
            concat!("Op ", $n, " rate 4"),
            concat!("Op ", $n, " level 1"),
            concat!("Op ", $n, " level 2"),
            concat!("Op ", $n, " level 3"),
            concat!("Op ", $n, " level 4"),
            concat!("Op ", $n, " break point"),
            concat!("Op ", $n, " left depth"),
            concat!("Op ", $n, " right depth"),
            concat!("Op ", $n, " left curve"),
            concat!("Op ", $n, " right curve"),
            concat!("Op ", $n, " rate scaling"),
            concat!("Op ", $n, " amp mod sens"),
            concat!("Op ", $n, " velocity sens"),
            concat!("Op ", $n, " output level"),
            concat!("Op ", $n, " mode"),
            concat!("Op ", $n, " coarse"),
            concat!("Op ", $n, " fine"),
            concat!("Op ", $n, " detune"),
        ]
    };
}

const OP_NAMES: [[&str; index::OP_SIZE]; 8] = [
    op_names!(1),
    op_names!(2),
    op_names!(3),
    op_names!(4),
    op_names!(5),
    op_names!(6),
    op_names!(7),
    op_names!(8),
];

/// Make the names of the modulation levels of operator `$to` by operators 1 to 8.
macro_rules! fm_names {
    ($to:literal) => {
        [
            concat!("FM 1 to ", $to),
            concat!("FM 2 to ", $to),
            concat!("FM 3 to ", $to),
            concat!("FM 4 to ", $to),
            concat!("FM 5 to ", $to),
            concat!("FM 6 to ", $to),
            concat!("FM 7 to ", $to),
            concat!("FM 8 to ", $to),
        ]
    };
}

/// The names of the matrix levels, by the target operator.
const FM_NAMES: [[&str; OPERATORS]; OPERATORS] = [
    fm_names!(1),
    fm_names!(2),
    fm_names!(3),
    fm_names!(4),
    fm_names!(5),
    fm_names!(6),
    fm_names!(7),
    fm_names!(8),
];

/// The names of the wave, shape and output parameters of each operator.
const WAVE_NAMES: [[&str; 3]; OPERATORS] = [
    ["Op 1 wave", "Op 1 shape", "Out 1"],
    ["Op 2 wave", "Op 2 shape", "Out 2"],
    ["Op 3 wave", "Op 3 shape", "Out 3"],
    ["Op 4 wave", "Op 4 shape", "Out 4"],
    ["Op 5 wave", "Op 5 shape", "Out 5"],
    ["Op 6 wave", "Op 6 shape", "Out 6"],
    ["Op 7 wave", "Op 7 shape", "Out 7"],
    ["Op 8 wave", "Op 8 shape", "Out 8"],
];

/// The names of the waves of an operator: the sine, then the built-in tables.
pub const OP_WAVES: [&str; 6] = ["Sine", "Basic", "Harmonics", "Vocal", "Pulse", "Organ"];

const _: () = assert!(OP_WAVES.len() == wavetable::NAMES.len() + 1);

/// The names of the routings.
pub const ROUTINGS: [&str; 2] = ["Algorithm", "Matrix"];

/// The names of the break points 0 to 99 (39 is C3, MIDI note 60).
const NOTE_NAMES: [&str; 100] = [
    "A-1", "A#-1", "B-1", "C0", "C#0", "D0", "D#0", "E0", "F0", "F#0", "G0", "G#0", "A0", "A#0",
    "B0", "C1", "C#1", "D1", "D#1", "E1", "F1", "F#1", "G1", "G#1", "A1", "A#1", "B1", "C2", "C#2",
    "D2", "D#2", "E2", "F2", "F#2", "G2", "G#2", "A2", "A#2", "B2", "C3", "C#3", "D3", "D#3", "E3",
    "F3", "F#3", "G3", "G#3", "A3", "A#3", "B3", "C4", "C#4", "D4", "D#4", "E4", "F4", "F#4", "G4",
    "G#4", "A4", "A#4", "B4", "C5", "C#5", "D5", "D#5", "E5", "F5", "F#5", "G5", "G#5", "A5",
    "A#5", "B5", "C6", "C#6", "D6", "D#6", "E6", "F6", "F#6", "G6", "G#6", "A6", "A#6", "B6", "C7",
    "C#7", "D7", "D#7", "E7", "F7", "F#7", "G7", "G#7", "A7", "A#7", "B7", "C8",
];

const CURVES: [&str; 4] = ["-Lin", "-Exp", "+Exp", "+Lin"];
const ZERO_TO_3: [&str; 4] = ["0", "1", "2", "3"];
const ZERO_TO_7: [&str; 8] = ["0", "1", "2", "3", "4", "5", "6", "7"];
const OFF_ON: [&str; 2] = ["Off", "On"];

/// The names of the LFO waves, in the order of the voice format.
pub const LFO_WAVES: [&str; 6] = ["Triangle", "Saw down", "Saw up", "Square", "Sine", "S&H"];

/// Give the parameter of field `field` of an operator, with the ID 0 (set later).
const fn op_param(name: &'static str, field: usize, op: usize) -> ParamSpec {
    match field {
        0..=3 => ParamSpec::new(0, name, 0.0, 99.0, 99.0, ""),
        4..=6 => ParamSpec::new(0, name, 0.0, 99.0, 99.0, ""),
        7 => ParamSpec::new(0, name, 0.0, 99.0, 0.0, ""),
        8 => ParamSpec::stepped(0, name, &NOTE_NAMES, 39),
        9 | 10 => ParamSpec::new(0, name, 0.0, 99.0, 0.0, ""),
        11 | 12 => ParamSpec::stepped(0, name, &CURVES, 0),
        13 | 15 => ParamSpec::stepped(0, name, &ZERO_TO_7, 0),
        14 => ParamSpec::stepped(0, name, &ZERO_TO_3, 0),
        16 => ParamSpec::new(0, name, 0.0, 99.0, if op == 1 { 99.0 } else { 0.0 }, ""),
        17 => ParamSpec::stepped(0, name, &["Ratio", "Fixed"], 0),
        18 => ParamSpec::new(0, name, 0.0, 31.0, 1.0, ""),
        19 => ParamSpec::new(0, name, 0.0, 99.0, 0.0, ""),
        _ => ParamSpec::new(0, name, -7.0, 7.0, 0.0, ""),
    }
}

/// The parameters after the operators, with the ID 0 (set later).
const GLOBAL_PARAMS: [ParamSpec; VOICE_PARAMS - 126] = [
    ParamSpec::new(0, "Pitch rate 1", 0.0, 99.0, 99.0, ""),
    ParamSpec::new(0, "Pitch rate 2", 0.0, 99.0, 99.0, ""),
    ParamSpec::new(0, "Pitch rate 3", 0.0, 99.0, 99.0, ""),
    ParamSpec::new(0, "Pitch rate 4", 0.0, 99.0, 99.0, ""),
    ParamSpec::new(0, "Pitch level 1", 0.0, 99.0, 50.0, ""),
    ParamSpec::new(0, "Pitch level 2", 0.0, 99.0, 50.0, ""),
    ParamSpec::new(0, "Pitch level 3", 0.0, 99.0, 50.0, ""),
    ParamSpec::new(0, "Pitch level 4", 0.0, 99.0, 50.0, ""),
    ParamSpec::stepped(0, "Algorithm", &algorithms::NAMES, 0),
    ParamSpec::stepped(0, "Feedback", &ZERO_TO_7, 0),
    ParamSpec::stepped(0, "Osc key sync", &OFF_ON, 1),
    ParamSpec::new(0, "LFO speed", 0.0, 99.0, 35.0, ""),
    ParamSpec::new(0, "LFO delay", 0.0, 99.0, 0.0, ""),
    ParamSpec::new(0, "LFO pitch depth", 0.0, 99.0, 0.0, ""),
    ParamSpec::new(0, "LFO amp depth", 0.0, 99.0, 0.0, ""),
    ParamSpec::stepped(0, "LFO key sync", &OFF_ON, 1),
    ParamSpec::stepped(0, "LFO wave", &LFO_WAVES, 0),
    ParamSpec::stepped(0, "Pitch mod sens", &ZERO_TO_7, 3),
    ParamSpec::new(0, "Transpose", -24.0, 24.0, 0.0, "st"),
    ParamSpec::stepped(0, "Voice mode", &VoiceMode::NAMES, 0),
    ParamSpec::new(0, "Glide", 0.0, 2.0, 0.0, "s"),
    ParamSpec::new(0, "Bend range", 0.0, 12.0, 2.0, "st"),
    ParamSpec::new(0, "Wheel to pitch", 0.0, 99.0, 50.0, ""),
    ParamSpec::new(0, "Wheel to amp", 0.0, 99.0, 0.0, ""),
    ParamSpec::stepped(0, "Output", &["Clean", "12-bit"], 0),
    ParamSpec::new(0, "Volume", -48.0, 6.0, -12.0, "dB"),
];

/// Make the parameter list: operators 1 to 6, the other parameters of the
/// voice format, operators 7 and 8, the routing, the waves, the matrix and
/// the outputs. The ID is the index + 1.
const fn build_params() -> [ParamSpec; PARAM_COUNT] {
    let mut out = [ParamSpec::new(0, "", 0.0, 0.0, 0.0, ""); PARAM_COUNT];
    let mut op = 0;
    while op < OPERATORS {
        let mut field = 0;
        while field < index::OP_SIZE {
            out[index::op(op + 1, field)] = op_param(OP_NAMES[op][field], field, op + 1);
            field += 1;
        }
        let [wave, shape, level] = WAVE_NAMES[op];
        out[index::WAVE1 + op] = ParamSpec::stepped(0, wave, &OP_WAVES, 0);
        out[index::SHAPE1 + op] = ParamSpec::new(0, shape, 0.0, 1.0, 0.0, "%");
        let default = if op == 0 { 1.0 } else { 0.0 };
        out[index::OUT1 + op] = ParamSpec::new(0, level, 0.0, 1.0, default, "%");
        let mut from = 0;
        while from < OPERATORS {
            let name = FM_NAMES[op][from];
            out[index::fm(from + 1, op + 1)] = ParamSpec::new(0, name, 0.0, 1.0, 0.0, "%");
            from += 1;
        }
        op += 1;
    }
    let mut i = 0;
    while i < GLOBAL_PARAMS.len() {
        out[126 + i] = GLOBAL_PARAMS[i];
        i += 1;
    }
    out[index::ROUTING] = ParamSpec::stepped(0, "Routing", &ROUTINGS, 0);
    let mut i = 0;
    while i < PARAM_COUNT {
        out[i].id = i as u32 + 1;
        i += 1;
    }
    out
}

/// The parameters of FM6. The IDs never change: projects and presets save them.
pub static PARAMS: [ParamSpec; PARAM_COUNT] = build_params();

/// The number of the first LFO of the Mod kit (LFO 2): LFO 1 is the LFO of the synth.
pub const FIRST_KIT_LFO: usize = 1;

/// The number of the first envelope of the Mod kit: all envelopes of the kit
/// are DAHDSR envelopes (the operator envelopes are not sources).
pub const FIRST_KIT_ENVELOPE: usize = 0;

/// The parameters that the routes of the Mod kit can modulate: the output
/// levels and the shapes of the operators, the matrix levels and the outputs.
pub static MOD_TARGETS: [usize; 4 * OPERATORS + OPERATORS * OPERATORS] = mod_targets();

/// Make [`MOD_TARGETS`].
const fn mod_targets() -> [usize; 4 * OPERATORS + OPERATORS * OPERATORS] {
    let mut out = [0; 4 * OPERATORS + OPERATORS * OPERATORS];
    let mut op = 0;
    while op < OPERATORS {
        out[op] = index::op(op + 1, index::LEVEL);
        out[OPERATORS + op] = index::SHAPE1 + op;
        out[2 * OPERATORS + op] = index::OUT1 + op;
        out[3 * OPERATORS + op] = index::op(op + 1, index::FINE);
        op += 1;
    }
    let mut cell = 0;
    while cell < OPERATORS * OPERATORS {
        out[4 * OPERATORS + cell] = index::MATRIX + cell;
        cell += 1;
    }
    out
}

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

/// The plugin description of FM6.
pub struct Fm6;

impl SynthDef for Fm6 {
    const ID: &'static str = ID;
    const NAME: &'static str = "FM6";
    const VERSION: &'static str = "1.0.0";
    const DESCRIPTION: &'static str = "A six-operator FM synth.";
    const PARAMS: &'static [ParamSpec] = &PARAMS;
    const GROUPS: &'static [(usize, &'static str)] = &[
        (0, "Operator 1"),
        (21, "Operator 2"),
        (42, "Operator 3"),
        (63, "Operator 4"),
        (84, "Operator 5"),
        (105, "Operator 6"),
        (126, "Pitch envelope"),
        (134, "Algorithm"),
        (137, "LFO"),
        (144, "Voice"),
        (150, "Output"),
        (index::OP7, "Operator 7"),
        (index::OP7 + index::OP_SIZE, "Operator 8"),
        (index::ROUTING, "Routing"),
        (index::WAVE1, "Waves"),
        (index::MATRIX, "Matrix"),
        (index::OUT1, "Outputs"),
    ];
    const EXTRA_STATE: usize = NAME_LENGTH;
    const KIT: bool = true;
    type Engine = Fm6Engine;

    fn engine(sample_rate: f32) -> Fm6Engine {
        Fm6Engine::new(sample_rate)
    }
}

/// The number of frames between two updates of the envelopes, pitches and gains.
const CONTROL_FRAMES: usize = 16;

/// The output gain of a voice before the volume.
const OUTPUT_GAIN: f32 = 0.5;

/// The largest pitch change of the LFO in octaves (depth 99, sensitivity 7).
const MAX_LFO_PITCH: f32 = 1.0;

/// The largest amplitude modulation in level steps (depth 99, sensitivity 3): 42 dB.
const MAX_LFO_AMP: f32 = 1792.0;

/// The level below which a released carrier is silent: about -80 dB.
const SILENT_LEVEL: f32 = FULL_LEVEL - 13.3 * 256.0;

/// The time of the volume ramp in seconds.
const RAMP_SECONDS: f32 = 0.02;

/// The quantization step of the 12-bit output.
const TWELVE_BIT_STEP: f32 = 1.0 / 2048.0;

/// The envelope of one operator: four stages in level steps (see [`tables`]).
#[derive(Debug, Clone, Copy)]
struct OpEnvelope {
    level: f32,
    /// The stage 0 to 3. Stage 2 holds at level 3 while the key is down.
    stage: usize,
    held: bool,
}

impl Default for OpEnvelope {
    fn default() -> Self {
        Self {
            level: MIN_LEVEL,
            stage: 3,
            held: false,
        }
    }
}

impl OpEnvelope {
    fn gate_on(&mut self) {
        self.stage = 0;
        self.held = true;
    }

    fn gate_off(&mut self) {
        self.stage = 3;
        self.held = false;
    }

    /// Move the envelope for `seconds` to the targets with the speeds of the stages.
    fn advance(&mut self, targets: &[f32; 4], speeds: &[f32; 4], seconds: f32) {
        let target = targets[self.stage];
        if target > self.level {
            // A rising stage jumps to the start level and then slows down near the top.
            self.level = self.level.max(tables::ATTACK_START.min(target));
            self.level += speeds[self.stage] * seconds * tables::attack_factor(self.level);
            if self.level < target {
                return;
            }
        } else if target < self.level {
            self.level -= speeds[self.stage] * seconds;
            if self.level > target {
                return;
            }
        }
        self.level = target;
        if self.held && self.stage < 2 {
            self.stage += 1;
        }
    }

    /// Tell if the envelope is released and silent.
    fn is_silent(&self) -> bool {
        !self.held && self.level <= SILENT_LEVEL
    }
}

/// The pitch envelope of one voice, in octaves.
#[derive(Debug, Clone, Copy, Default)]
struct PitchEnvelope {
    octaves: f32,
    stage: usize,
    held: bool,
}

impl PitchEnvelope {
    fn gate_on(&mut self, start: f32) {
        self.octaves = start;
        self.stage = 0;
        self.held = true;
    }

    fn gate_off(&mut self) {
        self.stage = 3;
        self.held = false;
    }

    fn advance(&mut self, targets: &[f32; 4], speeds: &[f32; 4], seconds: f32) {
        let target = targets[self.stage];
        let step = speeds[self.stage] * seconds;
        if (target - self.octaves).abs() > step {
            self.octaves += step.copysign(target - self.octaves);
            return;
        }
        self.octaves = target;
        if self.held && self.stage < 2 {
            self.stage += 1;
        }
    }
}

/// The settings of one operator of a voice that come from the parameters, the key and the velocity.
#[derive(Debug, Clone, Copy, Default)]
struct OpSettings {
    targets: [f32; 4],
    speeds: [f32; 4],
    /// The frequency factor (ratio mode) or the frequency in Hz (fixed mode), with the detune.
    frequency: f32,
    fixed: bool,
    amp_mod: f32,
}

/// One voice.
#[derive(Debug, Clone, Copy)]
struct FmVoice {
    active: bool,
    key: u8,
    velocity: f32,
    glide: Glide,
    /// The six operators of the algorithms of the reference.
    operators: Operators,
    /// The eight operators of the free routing.
    free: FreeOperators,
    envelopes: [OpEnvelope; OPERATORS],
    pitch: PitchEnvelope,
    settings: [OpSettings; OPERATORS],
    /// The parameter generation of the settings.
    generation: u32,
    /// The gains of the operators at the end of the last control block.
    gains: [f32; OPERATORS],
    /// A random value from -1 to 1 for each note (a source of the Mod kit).
    random: f32,
    /// Tells if the Mod kit must start the modulators of the voice.
    kit_start: bool,
    /// Tells if the Mod kit must release the modulators of the voice.
    kit_release: bool,
}

impl Default for FmVoice {
    fn default() -> Self {
        Self {
            active: false,
            key: 60,
            velocity: 1.0,
            glide: Glide::new(60.0),
            operators: Operators::default(),
            free: FreeOperators::default(),
            envelopes: [OpEnvelope::default(); OPERATORS],
            pitch: PitchEnvelope::default(),
            settings: [OpSettings::default(); OPERATORS],
            generation: u32::MAX,
            gains: [0.0; OPERATORS],
            random: 0.0,
            kit_start: false,
            kit_release: false,
        }
    }
}

/// The LFO of the synth: one for all voices, as in the reference.
#[derive(Debug, Clone, Copy, Default)]
struct GlobalLfo {
    phase: f32,
    /// The time since the last note start in seconds, for the delay.
    time: f32,
    random: f32,
    seed: u32,
}

impl GlobalLfo {
    /// Advance by `seconds` and give the bipolar value (-1 to 1) and the delay gain (0 to 1).
    fn advance(&mut self, values: &[f32; PARAM_COUNT], seconds: f32) -> (f32, f32) {
        let frequency = tables::lfo_frequency(values[index::LFO_SPEED]);
        let phase = self.phase + frequency * seconds;
        if phase >= 1.0 {
            self.seed = self
                .seed
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            self.random = (self.seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
        }
        self.phase = phase.fract();
        self.time += seconds;
        let p = self.phase;
        let value = match values[index::LFO_WAVE].round() as usize {
            0 => 1.0 - 4.0 * (p - 0.5).abs(),
            1 => 1.0 - 2.0 * p,
            2 => 2.0 * p - 1.0,
            3 => {
                if p < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            4 => algorithms::sine(p),
            _ => self.random,
        };
        let delay = tables::lfo_delay(values[index::LFO_DELAY]);
        let gain = if delay <= 0.0 {
            1.0
        } else {
            ((self.time - delay) / delay).clamp(0.0, 1.0)
        };
        (value, gain)
    }

    fn note_start(&mut self, sync: bool) {
        self.time = 0.0;
        if sync {
            // The triangle and the sine start at 0 and go up.
            self.phase = 0.75;
        }
    }
}

/// The sound engine of FM6.
pub struct Fm6Engine {
    sample_rate: f32,
    values: [f32; PARAM_COUNT],
    /// Goes up at each parameter change: the voices then calculate their settings again.
    generation: u32,
    voices: [FmVoice; VOICES],
    allocator: VoiceAllocator<VOICES>,
    expression: Expression,
    lfo: GlobalLfo,
    volume: SmoothedValue,
    name: [f32; NAME_LENGTH],
    /// The Mod kit of the voices.
    kit: KitVoices<VOICES, PARAM_COUNT>,
    /// The parameter values of each voice with the modulation of the Mod kit.
    voice_values: Box<[[f32; PARAM_COUNT]; VOICES]>,
    /// The LFO value of the last control block with its delay (a source of the Mod kit).
    lfo_value: f32,
    /// The release velocity of each key (0 to 1).
    release_velocity: [f32; 128],
    /// The state of the random numbers of the notes.
    seed: u32,
}

/// The routing of one control block: what all voices share.
struct BlockRouting {
    /// Tells if the voices use the free routing (the matrix, or an
    /// algorithm with a wave that is not the sine).
    free: bool,
    /// The free routing (the matrix, or the algorithm as a matrix).
    routing: Routing,
    /// The waves of the operators.
    waves: [OpWave<'static>; OPERATORS],
    /// Tells if each voice has its own routing (a Mod kit route on the matrix).
    voice_routing: bool,
    /// Tells if each voice has its own waves (a Mod kit route on a shape).
    voice_waves: bool,
    /// Tells if each voice calculates its settings in each block (a Mod kit
    /// route on a level or a fine tune).
    voice_settings: bool,
}

/// Give the free routing of the matrix parameters of `values`.
fn matrix_routing(values: &[f32; PARAM_COUNT]) -> Routing {
    let amounts =
        std::array::from_fn(|to| std::array::from_fn(|from| values[index::fm(from + 1, to + 1)]));
    Routing::new(amounts, std::array::from_fn(|op| values[index::OUT1 + op]))
}

/// Give the waves of the operators of `values`.
fn op_waves(values: &[f32; PARAM_COUNT]) -> [OpWave<'static>; OPERATORS] {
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
    /// Make the engine with the default parameters.
    pub fn new(sample_rate: f32) -> Self {
        algorithms::sine_table();
        // The audio thread reads the built-in tables: make them here.
        wavetable::tables();
        let values: [f32; PARAM_COUNT] = std::array::from_fn(|i| PARAMS[i].default as f32);
        Self {
            sample_rate,
            values,
            generation: 0,
            voices: [FmVoice::default(); VOICES],
            allocator: VoiceAllocator::new(VoiceMode::Poly, 1),
            expression: Expression::default(),
            lfo: GlobalLfo {
                seed: 1,
                ..GlobalLfo::default()
            },
            volume: SmoothedValue::new(
                db_to_gain(values[index::VOLUME]),
                SmoothedValue::ramp_samples_for(RAMP_SECONDS, sample_rate),
            ),
            name: [0.0; NAME_LENGTH],
            kit: KitVoices::new(FIRST_KIT_LFO, FIRST_KIT_ENVELOPE),
            voice_values: Box::new([values; VOICES]),
            lfo_value: 0.0,
            release_velocity: [0.5; 128],
            seed: 0xf8_5eed,
        }
    }

    /// Give the number of voices that play or release a note.
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    fn silent(&self) -> bool {
        self.voices.iter().all(|v| !v.active)
    }

    /// Run a call of the voice allocator and do its actions (at most one for each voice).
    fn allocate(
        &mut self,
        call: impl FnOnce(&mut VoiceAllocator<VOICES>, &mut dyn FnMut(VoiceAction)),
    ) {
        let mut actions = [None; VOICES];
        let mut count = 0;
        call(&mut self.allocator, &mut |action| {
            if count < VOICES {
                actions[count] = Some(action);
                count += 1;
            }
        });
        for action in actions.into_iter().flatten() {
            self.apply(action);
        }
    }

    fn apply(&mut self, action: VoiceAction) {
        match action {
            VoiceAction::Start {
                voice,
                key,
                velocity,
                retrigger,
                ..
            } => self.start_voice(voice, key, velocity, retrigger),
            VoiceAction::Release { voice } => {
                let voice = &mut self.voices[voice];
                for envelope in &mut voice.envelopes {
                    envelope.gate_off();
                }
                voice.pitch.gate_off();
                voice.kit_release = true;
            }
        }
    }

    fn start_voice(&mut self, index: usize, key: u8, velocity: f32, retrigger: bool) {
        let v = &self.values;
        let glide = v[index::GLIDE];
        let sync = v[index::OSC_SYNC] >= 0.5;
        let start_pitch = tables::pitch_level(v[index::PITCH_LEVEL1 + 3]);
        let sample_rate = self.sample_rate;
        let voice = &mut self.voices[index];
        if voice.active {
            voice.glide.set_target(f32::from(key), glide, sample_rate);
        } else {
            voice.glide.jump(f32::from(key));
        }
        voice.key = key;
        voice.velocity = velocity;
        // The key and the velocity change the settings.
        voice.generation = self.generation.wrapping_sub(1);
        if retrigger || !voice.active {
            if sync {
                voice.operators = Operators::default();
                voice.free = FreeOperators::default();
            }
            for envelope in &mut voice.envelopes {
                envelope.gate_on();
            }
            voice.pitch.gate_on(start_pitch);
            self.seed = self
                .seed
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            voice.random = (self.seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
            voice.kit_start = true;
            voice.kit_release = false;
        }
        voice.active = true;
    }

    /// Calculate the operator settings of a voice from the parameters, its key and its velocity.
    fn update_settings(values: &[f32; PARAM_COUNT], voice: &mut FmVoice) {
        let key = voice.key;
        for (op, settings) in voice.settings.iter_mut().enumerate() {
            let p = |field: usize| values[index::op(op + 1, field)];
            let curves = [
                p(index::LEFT_CURVE).round() as u8,
                p(index::RIGHT_CURVE).round() as u8,
            ];
            let key_scaling = tables::key_level_scaling(
                key,
                p(index::BREAK_POINT),
                [p(index::LEFT_DEPTH), p(index::RIGHT_DEPTH)],
                curves,
            );
            let level = tables::operator_level(
                p(index::LEVEL),
                key_scaling,
                tables::velocity_level(voice.velocity, p(index::VELOCITY_SENS).round()),
            );
            let rate_scaling = tables::key_rate_scaling(key, p(index::RATE_SCALING).round());
            for stage in 0..4 {
                settings.targets[stage] = tables::envelope_target(p(index::LEVEL1 + stage), level);
                settings.speeds[stage] =
                    tables::envelope_speed(p(index::RATE1 + stage), rate_scaling);
            }
            let detune = (p(index::DETUNE).round() * tables::DETUNE_STEP).exp2();
            settings.fixed = p(index::MODE) >= 0.5;
            settings.frequency = detune
                * if settings.fixed {
                    tables::fixed_frequency(p(index::COARSE), p(index::FINE))
                } else {
                    tables::ratio(p(index::COARSE), p(index::FINE))
                };
            settings.amp_mod = tables::amp_mod_sensitivity(p(index::AMP_MOD_SENS));
        }
    }

    /// Give the routing of the current control block.
    fn block_routing(&self) -> BlockRouting {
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

    /// Run the Mod kit for the active voices for the next control block of `seconds`.
    fn update_kit(&mut self, transport: &TransportInfo, seconds: f32) {
        let Self {
            kit,
            voices,
            voice_values,
            values,
            expression,
            lfo_value,
            release_velocity,
            ..
        } = self;
        for (n, voice) in voices.iter_mut().enumerate() {
            if std::mem::take(&mut voice.kit_start) {
                kit.start(n);
            }
            if std::mem::take(&mut voice.kit_release) {
                kit.release(n);
            }
            if !voice.active || !kit.is_on() {
                continue;
            }
            kit.run(n, transport, seconds, |sources: &mut SourceValues| {
                let mut set = |source: Source, value: f32| sources[source.index()] = value;
                set(Source::Lfo(0), *lfo_value);
                set(Source::Velocity, voice.velocity);
                set(
                    Source::ReleaseVelocity,
                    release_velocity[usize::from(voice.key)],
                );
                set(Source::Key, (f32::from(voice.key) - 64.0) / 64.0);
                set(Source::ModWheel, expression.modulation);
                set(Source::PitchBend, expression.bend);
                set(Source::Aftertouch, expression.pressure);
                set(Source::Random, voice.random);
            });
            kit.values(n, &PARAMS, values, &mut voice_values[n]);
        }
    }

    /// Add the voices for `out.len()` frames (at most [`CONTROL_FRAMES`]) to `out`.
    /// `transport` is the transport at the first frame.
    fn render_block(&mut self, out: &mut [f32], transport: &TransportInfo) {
        let frames = out.len();
        let seconds = frames as f32 / self.sample_rate;
        let (lfo, lfo_gain) = self.lfo.advance(&self.values, seconds);
        self.lfo_value = lfo * lfo_gain;
        self.update_kit(transport, seconds);
        if silence::skips() && self.silent() {
            return;
        }
        let block = self.block_routing();
        let kit_on = self.kit.is_on();
        let v = &self.values;
        let algorithm = &ALGORITHMS[(v[index::ALGORITHM].round() as usize).min(31)];
        let feedback = feedback_amount(v[index::FEEDBACK]);
        let wheel = self.expression.modulation;
        let pitch_depth = (v[index::LFO_PITCH] + wheel * v[index::WHEEL_PITCH]).min(99.0) / 99.0;
        let amp_depth = (v[index::LFO_AMP] + wheel * v[index::WHEEL_AMP]).min(99.0) / 99.0;
        let lfo_octaves = lfo
            * lfo_gain
            * pitch_depth
            * tables::pitch_mod_sensitivity(v[index::PITCH_MOD_SENS])
            * MAX_LFO_PITCH;
        // The amplitude modulation goes from 0 (LFO at -1) to full (LFO at 1).
        let attenuation = 0.5 * (lfo + 1.0) * lfo_gain * amp_depth * MAX_LFO_AMP;
        let semitones = v[index::TRANSPOSE] + self.expression.bend * v[index::BEND_RANGE];
        let pitch_targets: [f32; 4] =
            std::array::from_fn(|i| tables::pitch_level(v[index::PITCH_LEVEL1 + i]));
        let pitch_speeds: [f32; 4] =
            std::array::from_fn(|i| tables::pitch_speed(v[index::PITCH_RATE1 + i]));
        // The algorithms of the reference have six operators.
        let operators = if block.free { OPERATORS } else { 6 };
        let rate = self.sample_rate;
        let table = algorithms::sine_table();
        for (number, voice) in self.voices.iter_mut().enumerate() {
            if !voice.active {
                continue;
            }
            let values = if kit_on {
                &self.voice_values[number]
            } else {
                v
            };
            if voice.generation != self.generation || block.voice_settings {
                voice.generation = self.generation;
                Self::update_settings(values, voice);
            }
            let mut note = voice.glide.current();
            for _ in 0..frames {
                note = voice.glide.next_note();
            }
            voice.pitch.advance(&pitch_targets, &pitch_speeds, seconds);
            let key_note = note + semitones + 12.0 * (voice.pitch.octaves + lfo_octaves);
            let key_frequency = note_frequency(key_note);
            let mut increments = [0.0; OPERATORS];
            let mut gains = [0.0; OPERATORS];
            for op in 0..operators {
                let settings = &voice.settings[op];
                let frequency = if settings.fixed {
                    settings.frequency
                } else {
                    key_frequency * settings.frequency
                };
                increments[op] = (frequency / rate).min(0.5);
                let envelope = &mut voice.envelopes[op];
                envelope.advance(&settings.targets, &settings.speeds, seconds);
                let level = envelope.level - settings.amp_mod * attenuation;
                gains[op] = ((level - FULL_LEVEL) / 256.0).exp2();
            }
            // The gains move in a line from the last block to this block.
            let start = voice.gains;
            let step = 1.0 / frames as f32;
            let mut carriers = if block.free {
                let routing = if block.voice_routing {
                    &matrix_routing(values)
                } else {
                    &block.routing
                };
                let waves = if block.voice_waves {
                    &op_waves(values)
                } else {
                    &block.waves
                };
                for (frame, sample) in out.iter_mut().enumerate() {
                    let t = (frame + 1) as f32 * step;
                    let current: [f32; OPERATORS] =
                        std::array::from_fn(|op| start[op] + (gains[op] - start[op]) * t);
                    *sample += voice
                        .free
                        .next(table, routing, waves, &increments, &current);
                }
                routing.carriers()
            } else {
                let increments: [f32; 6] = std::array::from_fn(|op| increments[op]);
                for (frame, sample) in out.iter_mut().enumerate() {
                    let t = (frame + 1) as f32 * step;
                    let current: [f32; 6] =
                        std::array::from_fn(|op| start[op] + (gains[op] - start[op]) * t);
                    *sample +=
                        voice
                            .operators
                            .next(table, algorithm, &increments, &current, feedback);
                }
                algorithm.carriers
            };
            voice.gains = gains;
            let mut silent = true;
            while carriers != 0 {
                let op = carriers.trailing_zeros() as usize;
                silent &= voice.envelopes[op].is_silent();
                carriers &= carriers - 1;
            }
            if silent {
                voice.active = false;
                voice.gains = [0.0; OPERATORS];
                self.allocator.voice_ended(number);
            }
        }
    }
}

impl SynthEngine for Fm6Engine {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(slot) = self.values.get_mut(index) else {
            return;
        };
        if *slot == value {
            return;
        }
        *slot = value;
        self.generation = self.generation.wrapping_add(1);
        match index {
            index::VOLUME => {
                let silent = self.silent();
                set_smoothed(&mut self.volume, db_to_gain(value), silent);
            }
            index::VOICE_MODE => {
                let mode = VoiceMode::from_step(value);
                self.allocate(|allocator, out| allocator.configure(mode, 1, &mut &mut *out));
            }
            _ => {}
        }
    }

    fn note_on(&mut self, key: u8, velocity: f32) {
        self.lfo.note_start(self.values[index::LFO_SYNC] >= 0.5);
        self.allocate(|allocator, out| allocator.note_on(key, velocity, &mut &mut *out));
    }

    fn note_off(&mut self, key: u8) {
        self.allocate(|allocator, out| allocator.note_off(key, &mut &mut *out));
    }

    fn set_release_velocity(&mut self, key: u8, velocity: f32) {
        self.release_velocity[usize::from(key & 127)] = velocity;
    }

    fn swap_kit(&mut self, kit: &mut Kit) {
        self.kit.swap(kit);
        let values = self.values;
        self.voice_values.fill(values);
    }

    fn set_expression(&mut self, expression: &Expression) {
        self.expression = *expression;
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], transport: &TransportInfo) {
        left.fill(0.0);
        for (n, block) in left.chunks_mut(CONTROL_FRAMES).enumerate() {
            let now = transport.advanced((n * CONTROL_FRAMES) as u32);
            self.render_block(block, &now);
        }
        if silence::skips() && self.silent() && left.iter().all(|&l| l == 0.0) {
            self.volume.skip(left.len());
            left.fill(0.0);
            right.fill(0.0);
            return;
        }
        let crush = self.values[index::OUTPUT] >= 0.5;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let mut sample = *l * OUTPUT_GAIN * self.volume.next_value();
            if crush {
                sample = (sample / TWELVE_BIT_STEP).round() * TWELVE_BIT_STEP;
            }
            *l = sample;
            *r = sample;
        }
    }

    fn reset(&mut self) {
        for voice in &mut self.voices {
            *voice = FmVoice::default();
        }
        self.allocator.clear();
    }

    fn extra_state(&self) -> &[f32] {
        &self.name
    }

    fn load_extra_state(&mut self, values: &[f32]) {
        for (slot, value) in self.name.iter_mut().zip(values) {
            *slot = *value;
        }
    }
}

#[cfg(test)]
mod tests;
