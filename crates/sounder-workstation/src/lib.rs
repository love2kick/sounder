//! Workstation: a sample-based synth plugin with programs and combis.
//!
//! The reference for the sound and the controls is a sample-based workstation
//! synth of the late 1980s (see `dev_plan.md`, phase 22). Workstation has:
//!
//! - Multisamples with key and velocity zones and loops ([`samples`]). The
//!   samples are CC0 recordings and synthesized sounds, not the samples of
//!   the reference: see `samples/SOURCES.md`.
//! - A program: one or two oscillators (single, double), each with a
//!   multisample, a pitch envelope, a low-pass filter with an envelope and
//!   key tracking, an amp envelope, velocity and key scaling, and an LFO for
//!   the pitch and the filter.
//! - Two effects with a serial or a parallel routing ([`effects`]).
//! - A combi: up to 8 timbres, each a program with a key zone, a velocity
//!   zone, a MIDI channel, a transpose, a level and a pan.
//! - 16 to 64 voices.
//! - Phase 110: the user multisample "User" (sample zones with key and
//!   velocity ranges, round robin groups and loops in the plugin state, see
//!   [`samples::UserBank`] and [`sounder_core::zones`]), the filter types of
//!   the synths in place of the classic low pass, and the Mod kit for the
//!   voices of the Edit program.
//!
//! Combi design: the parameters of the plugin are one program (the "Edit"
//! program), the effects, the mode and 8 timbres. A timbre plays the Edit
//! program or one of the factory programs ([`programs::PROGRAMS`]), which
//! are fixed. In combi mode the effects of the plugin replace the effects of
//! the programs, as in the reference. A combi preset sets the mode, the
//! timbres and the effects.

pub mod effects;
pub mod programs;
pub mod samples;
pub mod zone_presets;

use std::any::Any;
use std::sync::Arc;

use sounder_core::zones::{ZONES_WORD, decode_zones};
use sounder_dsp::filter::{FILTER_TYPES, FilterKind, FilterUnit};
use sounder_dsp::silence;
use sounder_dsp::{Adsr, Lfo, LfoShape, TransportInfo, constant_power_pan};
use sounder_modkit::{Kit, Source, SourceValues};
use sounder_synths::kit::KitVoices;
use sounder_synths::params::{ParamSpec, encode_state, preset_values};
use sounder_synths::{Expression, StateData, SynthDef, SynthEngine, db_to_gain};

use crate::effects::{EFFECT_TYPES, EffectSlot, ROUTINGS, process_pair, process_pair_silence};
use crate::programs::{PROGRAMS, TIMBRE_STEPS};
use crate::samples::{
    SAMPLE_STEPS, Sample, SampleBank, SamplePlayer, USER_SAMPLE, UserBank, shared_bank,
};

/// The plugin ID.
pub const ID: &str = "org.sounder.workstation";

/// The number of timbres of a combi.
pub const TIMBRES: usize = 8;

/// The number of voices in the pool: the largest voice count and room for the voices that fade out.
const POOL: usize = 72;

/// The number of frames between two updates of the pitch and the filter of a voice.
const CHUNK: usize = 16;

/// The fade time of a stolen voice in seconds.
const STEAL_SECONDS: f32 = 0.003;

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
const FIRST_PARAMS: usize = index::TIMBRE_START + TIMBRES * index::TIMBRE_SIZE;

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
    ParamSpec::new(3, "Osc 1 level", -40.0, 0.0, 0.0, "dB"),
    ParamSpec::stepped(4, "Osc 1 octave", OCTAVES, 2),
    ParamSpec::new(5, "Osc 1 transpose", -12.0, 12.0, 0.0, "st"),
    ParamSpec::stepped(6, "Osc 2 sample", &SAMPLE_STEPS, 1),
    ParamSpec::new(7, "Osc 2 level", -40.0, 0.0, 0.0, "dB"),
    ParamSpec::stepped(8, "Osc 2 octave", OCTAVES, 2),
    ParamSpec::new(9, "Osc 2 interval", -12.0, 12.0, 0.0, "st"),
    ParamSpec::new(10, "Osc 2 detune", -50.0, 50.0, 0.0, "ct"),
    ParamSpec::new(11, "Pitch env start", -12.0, 12.0, 0.0, "st"),
    ParamSpec::new(12, "Pitch env attack", 0.0, 5.0, 0.0, "s"),
    ParamSpec::new(13, "Pitch env release level", -12.0, 12.0, 0.0, "st"),
    ParamSpec::new(14, "Pitch env release", 0.0, 5.0, 0.0, "s"),
    ParamSpec::new(15, "Cutoff", 20.0, 20_000.0, 20_000.0, "Hz"),
    ParamSpec::new(16, "Resonance", 0.0, 1.0, 0.0, "%"),
    ParamSpec::new(17, "Filter env amount", -4.0, 8.0, 0.0, "oct"),
    ParamSpec::new(18, "Key tracking", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(19, "Velocity to cutoff", 0.0, 4.0, 0.0, "oct"),
    ParamSpec::new(20, "Osc 2 cutoff", -4.0, 4.0, 0.0, "oct"),
    ParamSpec::new(21, "Filter attack", 0.0, 10.0, 0.0, "s"),
    ParamSpec::new(22, "Filter decay", 0.0, 10.0, 1.0, "s"),
    ParamSpec::new(23, "Filter sustain", 0.0, 1.0, 1.0, "%"),
    ParamSpec::new(24, "Filter release", 0.0, 10.0, 0.5, "s"),
    ParamSpec::new(25, "Amp attack", 0.0, 10.0, 0.002, "s"),
    ParamSpec::new(26, "Amp decay", 0.0, 10.0, 1.0, "s"),
    ParamSpec::new(27, "Amp sustain", 0.0, 1.0, 1.0, "%"),
    ParamSpec::new(28, "Amp release", 0.0, 10.0, 0.3, "s"),
    ParamSpec::new(29, "Velocity to level", 0.0, 1.0, 0.7, "%"),
    ParamSpec::new(30, "Key level scaling", -6.0, 6.0, 0.0, "dB/oct"),
    ParamSpec::stepped(31, "LFO wave", &LfoShape::NAMES, 1),
    ParamSpec::new(32, "LFO rate", 0.05, 20.0, 5.0, "Hz"),
    ParamSpec::new(33, "LFO delay", 0.0, 5.0, 0.3, "s"),
    ParamSpec::new(34, "LFO to pitch", 0.0, 100.0, 0.0, "ct"),
    ParamSpec::new(35, "LFO to cutoff", 0.0, 4.0, 0.0, "oct"),
    ParamSpec::new(36, "Mod wheel to pitch", 0.0, 100.0, 20.0, "ct"),
    ParamSpec::new(37, "Level", -40.0, 6.0, -12.0, "dB"),
    ParamSpec::new(38, "Pan", -1.0, 1.0, 0.0, "%"),
    ParamSpec::new(39, "Bend range", 0.0, 12.0, 2.0, "st"),
    ParamSpec::new(40, "Pressure to cutoff", 0.0, 4.0, 0.0, "oct"),
    ParamSpec::stepped(41, "FX 1 type", &EFFECT_TYPES, 0),
    ParamSpec::new(42, "FX 1 mix", 0.0, 1.0, 0.3, "%"),
    ParamSpec::new(43, "FX 1 A", 0.0, 1.0, 0.5, "%"),
    ParamSpec::new(44, "FX 1 B", 0.0, 1.0, 0.5, "%"),
    ParamSpec::stepped(45, "FX 2 type", &EFFECT_TYPES, 0),
    ParamSpec::new(46, "FX 2 mix", 0.0, 1.0, 0.3, "%"),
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
    ),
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
            ParamSpec::new(timbre_id(t, 1), names[1], 0.0, 127.0, 0.0, ""),
            ParamSpec::new(timbre_id(t, 2), names[2], 0.0, 127.0, 127.0, ""),
            ParamSpec::new(timbre_id(t, 3), names[3], 1.0, 127.0, 1.0, ""),
            ParamSpec::new(timbre_id(t, 4), names[4], 1.0, 127.0, 127.0, ""),
            ParamSpec::stepped(timbre_id(t, 5), names[5], CHANNELS, 0),
            ParamSpec::new(timbre_id(t, 6), names[6], -24.0, 24.0, 0.0, "st"),
            ParamSpec::new(timbre_id(t, 7), names[7], -40.0, 6.0, 0.0, "dB"),
            ParamSpec::new(timbre_id(t, 8), names[8], -1.0, 1.0, 0.0, "%"),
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

/// The Workstation synth.
pub struct Workstation;

impl SynthDef for Workstation {
    const ID: &'static str = ID;
    const NAME: &'static str = "Workstation";
    const VERSION: &'static str = "1.0.0";
    const DESCRIPTION: &'static str = "A sample-based synth with programs of one or two oscillators, two effects and combis of 8 timbres.";
    const PARAMS: &'static [ParamSpec] = &PARAMS;
    const GROUPS: &'static [(usize, &'static str)] = &[
        (0, "Oscillators"),
        (10, "Pitch envelope"),
        (14, "Filter"),
        (20, "Filter envelope"),
        (24, "Amp envelope"),
        (30, "LFO"),
        (35, "Performance"),
        (40, "Effects"),
        (49, "Mode"),
        (51, "Timbre 1"),
        (60, "Timbre 2"),
        (69, "Timbre 3"),
        (78, "Timbre 4"),
        (87, "Timbre 5"),
        (96, "Timbre 6"),
        (105, "Timbre 7"),
        (114, "Timbre 8"),
        (index::FILTER_TYPE, "Filter types"),
    ];
    const KIT: bool = true;
    const DATA: Option<StateData> = Some(StateData {
        word: ZONES_WORD,
        prepare: |line| Box::new(UserBank::load(&decode_zones(line))),
    });

    type Engine = Engine;

    fn engine(sample_rate: f32) -> Engine {
        Engine::new(sample_rate, shared_bank())
    }

    fn set_bundle_path(path: &std::path::Path) {
        samples::set_bundle_path(path);
    }
}

/// Give the state text of a factory preset (a program or a combi).
pub fn preset_state(changes: &[(u32, f64)]) -> String {
    encode_state(&PARAMS, &preset_values(&PARAMS, changes))
}

/// Give the parameter values (one for each parameter) of a factory preset.
pub fn preset_parameter_values(changes: &[(u32, f64)]) -> Vec<f64> {
    preset_values(&PARAMS, changes)
}

/// The settings of one oscillator of a program.
#[derive(Debug, Clone, Copy, PartialEq)]
struct OscSettings {
    multisample: usize,
    gain: f32,
    /// The transpose in semitones (octave, transpose or interval, detune).
    semitones: f32,
}

/// A program: the sound settings of the first [`index::PROGRAM_SIZE`] parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Program {
    double: bool,
    osc: [OscSettings; 2],
    pitch_start: f32,
    pitch_attack: f32,
    pitch_release_level: f32,
    pitch_release: f32,
    cutoff: f32,
    resonance: f32,
    filter_env: f32,
    key_track: f32,
    velocity_cutoff: f32,
    osc2_cutoff: f32,
    filter_adsr: [f32; 4],
    amp_adsr: [f32; 4],
    velocity_level: f32,
    key_level: f32,
    lfo_shape: LfoShape,
    lfo_rate: f32,
    lfo_delay: f32,
    lfo_pitch: f32,
    lfo_filter: f32,
    wheel_pitch: f32,
    gain: f32,
    pan: f32,
    bend_range: f32,
    pressure_cutoff: f32,
    /// The filter type, `None` for the classic low pass.
    filter: Option<FilterKind>,
    filter_morph: f32,
}

impl Program {
    /// Read a program from parameter values ([`PARAM_COUNT`] values).
    pub fn from_values(v: &[f32]) -> Self {
        use index::*;
        let octave = |step: f32| 12.0 * (step.round() - 2.0);
        let adsr = |start: usize| [v[start], v[start + 1], v[start + 2], v[start + 3]];
        Self {
            double: v[OSC_MODE] >= 0.5,
            osc: [
                OscSettings {
                    multisample: v[OSC1_SAMPLE].round().max(0.0) as usize,
                    gain: db_to_gain(v[OSC1_LEVEL]),
                    semitones: octave(v[OSC1_OCTAVE]) + v[OSC1_TUNE],
                },
                OscSettings {
                    multisample: v[OSC2_SAMPLE].round().max(0.0) as usize,
                    gain: db_to_gain(v[OSC2_LEVEL]),
                    semitones: octave(v[OSC2_OCTAVE]) + v[OSC2_INTERVAL] + v[OSC2_DETUNE] / 100.0,
                },
            ],
            pitch_start: v[PITCH_START],
            pitch_attack: v[PITCH_ATTACK],
            pitch_release_level: v[PITCH_RELEASE_LEVEL],
            pitch_release: v[PITCH_RELEASE],
            cutoff: v[CUTOFF],
            resonance: v[RESONANCE],
            filter_env: v[FILTER_ENV],
            key_track: v[KEY_TRACK],
            velocity_cutoff: v[VELOCITY_CUTOFF],
            osc2_cutoff: v[OSC2_CUTOFF],
            filter_adsr: adsr(FILTER_ATTACK),
            amp_adsr: adsr(AMP_ATTACK),
            velocity_level: v[VELOCITY_LEVEL],
            key_level: v[KEY_LEVEL],
            lfo_shape: LfoShape::from_step(v[LFO_WAVE]),
            lfo_rate: v[LFO_RATE],
            lfo_delay: v[LFO_DELAY],
            lfo_pitch: v[LFO_PITCH],
            lfo_filter: v[LFO_FILTER],
            wheel_pitch: v[WHEEL_PITCH],
            gain: db_to_gain(v[LEVEL]),
            pan: v[PAN],
            bend_range: v[BEND_RANGE],
            pressure_cutoff: v[PRESSURE_CUTOFF],
            filter: match v[FILTER_TYPE].round() as usize {
                0 => None,
                step => Some(FilterKind::from_step(step - 1)),
            },
            filter_morph: v[FILTER_MORPH],
        }
    }

    /// The number of oscillators.
    fn oscillators(&self) -> usize {
        if self.double { 2 } else { 1 }
    }
}

/// One timbre of a combi.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Timbre {
    /// 0 = off, 1 = the Edit program, 2 and up = factory program `program - 2`.
    program: usize,
    keys: (u8, u8),
    velocities: (u8, u8),
    /// 0 = any channel, else the channel 1 to 16.
    channel: u8,
    transpose: f32,
    gain: f32,
    pan: f32,
}

impl Timbre {
    fn from_values(v: &[f32], t: usize) -> Self {
        use index::*;
        let get = |field| v[timbre(t, field)];
        let byte = |field| get(field).round().clamp(0.0, 127.0) as u8;
        Self {
            program: get(T_PROGRAM).round().max(0.0) as usize,
            keys: (byte(T_KEY_LOW), byte(T_KEY_HIGH)),
            velocities: (byte(T_VELOCITY_LOW), byte(T_VELOCITY_HIGH)),
            channel: byte(T_CHANNEL),
            transpose: get(T_TRANSPOSE),
            gain: db_to_gain(get(T_LEVEL)),
            pan: get(T_PAN),
        }
    }

    /// Tell if the timbre plays a note on `channel` (0 to 15) with `key` and `velocity` (1 to 127).
    fn accepts(&self, channel: u8, key: u8, velocity: u8) -> bool {
        self.program > 0
            && (self.channel == 0 || self.channel == channel + 1)
            && (self.keys.0..=self.keys.1).contains(&key)
            && (self.velocities.0..=self.velocities.1).contains(&velocity)
    }
}

/// A two-pole low-pass filter (topology-preserving state variable form).
///
/// The coefficients change once for each chunk of [`CHUNK`] frames, not at each frame.
#[derive(Debug, Clone, Copy, Default)]
struct LowPass {
    ic1: f32,
    ic2: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
}

impl LowPass {
    fn set(&mut self, cutoff: f32, resonance: f32, rate: f32) {
        let g = (std::f32::consts::PI * cutoff.clamp(20.0, 0.45 * rate) / rate).tan();
        // k from 1.41 (no peak) to 0.11 (a strong peak).
        self.k = std::f32::consts::SQRT_2 - 1.3 * resonance.clamp(0.0, 1.0);
        self.a1 = 1.0 / (1.0 + g * (g + self.k));
        self.a2 = g * self.a1;
        self.a3 = g * self.a2;
    }

    fn process(&mut self, input: f32) -> f32 {
        let v3 = input - self.ic2;
        let v1 = self.a1 * self.ic1 + self.a2 * v3;
        let v2 = self.ic2 + self.a2 * self.ic1 + self.a3 * v3;
        self.ic1 = flush(2.0 * v1 - self.ic1);
        self.ic2 = flush(2.0 * v2 - self.ic2);
        v2
    }
}

/// Give 0 for a value so small that it can become subnormal.
fn flush(x: f32) -> f32 {
    if x.abs() < 1e-20 { 0.0 } else { x }
}

/// The pitch envelope: from the start level to 0, and after the note end to the release level.
#[derive(Debug, Clone, Copy, Default)]
struct PitchEnvelope {
    from: f32,
    to: f32,
    /// The progress from 0 to 1.
    progress: f32,
    /// The progress for each frame.
    rate: f32,
}

impl PitchEnvelope {
    fn start(&mut self, from: f32, to: f32, seconds: f32, sample_rate: f32) {
        self.from = from;
        self.to = to;
        self.progress = 0.0;
        self.rate = if seconds > 0.0 {
            1.0 / (seconds * sample_rate)
        } else {
            1.0
        };
    }

    fn value(&self) -> f32 {
        self.from + (self.to - self.from) * self.progress.min(1.0)
    }

    fn advance(&mut self, frames: usize) {
        self.progress = (self.progress + self.rate * frames as f32).min(1.0);
    }
}

/// One voice: one note of one timbre, with one or two oscillators.
#[derive(Debug, Clone)]
struct Voice {
    active: bool,
    released: bool,
    /// The gain of the steal fade-out: 1 normally, then down to 0.
    fade: f32,
    fade_step: f32,
    /// The program: `None` for the Edit program, else a factory program.
    program: Option<usize>,
    /// The key and the channel of the note event (before the transpose of the timbre).
    key: u8,
    channel: u8,
    /// The key after the transpose of the timbre.
    note: f32,
    velocity: f32,
    age: u64,
    pan: f32,
    gain: f32,
    players: [SamplePlayer; 2],
    samples: [usize; 2],
    /// The read step of each oscillator at the pitch of the key.
    steps: [f64; 2],
    /// The gain of each oscillator (level, velocity, key scaling).
    osc_gain: [f32; 2],
    filters: [LowPass; 2],
    /// The filters of the filter types of the synths (phase 110).
    units: [FilterUnit; 2],
    /// Tells if each oscillator plays a zone of the user multisample.
    user: [bool; 2],
    /// A random value from -1 to 1 for the note (a source of the Mod kit).
    random: f32,
    amp: Adsr,
    filter_env: Adsr,
    pitch_env: PitchEnvelope,
    lfo: Lfo,
    /// The time since the note start in seconds, for the LFO fade-in.
    time: f32,
}

impl Voice {
    fn new(rate: f32, seed: u32) -> Self {
        Self {
            active: false,
            released: false,
            fade: 1.0,
            fade_step: 0.0,
            program: None,
            key: 0,
            channel: 0,
            note: 0.0,
            velocity: 0.0,
            age: 0,
            pan: 0.0,
            gain: 0.0,
            players: [SamplePlayer::default(); 2],
            samples: [0; 2],
            steps: [0.0; 2],
            osc_gain: [0.0; 2],
            filters: [LowPass::default(); 2],
            units: [FilterUnit::new(rate), FilterUnit::new(rate)],
            user: [false; 2],
            random: 0.0,
            amp: Adsr::new(rate, 0.0, 1.0, 1.0, 0.3),
            filter_env: Adsr::new(rate, 0.0, 1.0, 1.0, 0.3),
            pitch_env: PitchEnvelope::default(),
            lfo: Lfo::new(0.0, seed),
            time: 0.0,
        }
    }
}

/// Give the program of a voice: `None` is the Edit program, else a factory program.
fn program_of<'a>(
    edit: &'a Program,
    factory: &'a [Program],
    program: Option<usize>,
) -> &'a Program {
    program.and_then(|p| factory.get(p)).unwrap_or(edit)
}

/// The note of a voice start.
struct NoteStart {
    program: Option<usize>,
    key: u8,
    channel: u8,
    note: f32,
    velocity: f32,
    gain: f32,
    pan: f32,
}

/// The sound engine of Workstation.
pub struct Engine {
    rate: f32,
    bank: Arc<SampleBank>,
    values: [f32; PARAM_COUNT],
    edit: Program,
    factory: Vec<Program>,
    combi: bool,
    voice_limit: usize,
    timbres: [Timbre; TIMBRES],
    voices: Vec<Voice>,
    clock: u64,
    effects: [EffectSlot; 2],
    parallel: bool,
    bend: f32,
    modulation: f32,
    pressure: f32,
    /// The user multisample ([`UserBank`] from the zones line of the state).
    user: Box<dyn Any + Send>,
    /// The number of notes of each oscillator, for the round robin groups.
    round_robin: [u32; 2],
    /// The Mod kit of the voices of the Edit program.
    kit: Box<KitVoices<POOL, PARAM_COUNT>>,
    /// The state of the random numbers of the notes.
    seed: u32,
}

/// The settings of [`Engine::render_voice`] that all voices share.
struct RenderContext<'a> {
    edit: &'a Program,
    factory: &'a [Program],
    bank: &'a SampleBank,
    user: Option<&'a UserBank>,
    expression: (f32, f32, f32),
    rate: f32,
    transport: &'a TransportInfo,
    /// The parameter values (the base of the modulation of the Mod kit).
    values: &'a [f32; PARAM_COUNT],
}

impl RenderContext<'_> {
    /// Give the sample of oscillator `osc` of `voice`.
    fn sample(&self, voice: &Voice, osc: usize) -> Option<&Sample> {
        if voice.user[osc] {
            self.user?.samples.get(voice.samples[osc])
        } else {
            self.bank.samples.get(voice.samples[osc])
        }
    }
}

impl Engine {
    /// Make the engine for a sample rate in Hz with the default parameter values and a sample bank.
    pub fn new(rate: f32, bank: Arc<SampleBank>) -> Self {
        samples::prepare_interpolation();
        let values: [f32; PARAM_COUNT] = std::array::from_fn(|i| PARAMS[i].default as f32);
        let factory = PROGRAMS
            .iter()
            .map(|(_, changes)| {
                let values: Vec<f32> = preset_values(&PARAMS, changes)
                    .iter()
                    .map(|v| *v as f32)
                    .collect();
                Program::from_values(&values)
            })
            .collect();
        let mut engine = Self {
            rate,
            bank,
            values,
            edit: Program::from_values(&values),
            factory,
            combi: false,
            voice_limit: 32,
            timbres: std::array::from_fn(|t| Timbre::from_values(&values, t)),
            voices: (0..POOL).map(|i| Voice::new(rate, i as u32 + 1)).collect(),
            clock: 0,
            effects: [EffectSlot::new(rate), EffectSlot::new(rate)],
            parallel: false,
            bend: 0.0,
            modulation: 0.0,
            pressure: 0.0,
            user: Box::new(UserBank::default()),
            round_robin: [0; 2],
            kit: Box::new(KitVoices::new(FIRST_KIT_LFO, FIRST_KIT_ENVELOPE)),
            seed: 0x0057_a710,
        };
        engine.update_effects();
        engine
    }

    /// Give the sample bank of the engine.
    pub fn bank(&self) -> &SampleBank {
        &self.bank
    }

    /// Give the user multisample.
    pub fn user_bank(&self) -> Option<&UserBank> {
        self.user.downcast_ref()
    }

    /// Give the number of voices that play now (also the voices that fade out).
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    fn update_effects(&mut self) {
        use index::*;
        for (slot, start) in self.effects.iter_mut().zip([FX1_TYPE, FX2_TYPE]) {
            let v = &self.values[start..start + 4];
            slot.set(v[0], v[1], v[2], v[3]);
        }
        self.parallel = self.values[FX_ROUTING] >= 0.5;
    }

    /// Start one voice. Steal a voice if the voice count is at the limit.
    fn start_voice(&mut self, start: NoteStart) {
        let count = self
            .voices
            .iter()
            .filter(|v| v.active && v.fade_step == 0.0)
            .count();
        if count >= self.voice_limit {
            // The oldest released voice, else the oldest voice, fades out.
            if let Some(victim) = self
                .voices
                .iter_mut()
                .filter(|v| v.active && v.fade_step == 0.0)
                .min_by_key(|v| (!v.released, v.age))
            {
                victim.fade_step = 1.0 / (STEAL_SECONDS * self.rate);
            }
        }
        let slot = match self.voices.iter().position(|v| !v.active) {
            Some(slot) => slot,
            // All slots play: take the oldest voice at once.
            None => (0..POOL).min_by_key(|i| self.voices[*i].age).unwrap_or(0),
        };
        self.clock += 1;
        let program = *program_of(&self.edit, &self.factory, start.program);
        let rate = self.rate;
        let bank = &self.bank;
        let user = self.user.downcast_ref::<UserBank>();
        let velocity_step = (start.velocity * 127.0).round().clamp(1.0, 127.0) as u8;
        let voice = &mut self.voices[slot];
        voice.user = [false; 2];
        voice.active = true;
        voice.released = false;
        voice.fade = 1.0;
        voice.fade_step = 0.0;
        voice.program = start.program;
        voice.key = start.key;
        voice.channel = start.channel;
        voice.note = start.note;
        voice.velocity = start.velocity;
        voice.age = self.clock;
        voice.pan = (program.pan + start.pan).clamp(-1.0, 1.0);
        let velocity_gain = 1.0 - program.velocity_level * (1.0 - start.velocity);
        let key_gain = db_to_gain(program.key_level * (start.note - 60.0) / 12.0);
        voice.gain = start.gain * program.gain * velocity_gain * key_gain;
        for osc in 0..2 {
            voice.players[osc].stop();
            if osc >= program.oscillators() {
                continue;
            }
            let settings = program.osc[osc];
            let note = start.note + settings.semitones;
            let key = note.round().clamp(0.0, 127.0) as u8;
            let found = if settings.multisample == USER_SAMPLE {
                let count = self.round_robin[osc];
                self.round_robin[osc] = count.wrapping_add(1);
                user.and_then(|u| {
                    let z = u.pick(key, velocity_step, count)?;
                    Some((&z.zone, &u.samples[z.zone.sample], z.gain))
                })
            } else {
                bank.zone(settings.multisample, key, velocity_step)
                    .map(|zone| (zone, &bank.samples[zone.sample], 1.0))
            };
            let Some((zone, sample, zone_gain)) = found else {
                continue;
            };
            let semitones = note - f32::from(zone.root) - zone.tune_cents / 100.0;
            voice.samples[osc] = zone.sample;
            voice.user[osc] = settings.multisample == USER_SAMPLE;
            voice.steps[osc] =
                f64::from((semitones / 12.0).exp2()) * f64::from(sample.rate) / f64::from(rate);
            voice.osc_gain[osc] = if voice.user[osc] {
                settings.gain * zone_gain
            } else {
                settings.gain
            };
            voice.players[osc].start();
            voice.filters[osc] = LowPass::default();
            if program.filter.is_some() {
                voice.units[osc].reset();
            }
        }
        self.seed = self
            .seed
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        voice.random = (self.seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
        if start.program.is_none() {
            self.kit.start(slot);
        }
        let [a, d, s, r] = program.amp_adsr;
        voice.amp.set(a, d, s, r);
        voice.amp.reset();
        voice.amp.gate_on();
        let [a, d, s, r] = program.filter_adsr;
        voice.filter_env.set(a, d, s, r);
        voice.filter_env.reset();
        voice.filter_env.gate_on();
        voice
            .pitch_env
            .start(program.pitch_start, 0.0, program.pitch_attack, rate);
        voice.lfo.reset(0.0);
        voice.time = 0.0;
    }

    /// Render voice `slot` into the output, adding to it.
    fn render_voice(
        slot: usize,
        voice: &mut Voice,
        kit: &mut KitVoices<POOL, PARAM_COUNT>,
        context: &RenderContext<'_>,
        left: &mut [f32],
        right: &mut [f32],
    ) {
        let (bend, modulation, pressure) = context.expression;
        let edit = context.edit;
        let rate = context.rate;
        // The kit modulates the voices of the Edit program.
        let kit_on = kit.is_on() && voice.program.is_none();
        let mut program = *program_of(edit, context.factory, voice.program);
        let (mut pan_left, mut pan_right) = constant_power_pan(voice.pan);
        let mut kit_gain = 1.0;
        let transport = TransportInfo::default();
        for (left, right) in left.chunks_mut(CHUNK).zip(right.chunks_mut(CHUNK)) {
            let frames = left.len();
            let lfo = voice.lfo.next_value(
                program.lfo_shape,
                program.lfo_rate,
                None,
                &transport,
                rate / frames as f32,
            );
            if kit_on {
                let mut values = [0.0; PARAM_COUNT];
                Self::run_kit(slot, voice, kit, context, lfo, frames, &mut values);
                program = Program::from_values(&values);
                // The level and the pan of the program are in the voice gain and pan.
                kit_gain = program.gain / edit.gain.max(1e-9);
                (pan_left, pan_right) =
                    constant_power_pan((voice.pan + program.pan - edit.pan).clamp(-1.0, 1.0));
            }
            let lfo_amount = if program.lfo_delay > 0.0 {
                (voice.time / program.lfo_delay).min(1.0)
            } else {
                1.0
            };
            let vibrato =
                lfo * lfo_amount * (program.lfo_pitch + modulation * program.wheel_pitch) / 100.0;
            let semitones = voice.pitch_env.value() + vibrato + bend * program.bend_range;
            let factor = f64::from((semitones / 12.0).exp2());
            let octaves = voice.filter_env.level() * program.filter_env
                + program.key_track * (voice.note - 60.0) / 12.0
                + program.velocity_cutoff * (voice.velocity - 1.0)
                + lfo * lfo_amount * program.lfo_filter
                + pressure * program.pressure_cutoff;
            let cutoff = program.cutoff * octaves.exp2();
            let cutoffs = [cutoff, cutoff * program.osc2_cutoff.exp2()];
            match program.filter {
                None => {
                    for (filter, cutoff) in voice.filters.iter_mut().zip(cutoffs) {
                        filter.set(cutoff, program.resonance, rate);
                    }
                }
                Some(kind) => {
                    for (unit, cutoff) in voice.units.iter_mut().zip(cutoffs) {
                        unit.set(kind, cutoff, program.resonance, program.filter_morph, rate);
                    }
                }
            }
            for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                let mut sum = 0.0;
                for osc in 0..program.oscillators() {
                    if voice.players[osc].is_active() {
                        let Some(sample) = context.sample(voice, osc) else {
                            voice.players[osc].stop();
                            continue;
                        };
                        let x = voice.players[osc].next(sample, voice.steps[osc] * factor);
                        let filtered = if program.filter.is_some() {
                            voice.units[osc].process(x)
                        } else {
                            voice.filters[osc].process(x)
                        };
                        sum += voice.osc_gain[osc] * filtered;
                    }
                }
                voice.filter_env.next_level();
                let mut amp = voice.amp.next_level() * voice.gain * voice.fade;
                if kit_on {
                    amp *= kit_gain;
                }
                if voice.fade_step > 0.0 {
                    voice.fade = (voice.fade - voice.fade_step).max(0.0);
                }
                *l += sum * amp * pan_left;
                *r += sum * amp * pan_right;
            }
            voice.pitch_env.advance(frames);
            voice.time += frames as f32 / rate;
            let sounding = voice.players[..program.oscillators()]
                .iter()
                .any(SamplePlayer::is_active);
            if voice.amp.is_idle() || !sounding || voice.fade <= 0.0 {
                voice.active = false;
                return;
            }
        }
    }

    /// Run the Mod kit of voice `slot` for one chunk of `frames` and write
    /// the modulated parameter values into `values`. `lfo` is the value of
    /// the LFO of the program.
    fn run_kit(
        slot: usize,
        voice: &Voice,
        kit: &mut KitVoices<POOL, PARAM_COUNT>,
        context: &RenderContext<'_>,
        lfo: f32,
        frames: usize,
        values: &mut [f32; PARAM_COUNT],
    ) {
        let (bend, modulation, pressure) = context.expression;
        let seconds = frames as f32 / context.rate;
        kit.run(
            slot,
            context.transport,
            seconds,
            |sources: &mut SourceValues| {
                let mut set = |source: Source, value: f32| sources[source.index()] = value;
                set(Source::Lfo(0), lfo);
                set(Source::Env(0), voice.amp.level());
                set(Source::Env(1), voice.filter_env.level());
                set(Source::Velocity, voice.velocity);
                set(Source::Key, (voice.note - 64.0) / 64.0);
                set(Source::ModWheel, modulation);
                set(Source::PitchBend, bend);
                set(Source::Aftertouch, pressure);
                set(Source::Random, voice.random);
            },
        );
        kit.values(slot, &PARAMS, context.values, values);
    }
}

impl SynthEngine for Engine {
    fn set_param(&mut self, index: usize, value: f32) {
        let Some(slot) = self.values.get_mut(index) else {
            return;
        };
        *slot = value;
        match index {
            i if i < index::PROGRAM_SIZE => self.edit = Program::from_values(&self.values),
            i if i < index::MODE => self.update_effects(),
            index::MODE => self.combi = value >= 0.5,
            index::VOICES => {
                let step = (value.round().max(0.0) as usize).min(VOICE_COUNTS.len() - 1);
                self.voice_limit = VOICE_COUNTS[step];
            }
            i if i >= FIRST_PARAMS => self.edit = Program::from_values(&self.values),
            i => {
                let t = (i - index::TIMBRE_START) / index::TIMBRE_SIZE;
                self.timbres[t] = Timbre::from_values(&self.values, t);
            }
        }
    }

    fn note_on(&mut self, key: u8, velocity: f32) {
        self.note_on_channel(0, key, velocity);
    }

    fn note_off(&mut self, key: u8) {
        for (slot, voice) in self.voices.iter_mut().enumerate() {
            if voice.active && voice.key == key {
                Self::release(voice, &self.edit, &self.factory, self.rate);
                self.kit.release(slot);
            }
        }
    }

    fn note_on_channel(&mut self, channel: u8, key: u8, velocity: f32) {
        if !self.combi {
            self.start_voice(NoteStart {
                program: None,
                key,
                channel,
                note: f32::from(key),
                velocity,
                gain: 1.0,
                pan: 0.0,
            });
            return;
        }
        let velocity_step = (velocity * 127.0).round().clamp(1.0, 127.0) as u8;
        for t in 0..TIMBRES {
            let timbre = self.timbres[t];
            if timbre.accepts(channel, key, velocity_step) {
                let program = (timbre.program >= 2).then(|| timbre.program - 2);
                self.start_voice(NoteStart {
                    program,
                    key,
                    channel,
                    note: f32::from(key) + timbre.transpose,
                    velocity,
                    gain: timbre.gain,
                    pan: timbre.pan,
                });
            }
        }
    }

    fn note_off_channel(&mut self, channel: u8, key: u8) {
        for (slot, voice) in self.voices.iter_mut().enumerate() {
            if voice.active && voice.key == key && voice.channel == channel {
                Self::release(voice, &self.edit, &self.factory, self.rate);
                self.kit.release(slot);
            }
        }
    }

    fn set_expression(&mut self, expression: &Expression) {
        self.bend = expression.bend;
        self.modulation = expression.modulation;
        self.pressure = expression.pressure;
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], transport: &TransportInfo) {
        left.fill(0.0);
        right.fill(0.0);
        let context = RenderContext {
            edit: &self.edit,
            factory: &self.factory,
            bank: &self.bank,
            user: self.user.downcast_ref(),
            expression: (self.bend, self.modulation, self.pressure),
            rate: self.rate,
            transport,
            values: &self.values,
        };
        let sounds = self.voices.iter().any(|voice| voice.active);
        for (slot, voice) in self.voices.iter_mut().enumerate() {
            if voice.active {
                Self::render_voice(slot, voice, &mut self.kit, &context, left, right);
            }
        }
        if silence::skips() && !sounds {
            process_pair_silence(&mut self.effects, self.parallel, left, right);
            return;
        }
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            (*l, *r) = process_pair(&mut self.effects, self.parallel, *l, *r);
        }
    }

    fn swap_kit(&mut self, kit: &mut Kit) {
        self.kit.swap(kit);
    }

    fn swap_data(&mut self, data: &mut Box<dyn Any + Send>) {
        if data.is::<UserBank>() {
            std::mem::swap(&mut self.user, data);
            // The voices of the old user samples stop: their samples go with the old bank.
            for voice in &mut self.voices {
                if voice.user.iter().any(|u| *u) {
                    voice.active = false;
                }
            }
        }
    }

    fn reset(&mut self) {
        for voice in &mut self.voices {
            voice.active = false;
        }
        for slot in &mut self.effects {
            slot.reset();
        }
    }
}

impl Engine {
    /// Release a voice: the envelopes go to their release stage.
    fn release(voice: &mut Voice, edit: &Program, factory: &[Program], rate: f32) {
        if voice.released {
            return;
        }
        let program = program_of(edit, factory, voice.program);
        voice.released = true;
        voice.amp.gate_off();
        voice.filter_env.gate_off();
        let current = voice.pitch_env.value();
        voice.pitch_env.start(
            current,
            program.pitch_release_level,
            program.pitch_release,
            rate,
        );
    }
}

#[cfg(test)]
mod tests;
