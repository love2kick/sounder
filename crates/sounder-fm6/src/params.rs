//! The parameters of FM6: their indices, their list and the targets of the Mod kit.

use sounder_dsp::wavetable;
use sounder_synths::VoiceMode;
use sounder_synths::params::ParamSpec;

use crate::algorithms::{self, OPERATORS};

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
        0..=3 => ParamSpec::new(0, name, 0.0, 99.0, 99.0, "").gentle(),
        4..=6 => ParamSpec::new(0, name, 0.0, 99.0, 99.0, "").gentle(),
        7 => ParamSpec::new(0, name, 0.0, 99.0, 0.0, "").gentle(),
        8 => ParamSpec::stepped(0, name, &NOTE_NAMES, 39),
        9 | 10 => ParamSpec::new(0, name, 0.0, 99.0, 0.0, "").gentle(),
        11 | 12 => ParamSpec::stepped(0, name, &CURVES, 0),
        13 | 15 => ParamSpec::stepped(0, name, &ZERO_TO_7, 0),
        14 => ParamSpec::stepped(0, name, &ZERO_TO_3, 0),
        16 => ParamSpec::new(0, name, 0.0, 99.0, if op == 1 { 99.0 } else { 0.0 }, "").kept(),
        17 => ParamSpec::stepped(0, name, &["Ratio", "Fixed"], 0),
        18 => ParamSpec::new(0, name, 0.0, 31.0, 1.0, "").kept(),
        19 => ParamSpec::new(0, name, 0.0, 99.0, 0.0, "").kept(),
        _ => ParamSpec::new(0, name, -7.0, 7.0, 0.0, "").kept(),
    }
}

/// The parameters after the operators, with the ID 0 (set later).
const GLOBAL_PARAMS: [ParamSpec; VOICE_PARAMS - 126] = [
    ParamSpec::new(0, "Pitch rate 1", 0.0, 99.0, 99.0, "").gentle(),
    ParamSpec::new(0, "Pitch rate 2", 0.0, 99.0, 99.0, "").gentle(),
    ParamSpec::new(0, "Pitch rate 3", 0.0, 99.0, 99.0, "").gentle(),
    ParamSpec::new(0, "Pitch rate 4", 0.0, 99.0, 99.0, "").gentle(),
    ParamSpec::new(0, "Pitch level 1", 0.0, 99.0, 50.0, "").kept(),
    ParamSpec::new(0, "Pitch level 2", 0.0, 99.0, 50.0, "").kept(),
    ParamSpec::new(0, "Pitch level 3", 0.0, 99.0, 50.0, "").kept(),
    ParamSpec::new(0, "Pitch level 4", 0.0, 99.0, 50.0, "").kept(),
    ParamSpec::stepped(0, "Algorithm", &algorithms::NAMES, 0),
    ParamSpec::stepped(0, "Feedback", &ZERO_TO_7, 0),
    ParamSpec::stepped(0, "Osc key sync", &OFF_ON, 1),
    ParamSpec::new(0, "LFO speed", 0.0, 99.0, 35.0, ""),
    ParamSpec::new(0, "LFO delay", 0.0, 99.0, 0.0, "").gentle(),
    ParamSpec::new(0, "LFO pitch depth", 0.0, 99.0, 0.0, "").kept(),
    ParamSpec::new(0, "LFO amp depth", 0.0, 99.0, 0.0, "").gentle(),
    ParamSpec::stepped(0, "LFO key sync", &OFF_ON, 1),
    ParamSpec::stepped(0, "LFO wave", &LFO_WAVES, 0),
    ParamSpec::stepped(0, "Pitch mod sens", &ZERO_TO_7, 3),
    ParamSpec::new(0, "Transpose", -24.0, 24.0, 0.0, "st").kept(),
    ParamSpec::stepped(0, "Voice mode", &VoiceMode::NAMES, 0),
    ParamSpec::new(0, "Glide", 0.0, 2.0, 0.0, "s").gentle(),
    ParamSpec::new(0, "Bend range", 0.0, 12.0, 2.0, "st").kept(),
    ParamSpec::new(0, "Wheel to pitch", 0.0, 99.0, 50.0, "").kept(),
    ParamSpec::new(0, "Wheel to amp", 0.0, 99.0, 0.0, "").gentle(),
    ParamSpec::stepped(0, "Output", &["Clean", "12-bit"], 0),
    ParamSpec::new(0, "Volume", -48.0, 6.0, -12.0, "dB").kept(),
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
        out[index::OUT1 + op] = ParamSpec::new(0, level, 0.0, 1.0, default, "%").gentle();
        let mut from = 0;
        while from < OPERATORS {
            let name = FM_NAMES[op][from];
            out[index::fm(from + 1, op + 1)] = ParamSpec::new(0, name, 0.0, 1.0, 0.0, "%").gentle();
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
