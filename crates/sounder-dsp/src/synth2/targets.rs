//! The sources and the targets of the matrix.

use sounder_modkit::{Route, Source};

use super::fx::FX_TARGETS;
use super::params::{
    AMOUNT, AMP_LEVEL, FILTER_BALANCE, FILTER1, FILTER1_MORPH, FILTER2, FILTER2_MORPH, FM,
    INSERT_AMOUNT, INSERT_FEEDBACK, INSERT_FREQ, INSERT_MIX, INSERT_PARAMS, INSERT1, KEY_TRACK,
    MACROS, NOISE_LEVEL, NOISE_PITCH, OSC_WARPS, PARAM_COUNT, RING, SLOT_ON1, SLOTS, SOURCE,
    SUB_LEVEL, TARGET, TRANSPOSE, UNISON_BLEND, UNISON_CURVE, UNISON_DETUNE, UNISON_SPREAD,
    UNISON_WARP_SPREAD, WARP_OVERSAMPLE, WARP_PARAMS, WARP1_AMOUNT, WARP2_AMOUNT, slot_param,
};

/// The modulation sources, in the order of the steps of a slot source.
///
/// Ranges: envelopes, velocity, mod wheel, aftertouch, note pressure, note
/// slide and macros from 0 to 1. LFOs, key (-1 at C-1 to 1 at G9), pitch
/// bend, note bend and random (a new value for each note) from -1 to 1.
pub const SOURCE_NAMES: &[&str] = &[
    "Off",
    "Amp env",
    "Filter env",
    "Mod env",
    "LFO 1",
    "LFO 2",
    "Velocity",
    "Key",
    "Mod wheel",
    "Pitch bend",
    "Aftertouch",
    "Note pressure",
    "Note slide",
    "Random",
    "Macro 1",
    "Macro 2",
    "Macro 3",
    "Macro 4",
    "Macro 5",
    "Macro 6",
    "Macro 7",
    "Macro 8",
    "Note bend",
];

/// Source step: the amp envelope.
pub const SRC_AMP_ENV: usize = 1;

/// Source step: the filter envelope.
pub const SRC_FILTER_ENV: usize = 2;

/// Source step: the mod envelope.
pub const SRC_MOD_ENV: usize = 3;

/// Source step: LFO 1.
pub const SRC_LFO1: usize = 4;

/// Source step: the velocity.
pub const SRC_VELOCITY: usize = 6;

/// Source step: the key.
pub const SRC_KEY: usize = 7;

/// Source step: the mod wheel.
pub const SRC_MOD_WHEEL: usize = 8;

/// Source step: the pitch bend.
pub const SRC_PITCH_BEND: usize = 9;

/// Source step: the channel aftertouch.
pub const SRC_AFTERTOUCH: usize = 10;

/// Source step: the pressure of the note (polyphonic aftertouch, MPE pressure).
pub const SRC_NOTE_PRESSURE: usize = 11;

/// Source step: the slide of the note (MPE, CC 74 on the note channel).
pub const SRC_NOTE_SLIDE: usize = 12;

/// Source step: a random value for each note.
pub const SRC_RANDOM: usize = 13;

/// Source step: macro 1. Macros 2 to 8 follow.
pub const SRC_MACRO1: usize = 14;

/// Source step: the pitch bend of the note (MPE), from -1 to 1 over the MPE range.
/// It is after the macros, so the steps of saved projects stay the same.
pub const SRC_NOTE_BEND: usize = 22;

/// Give the kit source of a step of [`SOURCE_NAMES`] (`Off` for step 0 or a step out of range).
pub fn kit_source(step: usize) -> Source {
    match step {
        SRC_AMP_ENV => Source::Env(0),
        SRC_FILTER_ENV => Source::Env(1),
        SRC_MOD_ENV => Source::Env(2),
        SRC_LFO1 => Source::Lfo(0),
        5 => Source::Lfo(1),
        SRC_VELOCITY => Source::Velocity,
        SRC_KEY => Source::Key,
        SRC_MOD_WHEEL => Source::ModWheel,
        SRC_PITCH_BEND => Source::PitchBend,
        SRC_AFTERTOUCH => Source::Aftertouch,
        SRC_NOTE_PRESSURE => Source::NotePressure,
        SRC_NOTE_SLIDE => Source::NoteSlide,
        SRC_RANDOM => Source::Random,
        SRC_NOTE_BEND => Source::NoteBend,
        step if (SRC_MACRO1..SRC_MACRO1 + MACROS).contains(&step) => {
            Source::Macro((step - SRC_MACRO1) as u8)
        }
        _ => Source::Off,
    }
}

/// Give the name of a kit source in this synth: envelopes 1 to 3 are the
/// amp, filter and mod envelopes.
pub fn source_name(source: Source) -> &'static str {
    match source {
        Source::Env(0) => "Amp env",
        Source::Env(1) => "Filter env",
        Source::Env(2) => "Mod env",
        other => other.name(),
    }
}

/// Tell if a route can modulate parameter `index`: the targets of the slots
/// ([`TARGETS`]), the key tracking and the morph of the filters, the warp
/// amounts, the warp spread, the noise pitch and the amount, frequency,
/// feedback and mix of the inserts.
pub fn is_mod_target(index: usize) -> bool {
    let insert = (INSERT1..WARP_OVERSAMPLE).contains(&index)
        && matches!(
            (index - INSERT1) % INSERT_PARAMS,
            INSERT_AMOUNT | INSERT_FREQ | INSERT_FEEDBACK | INSERT_MIX
        );
    let warp_amount = (OSC_WARPS..UNISON_CURVE).contains(&index)
        && matches!(
            (index - OSC_WARPS) % WARP_PARAMS,
            WARP1_AMOUNT | WARP2_AMOUNT
        );
    TARGETS.contains(&index)
        || index == FILTER1 + KEY_TRACK
        || index == FILTER2 + KEY_TRACK
        || warp_amount
        || index == UNISON_WARP_SPREAD
        || index == NOISE_PITCH
        || index == FILTER1_MORPH
        || index == FILTER2_MORPH
        || insert
        || FX_TARGETS.contains(&index)
}

/// The parameters that the routes of the patch modulate sample by sample.
pub const AUDIO_TARGETS: [usize; 3] = [AMP_LEVEL, FM, RING];

/// Tell if parameter `index` is an audio-rate target (see [`AUDIO_TARGETS`]).
pub(super) fn audio_target(index: u16) -> bool {
    AUDIO_TARGETS.contains(&usize::from(index))
}

/// Give the slots of the matrix with a source and a target as routes of the
/// kit, each with the index of its amount parameter.
pub(super) fn slot_routes(values: &[f32; PARAM_COUNT]) -> impl Iterator<Item = (Route, u16)> + '_ {
    (0..SLOTS).filter_map(move |slot| {
        let source = kit_source(values[slot_param(slot, SOURCE)] as usize);
        let target = values[slot_param(slot, TARGET)] as usize;
        let on = values[SLOT_ON1 + slot] >= 0.5;
        if !on || source == Source::Off || target == 0 || target > TARGETS.len() {
            return None;
        }
        let route = Route::new(source, TARGETS[target - 1] as u16, 0.0);
        Some((route, slot_param(slot, AMOUNT) as u16))
    })
}

/// The parameters that the matrix can modulate, in the order of the target steps after "Off".
pub const TARGETS: [usize; 47] = [
    2,
    4,
    5,
    6,
    7, // Osc 1
    10,
    12,
    13,
    14,
    15, // Osc 2
    18,
    20,
    21,
    22,
    23, // Osc 3
    FM,
    RING,
    SUB_LEVEL,
    NOISE_LEVEL, // Mixer
    UNISON_DETUNE,
    UNISON_SPREAD,
    UNISON_BLEND, // Unison
    36,
    37,
    38,
    40, // Filter 1
    42,
    43,
    44,
    46,
    FILTER_BALANCE, // Filter 2
    49,
    50,
    51,
    52,
    AMP_LEVEL, // Amp
    56,
    57,
    58,
    59, // Filter env
    62,
    63,
    64,
    65, // Mod env
    69,
    75, // LFO rates
    TRANSPOSE,
];

/// The names of the targets: "Off", then the names of the parameters of [`TARGETS`].
pub const TARGET_NAMES: &[&str] = &[
    "Off",
    "Osc 1 shape",
    "Osc 1 semi",
    "Osc 1 fine",
    "Osc 1 level",
    "Osc 1 pan",
    "Osc 2 shape",
    "Osc 2 semi",
    "Osc 2 fine",
    "Osc 2 level",
    "Osc 2 pan",
    "Osc 3 shape",
    "Osc 3 semi",
    "Osc 3 fine",
    "Osc 3 level",
    "Osc 3 pan",
    "FM",
    "Ring mod",
    "Sub level",
    "Noise level",
    "Unison detune",
    "Unison spread",
    "Unison blend",
    "Filter 1 cutoff",
    "Filter 1 resonance",
    "Filter 1 drive",
    "Filter 1 env",
    "Filter 2 cutoff",
    "Filter 2 resonance",
    "Filter 2 drive",
    "Filter 2 env",
    "Filter balance",
    "Amp attack",
    "Amp decay",
    "Amp sustain",
    "Amp release",
    "Amp level",
    "Filter env attack",
    "Filter env decay",
    "Filter env sustain",
    "Filter env release",
    "Mod env attack",
    "Mod env decay",
    "Mod env sustain",
    "Mod env release",
    "LFO 1 rate",
    "LFO 2 rate",
    "Transpose",
];
