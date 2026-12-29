//! The parameters of Workstation: their indices, their list and the targets of the Mod kit.

use sounder_dsp::LfoShape;
use sounder_dsp::filter::FILTER_TYPES;
use sounder_synths::params::ParamSpec;

use crate::effects::{EFFECT_TYPES, ROUTINGS};
use crate::programs::TIMBRE_STEPS;
use crate::samples::SAMPLE_STEPS;

/// The number of timbres of a combi.
pub const TIMBRES: usize = 8;

/// The steps of the voice count parameter.
pub const VOICE_COUNTS: [usize; 5] = [16, 24, 32, 48, 64];

/// The parameter indices of Workstation, in the order of [`PARAMS`]. The parameter ID is the index + 1.
pub mod index {
    /// Single (one oscillator) or double (two oscillators).
    pub const OSC_MODE: usize = 0;
    /// The multisample of oscillator 1.
    pub const OSC1_SAMPLE: usize = 1;
    /// The level of oscillator 1 in dB.
    pub const OSC1_LEVEL: usize = 2;
    /// The octave of oscillator 1.
    pub const OSC1_OCTAVE: usize = 3;
    /// The transpose of oscillator 1 in semitones.
    pub const OSC1_TUNE: usize = 4;
    /// The multisample of oscillator 2.
    pub const OSC2_SAMPLE: usize = 5;
    /// The level of oscillator 2 in dB.
    pub const OSC2_LEVEL: usize = 6;
    /// The octave of oscillator 2.
    pub const OSC2_OCTAVE: usize = 7;
    /// The interval of oscillator 2 in semitones.
    pub const OSC2_INTERVAL: usize = 8;
    /// The detune of oscillator 2 in cents.
    pub const OSC2_DETUNE: usize = 9;
    /// The start level of the pitch envelope in semitones.
    pub const PITCH_START: usize = 10;
    /// The time from the start level to the pitch of the key in seconds.
    pub const PITCH_ATTACK: usize = 11;
    /// The level that the pitch envelope goes to after the note end, in semitones.
    pub const PITCH_RELEASE_LEVEL: usize = 12;
    /// The time to the release level in seconds.
    pub const PITCH_RELEASE: usize = 13;
    /// The cutoff of the low-pass filter in Hz.
    pub const CUTOFF: usize = 14;
    /// The resonance of the filter.
    pub const RESONANCE: usize = 15;
    /// The filter envelope amount in octaves.
    pub const FILTER_ENV: usize = 16;
    /// The key tracking of the cutoff (1 = the cutoff follows the key).
    pub const KEY_TRACK: usize = 17;
    /// The velocity amount on the cutoff in octaves.
    pub const VELOCITY_CUTOFF: usize = 18;
    /// The cutoff of oscillator 2 relative to oscillator 1, in octaves.
    pub const OSC2_CUTOFF: usize = 19;
    /// The attack time of the filter envelope in seconds.
    pub const FILTER_ATTACK: usize = 20;
    /// The decay time of the filter envelope in seconds.
    pub const FILTER_DECAY: usize = 21;
    /// The sustain level of the filter envelope.
    pub const FILTER_SUSTAIN: usize = 22;
    /// The release time of the filter envelope in seconds.
    pub const FILTER_RELEASE: usize = 23;
    /// The attack time of the amp envelope in seconds.
    pub const AMP_ATTACK: usize = 24;
    /// The decay time of the amp envelope in seconds.
    pub const AMP_DECAY: usize = 25;
    /// The sustain level of the amp envelope.
    pub const AMP_SUSTAIN: usize = 26;
    /// The release time of the amp envelope in seconds.
    pub const AMP_RELEASE: usize = 27;
    /// The velocity amount on the level.
    pub const VELOCITY_LEVEL: usize = 28;
    /// The level change for each octave above C4, in dB.
    pub const KEY_LEVEL: usize = 29;
    /// The LFO wave.
    pub const LFO_WAVE: usize = 30;
    /// The LFO rate in Hz.
    pub const LFO_RATE: usize = 31;
    /// The fade-in time of the LFO after the note start, in seconds.
    pub const LFO_DELAY: usize = 32;
    /// The LFO amount on the pitch in cents (vibrato).
    pub const LFO_PITCH: usize = 33;
    /// The LFO amount on the cutoff in octaves.
    pub const LFO_FILTER: usize = 34;
    /// The extra vibrato of the mod wheel in cents.
    pub const WHEEL_PITCH: usize = 35;
    /// The level of the program in dB.
    pub const LEVEL: usize = 36;
    /// The pan of the program.
    pub const PAN: usize = 37;
    /// The pitch bend range in semitones.
    pub const BEND_RANGE: usize = 38;
    /// The pressure (aftertouch) amount on the cutoff in octaves.
    pub const PRESSURE_CUTOFF: usize = 39;
    /// The number of parameters of a program (the indices before the effects).
    pub const PROGRAM_SIZE: usize = 40;
    /// The type of effect 1.
    pub const FX1_TYPE: usize = 40;
    /// The mix of effect 1.
    pub const FX1_MIX: usize = 41;
    /// Control A of effect 1.
    pub const FX1_A: usize = 42;
    /// Control B of effect 1.
    pub const FX1_B: usize = 43;
    /// The type of effect 2.
    pub const FX2_TYPE: usize = 44;
    /// The mix of effect 2.
    pub const FX2_MIX: usize = 45;
    /// Control A of effect 2.
    pub const FX2_A: usize = 46;
    /// Control B of effect 2.
    pub const FX2_B: usize = 47;
    /// The routing of the effects.
    pub const FX_ROUTING: usize = 48;
    /// Program or combi.
    pub const MODE: usize = 49;
    /// The number of voices.
    pub const VOICES: usize = 50;
    /// The first parameter of timbre 1.
    pub const TIMBRE_START: usize = 51;
    /// The number of parameters of one timbre.
    pub const TIMBRE_SIZE: usize = 9;

    /// The program of a timbre: off, Edit or a factory program.
    pub const T_PROGRAM: usize = 0;
    /// The lowest key of a timbre.
    pub const T_KEY_LOW: usize = 1;
    /// The highest key of a timbre.
    pub const T_KEY_HIGH: usize = 2;
    /// The lowest velocity of a timbre.
    pub const T_VELOCITY_LOW: usize = 3;
    /// The highest velocity of a timbre.
    pub const T_VELOCITY_HIGH: usize = 4;
    /// The MIDI channel of a timbre: any, or 1 to 16.
    pub const T_CHANNEL: usize = 5;
    /// The transpose of a timbre in semitones.
    pub const T_TRANSPOSE: usize = 6;
    /// The level of a timbre in dB.
    pub const T_LEVEL: usize = 7;
    /// The pan of a timbre.
    pub const T_PAN: usize = 8;

    /// Give the index of parameter `field` (for example [`T_PROGRAM`]) of timbre `timbre` (0 to 7).
    pub const fn timbre(timbre: usize, field: usize) -> usize {
        TIMBRE_START + timbre * TIMBRE_SIZE + field
    }

    /// The filter type of the Edit program: "Classic" (the low pass of
    /// phase 22), then the filter types of the synths (phase 110).
    pub const FILTER_TYPE: usize = TIMBRE_START + super::TIMBRES * TIMBRE_SIZE;
    /// The morph of the filter (the SVF morph, the comb damping, the vowel).
    pub const FILTER_MORPH: usize = FILTER_TYPE + 1;
}

/// The number of parameters of the first version: the program, the effects,
/// the mode and the timbres.
pub(super) const FIRST_PARAMS: usize = index::TIMBRE_START + TIMBRES * index::TIMBRE_SIZE;

/// The number of parameters.
pub const PARAM_COUNT: usize = FIRST_PARAMS + 2;

/// The steps of the filter type: "Classic", then the filter types of the synths.
pub const FILTER_STEPS: [&str; 18] = {
    let mut names = ["Classic"; 18];
    let mut i = 0;
    while i < FILTER_TYPES.len() {
        names[i + 1] = FILTER_TYPES[i];
        i += 1;
    }
    names
};

/// The number of the first LFO of the Mod kit (LFO 2): LFO 1 is the LFO of the program.
pub const FIRST_KIT_LFO: usize = 1;

/// The number of the first envelope of the Mod kit (Env 3): Env 1 and 2 are
/// the amp and filter envelopes of the program.
pub const FIRST_KIT_ENVELOPE: usize = 2;

/// The names of the envelopes of the synth for the Mod kit, from Env 1.
pub const ENVELOPE_NAMES: [&str; 2] = ["Amp env", "Filter env"];

/// The parameters that the routes of the Mod kit can modulate.
pub const MOD_TARGETS: [usize; 12] = [
    index::OSC1_LEVEL,
    index::OSC2_LEVEL,
    index::OSC2_DETUNE,
    index::CUTOFF,
    index::RESONANCE,
    index::OSC2_CUTOFF,
    index::LFO_PITCH,
    index::LFO_FILTER,
    index::LEVEL,
    index::PAN,
    index::FILTER_MORPH,
    index::KEY_TRACK,
];

const OCTAVES: &[&str] = &["-2", "-1", "0", "+1", "+2"];

const CHANNELS: &[&str] = &[
    "Any", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
];

const VOICE_NAMES: &[&str] = &["16", "24", "32", "48", "64"];

macro_rules! timbre_names {
    ($($n:literal),*) => {
        [$([
            concat!("T", $n, " program"),
            concat!("T", $n, " key low"),
            concat!("T", $n, " key high"),
            concat!("T", $n, " velocity low"),
            concat!("T", $n, " velocity high"),
            concat!("T", $n, " channel"),
            concat!("T", $n, " transpose"),
            concat!("T", $n, " level"),
            concat!("T", $n, " pan"),
        ]),*]
    };
}

const TIMBRE_NAMES: [[&str; index::TIMBRE_SIZE]; TIMBRES] =
    timbre_names!("1", "2", "3", "4", "5", "6", "7", "8");

/// The program and effect parameters, then the mode and the voices. The timbres follow in [`PARAMS`].
const MAIN_PARAMS: [ParamSpec; index::TIMBRE_START] = [
    ParamSpec::stepped(1, "Oscillators", &["Single", "Double"], 0),
    ParamSpec::stepped(2, "Osc 1 sample", &SAMPLE_STEPS, 0),
    ParamSpec::new(3, "Osc 1 level", -40.0, 0.0, 0.0, "dB").gentle(),
    ParamSpec::stepped(4, "Osc 1 octave", OCTAVES, 2),
    ParamSpec::new(5, "Osc 1 transpose", -12.0, 12.0, 0.0, "st").kept(),
    ParamSpec::stepped(6, "Osc 2 sample", &SAMPLE_STEPS, 1),
    ParamSpec::new(7, "Osc 2 level", -40.0, 0.0, 0.0, "dB").gentle(),
    ParamSpec::stepped(8, "Osc 2 octave", OCTAVES, 2),
    ParamSpec::new(9, "Osc 2 interval", -12.0, 12.0, 0.0, "st").kept(),
    ParamSpec::new(10, "Osc 2 detune", -50.0, 50.0, 0.0, "ct").kept(),
    ParamSpec::new(11, "Pitch env start", -12.0, 12.0, 0.0, "st").kept(),
    ParamSpec::new(12, "Pitch env attack", 0.0, 5.0, 0.0, "s").gentle(),
    ParamSpec::new(13, "Pitch env release level", -12.0, 12.0, 0.0, "st").kept(),
    ParamSpec::new(14, "Pitch env release", 0.0, 5.0, 0.0, "s").gentle(),
    ParamSpec::new(15, "Cutoff", 20.0, 20_000.0, 20_000.0, "Hz").gentle(),
    ParamSpec::new(16, "Resonance", 0.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::new(17, "Filter env amount", -4.0, 8.0, 0.0, "oct").gentle(),
    ParamSpec::new(18, "Key tracking", 0.0, 1.0, 0.5, "%").gentle(),
    ParamSpec::new(19, "Velocity to cutoff", 0.0, 4.0, 0.0, "oct").gentle(),
    ParamSpec::new(20, "Osc 2 cutoff", -4.0, 4.0, 0.0, "oct").gentle(),
    ParamSpec::new(21, "Filter attack", 0.0, 10.0, 0.0, "s").gentle(),
    ParamSpec::new(22, "Filter decay", 0.0, 10.0, 1.0, "s").gentle(),
    ParamSpec::new(23, "Filter sustain", 0.0, 1.0, 1.0, "%").gentle(),
    ParamSpec::new(24, "Filter release", 0.0, 10.0, 0.5, "s").gentle(),
    ParamSpec::new(25, "Amp attack", 0.0, 10.0, 0.002, "s").gentle(),
    ParamSpec::new(26, "Amp decay", 0.0, 10.0, 1.0, "s").gentle(),
    ParamSpec::new(27, "Amp sustain", 0.0, 1.0, 1.0, "%").gentle(),
    ParamSpec::new(28, "Amp release", 0.0, 10.0, 0.3, "s").gentle(),
    ParamSpec::new(29, "Velocity to level", 0.0, 1.0, 0.7, "%").gentle(),
    ParamSpec::new(30, "Key level scaling", -6.0, 6.0, 0.0, "dB/oct").gentle(),
    ParamSpec::stepped(31, "LFO wave", &LfoShape::NAMES, 1),
    ParamSpec::new(32, "LFO rate", 0.05, 20.0, 5.0, "Hz"),
    ParamSpec::new(33, "LFO delay", 0.0, 5.0, 0.3, "s").gentle(),
    ParamSpec::new(34, "LFO to pitch", 0.0, 100.0, 0.0, "ct").kept(),
    ParamSpec::new(35, "LFO to cutoff", 0.0, 4.0, 0.0, "oct").gentle(),
    ParamSpec::new(36, "Mod wheel to pitch", 0.0, 100.0, 20.0, "ct").kept(),
    ParamSpec::new(37, "Level", -40.0, 6.0, -12.0, "dB").kept(),
    ParamSpec::new(38, "Pan", -1.0, 1.0, 0.0, "%").gentle(),
    ParamSpec::new(39, "Bend range", 0.0, 12.0, 2.0, "st").kept(),
    ParamSpec::new(40, "Pressure to cutoff", 0.0, 4.0, 0.0, "oct").gentle(),
    ParamSpec::stepped(41, "FX 1 type", &EFFECT_TYPES, 0),
    ParamSpec::new(42, "FX 1 mix", 0.0, 1.0, 0.3, "%").gentle(),
    ParamSpec::new(43, "FX 1 A", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(44, "FX 1 B", 0.0, 1.0, 0.5, "%"),
    ParamSpec::stepped(45, "FX 2 type", &EFFECT_TYPES, 0),
    ParamSpec::new(46, "FX 2 mix", 0.0, 1.0, 0.3, "%").gentle(),
    ParamSpec::new(47, "FX 2 A", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(48, "FX 2 B", 0.0, 1.0, 0.5, "%"),
    ParamSpec::stepped(49, "FX routing", &ROUTINGS, 0),
    ParamSpec::stepped(50, "Mode", &["Program", "Combi"], 0),
    ParamSpec::stepped(51, "Voices", VOICE_NAMES, 2),
];

/// Give the parameter ID of field `field` of timbre `t` (0 to 7).
const fn timbre_id(t: usize, field: usize) -> u32 {
    (index::timbre(t, field) + 1) as u32
}

/// The parameters of phase 110, after the timbres.
const LATE_PARAMS: [ParamSpec; PARAM_COUNT - FIRST_PARAMS] = [
    ParamSpec::stepped(
        index::FILTER_TYPE as u32 + 1,
        "Filter type",
        &FILTER_STEPS,
        0,
    ),
    ParamSpec::new(
        index::FILTER_MORPH as u32 + 1,
        "Filter morph",
        0.0,
        1.0,
        0.0,
        "%",
    )
    .gentle(),
];

/// Make the parameter list: the main parameters, then the parameters of the
/// 8 timbres, then the parameters of phase 110.
const fn make_params() -> [ParamSpec; PARAM_COUNT] {
    let mut out = [MAIN_PARAMS[0]; PARAM_COUNT];
    let mut i = 0;
    while i < MAIN_PARAMS.len() {
        out[i] = MAIN_PARAMS[i];
        i += 1;
    }
    let mut t = 0;
    while t < TIMBRES {
        let names = TIMBRE_NAMES[t];
        // Timbre 1 plays the Edit program by default: a new combi makes a sound at once.
        let program = if t == 0 { 1 } else { 0 };
        let fields = [
            ParamSpec::stepped(timbre_id(t, 0), names[0], &TIMBRE_STEPS, program),
            ParamSpec::new(timbre_id(t, 1), names[1], 0.0, 127.0, 0.0, "").kept(),
            ParamSpec::new(timbre_id(t, 2), names[2], 0.0, 127.0, 127.0, "").kept(),
            ParamSpec::new(timbre_id(t, 3), names[3], 1.0, 127.0, 1.0, "").kept(),
            ParamSpec::new(timbre_id(t, 4), names[4], 1.0, 127.0, 127.0, "").kept(),
            ParamSpec::stepped(timbre_id(t, 5), names[5], CHANNELS, 0),
            ParamSpec::new(timbre_id(t, 6), names[6], -24.0, 24.0, 0.0, "st").kept(),
            ParamSpec::new(timbre_id(t, 7), names[7], -40.0, 6.0, 0.0, "dB").gentle(),
            ParamSpec::new(timbre_id(t, 8), names[8], -1.0, 1.0, 0.0, "%").gentle(),
        ];
        let mut f = 0;
        while f < fields.len() {
            out[index::timbre(t, f)] = fields[f];
            f += 1;
        }
        t += 1;
    }
    let mut late = 0;
    while late < LATE_PARAMS.len() {
        out[FIRST_PARAMS + late] = LATE_PARAMS[late];
        late += 1;
    }
    out
}

/// The parameters of Workstation. The IDs never change: projects and presets save them.
pub static PARAMS: [ParamSpec; PARAM_COUNT] = make_params();
