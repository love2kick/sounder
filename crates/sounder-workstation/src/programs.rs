//! The factory programs and combis of Workstation.
//!
//! A preset is a name and the parameter values that differ from the
//! defaults, as (parameter ID, value). The programs are also the programs
//! that a combi timbre can play ([`TIMBRE_STEPS`]).

use crate::index::*;

/// Give a preset change for the parameter at `index`: (ID, value). The ID is the index + 1.
const fn p(index: usize, value: f64) -> (u32, f64) {
    (index as u32 + 1, value)
}

/// Give a preset change for parameter `field` of timbre `timbre` (1 to 8).
const fn t(timbre: usize, field: usize, value: f64) -> (u32, f64) {
    p(crate::index::timbre(timbre - 1, field), value)
}

// The multisample steps (see `samples::MULTISAMPLES`).
const STRINGS: f64 = 1.0;
const CELLO: f64 = 2.0;
const TRUMPET: f64 = 3.0;
const HORN: f64 = 4.0;
const FLUTE: f64 = 5.0;
const HARP: f64 = 6.0;
const MARIMBA: f64 = 7.0;
const GLOCK: f64 = 8.0;
const ORGAN: f64 = 9.0;
const BRIGHT_ORGAN: f64 = 10.0;
const CHOIR: f64 = 11.0;
const BELL: f64 = 12.0;
const PICK_BASS: f64 = 13.0;
const SAW: f64 = 14.0;
const SQUARE: f64 = 15.0;
const PULSE: f64 = 16.0;
const SINE: f64 = 17.0;
const NOISE: f64 = 18.0;
const DRUMS: f64 = 19.0;

// The effect type steps (see `effects::EFFECT_TYPES`).
const HALL: f64 = 1.0;
const ROOM: f64 = 2.0;
const DELAY: f64 = 3.0;
const CHORUS: f64 = 4.0;
const PHASER: f64 = 6.0;
const ENSEMBLE: f64 = 7.0;
const EXCITER: f64 = 8.0;
const DISTORTION: f64 = 9.0;

/// The octave steps: 2 is the key.
const OCTAVE_DOWN: f64 = 1.0;
const OCTAVE_UP: f64 = 3.0;

/// The number of factory programs.
pub const PROGRAM_COUNT: usize = 32;

/// The factory programs: a name and the changes from the default values.
pub const PROGRAMS: [(&str, &[(u32, f64)]); PROGRAM_COUNT] = [
    (
        "Upright Piano",
        &[
            p(CUTOFF, 12_000.0),
            p(VELOCITY_CUTOFF, 1.5),
            p(AMP_RELEASE, 0.4),
            p(VELOCITY_LEVEL, 0.8),
            p(FX1_TYPE, ROOM),
            p(FX1_MIX, 0.2),
        ],
    ),
    (
        "Bright Piano",
        &[
            p(VELOCITY_CUTOFF, 1.0),
            p(AMP_RELEASE, 0.4),
            p(FX1_TYPE, EXCITER),
            p(FX1_MIX, 0.6),
            p(FX1_A, 0.5),
            p(FX1_B, 0.5),
            p(FX2_TYPE, ROOM),
            p(FX2_MIX, 0.2),
        ],
    ),
    (
        "Piano Pad",
        &[
            p(OSC_MODE, 1.0),
            p(OSC2_SAMPLE, STRINGS),
            p(OSC2_LEVEL, -8.0),
            p(AMP_RELEASE, 1.2),
            p(FX1_TYPE, CHORUS),
            p(FX1_MIX, 0.3),
            p(FX2_TYPE, HALL),
            p(FX2_MIX, 0.3),
        ],
    ),
    (
        "Ensemble Strings",
        &[
            p(OSC1_SAMPLE, STRINGS),
            p(AMP_ATTACK, 0.25),
            p(AMP_RELEASE, 0.8),
            p(CUTOFF, 9_000.0),
            p(VELOCITY_CUTOFF, 1.0),
            p(FX1_TYPE, HALL),
            p(FX1_MIX, 0.35),
        ],
    ),
    (
        "Slow Strings",
        &[
            p(OSC_MODE, 1.0),
            p(OSC1_SAMPLE, STRINGS),
            p(OSC2_SAMPLE, CELLO),
            p(OSC2_OCTAVE, OCTAVE_DOWN),
            p(OSC2_LEVEL, -4.0),
            p(AMP_ATTACK, 0.9),
            p(AMP_RELEASE, 1.5),
            p(CUTOFF, 7_000.0),
            p(FX1_TYPE, ENSEMBLE),
            p(FX1_MIX, 0.3),
            p(FX2_TYPE, HALL),
            p(FX2_MIX, 0.4),
        ],
    ),
    (
        "Cello Solo",
        &[
            p(OSC1_SAMPLE, CELLO),
            p(AMP_ATTACK, 0.08),
            p(AMP_RELEASE, 0.5),
            p(LFO_PITCH, 10.0),
            p(LFO_DELAY, 0.6),
            p(FX1_TYPE, ROOM),
            p(FX1_MIX, 0.3),
        ],
    ),
    (
        "Brass Section",
        &[
            p(OSC_MODE, 1.0),
            p(OSC1_SAMPLE, TRUMPET),
            p(OSC2_SAMPLE, HORN),
            p(OSC2_OCTAVE, OCTAVE_DOWN),
            p(OSC2_LEVEL, -3.0),
            p(AMP_ATTACK, 0.04),
            p(AMP_RELEASE, 0.3),
            p(CUTOFF, 1_800.0),
            p(FILTER_ENV, 2.0),
            p(FILTER_DECAY, 0.4),
            p(FILTER_SUSTAIN, 0.6),
            p(VELOCITY_CUTOFF, 1.0),
            p(FX1_TYPE, ROOM),
            p(FX1_MIX, 0.25),
        ],
    ),
    (
        "Solo Trumpet",
        &[
            p(OSC1_SAMPLE, TRUMPET),
            p(AMP_ATTACK, 0.02),
            p(AMP_RELEASE, 0.25),
            p(LFO_PITCH, 8.0),
            p(LFO_DELAY, 0.5),
            p(FX1_TYPE, ROOM),
            p(FX1_MIX, 0.25),
        ],
    ),
    (
        "French Horn",
        &[
            p(OSC1_SAMPLE, HORN),
            p(AMP_ATTACK, 0.06),
            p(AMP_RELEASE, 0.5),
            p(FX1_TYPE, HALL),
            p(FX1_MIX, 0.3),
        ],
    ),
    (
        "Flute",
        &[
            p(OSC1_SAMPLE, FLUTE),
            p(AMP_ATTACK, 0.05),
            p(AMP_RELEASE, 0.3),
            p(LFO_PITCH, 6.0),
            p(LFO_DELAY, 0.4),
            p(FX1_TYPE, ROOM),
            p(FX1_MIX, 0.3),
        ],
    ),
    (
        "Breath Flute",
        &[
            p(OSC_MODE, 1.0),
            p(OSC1_SAMPLE, FLUTE),
            p(OSC2_SAMPLE, NOISE),
            p(OSC2_LEVEL, -26.0),
            p(OSC2_CUTOFF, -1.0),
            p(CUTOFF, 6_000.0),
            p(AMP_ATTACK, 0.08),
            p(AMP_RELEASE, 0.4),
            p(FX1_TYPE, HALL),
            p(FX1_MIX, 0.35),
        ],
    ),
    (
        "Harp",
        &[
            p(OSC1_SAMPLE, HARP),
            p(AMP_RELEASE, 1.5),
            p(FX1_TYPE, HALL),
            p(FX1_MIX, 0.3),
        ],
    ),
    (
        "Marimba",
        &[
            p(OSC1_SAMPLE, MARIMBA),
            p(AMP_RELEASE, 0.8),
            p(FX1_TYPE, ROOM),
            p(FX1_MIX, 0.2),
        ],
    ),
    (
        "Glockenspiel",
        &[
            p(OSC1_SAMPLE, GLOCK),
            p(AMP_RELEASE, 1.2),
            p(LEVEL, -9.0),
            p(FX1_TYPE, HALL),
            p(FX1_MIX, 0.3),
        ],
    ),
    (
        "Mallet Stack",
        &[
            p(OSC_MODE, 1.0),
            p(OSC1_SAMPLE, MARIMBA),
            p(OSC2_SAMPLE, GLOCK),
            p(OSC2_LEVEL, -12.0),
            p(AMP_RELEASE, 0.9),
            p(FX1_TYPE, DELAY),
            p(FX1_MIX, 0.2),
            p(FX1_A, 0.55),
            p(FX1_B, 0.3),
            p(FX2_TYPE, HALL),
            p(FX2_MIX, 0.25),
        ],
    ),
    (
        "Drawbar Organ",
        &[
            p(OSC1_SAMPLE, ORGAN),
            p(AMP_ATTACK, 0.005),
            p(AMP_RELEASE, 0.05),
            p(VELOCITY_LEVEL, 0.0),
            p(LEVEL, -12.0),
            p(FX1_TYPE, ENSEMBLE),
            p(FX1_MIX, 0.4),
            p(FX1_A, 0.6),
            p(FX2_TYPE, ROOM),
            p(FX2_MIX, 0.2),
        ],
    ),
    (
        "Bright Organ",
        &[
            p(OSC1_SAMPLE, BRIGHT_ORGAN),
            p(AMP_ATTACK, 0.005),
            p(AMP_RELEASE, 0.05),
            p(VELOCITY_LEVEL, 0.0),
            p(LEVEL, -12.0),
            p(FX1_TYPE, PHASER),
            p(FX1_MIX, 0.4),
            p(FX1_A, 0.3),
            p(FX2_TYPE, ROOM),
            p(FX2_MIX, 0.2),
        ],
    ),
    (
        "Rock Organ",
        &[
            p(OSC_MODE, 1.0),
            p(OSC1_SAMPLE, ORGAN),
            p(OSC2_SAMPLE, BRIGHT_ORGAN),
            p(OSC2_LEVEL, -4.0),
            p(AMP_ATTACK, 0.005),
            p(AMP_RELEASE, 0.05),
            p(VELOCITY_LEVEL, 0.0),
            p(LEVEL, -14.0),
            p(FX1_TYPE, DISTORTION),
            p(FX1_MIX, 0.6),
            p(FX1_A, 0.3),
            p(FX1_B, 0.4),
            p(FX2_TYPE, ROOM),
            p(FX2_MIX, 0.2),
        ],
    ),
    (
        "Choir",
        &[
            p(OSC1_SAMPLE, CHOIR),
            p(AMP_ATTACK, 0.3),
            p(AMP_RELEASE, 1.0),
            p(CUTOFF, 6_000.0),
            p(LEVEL, -13.0),
            p(FX1_TYPE, HALL),
            p(FX1_MIX, 0.4),
        ],
    ),
    (
        "Choir Pad",
        &[
            p(OSC_MODE, 1.0),
            p(OSC1_SAMPLE, CHOIR),
            p(OSC2_SAMPLE, STRINGS),
            p(OSC2_LEVEL, -6.0),
            p(AMP_ATTACK, 0.6),
            p(AMP_RELEASE, 1.5),
            p(CUTOFF, 5_000.0),
            p(FX1_TYPE, ENSEMBLE),
            p(FX1_MIX, 0.3),
            p(FX2_TYPE, HALL),
            p(FX2_MIX, 0.4),
        ],
    ),
    (
        "Bell",
        &[
            p(OSC1_SAMPLE, BELL),
            p(AMP_RELEASE, 1.5),
            p(FX1_TYPE, HALL),
            p(FX1_MIX, 0.35),
        ],
    ),
    (
        "Bell Pad",
        &[
            p(OSC_MODE, 1.0),
            p(OSC1_SAMPLE, BELL),
            p(OSC2_SAMPLE, CHOIR),
            p(OSC2_LEVEL, -6.0),
            p(AMP_RELEASE, 1.8),
            p(FX1_TYPE, DELAY),
            p(FX1_MIX, 0.25),
            p(FX1_A, 0.7),
            p(FX1_B, 0.4),
            p(FX2_TYPE, HALL),
            p(FX2_MIX, 0.4),
        ],
    ),
    (
        "Pick Bass",
        &[
            p(OSC1_SAMPLE, PICK_BASS),
            p(AMP_RELEASE, 0.1),
            p(CUTOFF, 4_000.0),
            p(VELOCITY_CUTOFF, 1.0),
        ],
    ),
    (
        "Synth Bass",
        &[
            p(OSC1_SAMPLE, SAW),
            p(OSC1_OCTAVE, OCTAVE_DOWN),
            p(CUTOFF, 250.0),
            p(RESONANCE, 0.4),
            p(FILTER_ENV, 4.0),
            p(FILTER_DECAY, 0.25),
            p(FILTER_SUSTAIN, 0.1),
            p(KEY_TRACK, 0.3),
            p(AMP_RELEASE, 0.08),
            p(LEVEL, -15.0),
        ],
    ),
    (
        "Saw Lead",
        &[
            p(OSC_MODE, 1.0),
            p(OSC1_SAMPLE, SAW),
            p(OSC2_SAMPLE, SAW),
            p(OSC2_DETUNE, 12.0),
            p(CUTOFF, 3_000.0),
            p(FILTER_ENV, 1.0),
            p(FILTER_DECAY, 0.4),
            p(FILTER_SUSTAIN, 0.5),
            p(AMP_RELEASE, 0.2),
            p(LEVEL, -14.0),
            p(FX1_TYPE, DELAY),
            p(FX1_MIX, 0.25),
            p(FX1_A, 0.6),
            p(FX1_B, 0.4),
        ],
    ),
    (
        "Square Lead",
        &[
            p(OSC1_SAMPLE, SQUARE),
            p(CUTOFF, 4_000.0),
            p(LFO_PITCH, 8.0),
            p(LFO_DELAY, 0.4),
            p(AMP_RELEASE, 0.15),
            p(LEVEL, -12.0),
            p(FX1_TYPE, DELAY),
            p(FX1_MIX, 0.2),
            p(FX1_A, 0.5),
            p(FX1_B, 0.35),
        ],
    ),
    (
        "Pulse Pad",
        &[
            p(OSC_MODE, 1.0),
            p(OSC1_SAMPLE, PULSE),
            p(OSC2_SAMPLE, SAW),
            p(OSC2_DETUNE, -9.0),
            p(OSC2_LEVEL, -4.0),
            p(CUTOFF, 1_500.0),
            p(LFO_FILTER, 0.6),
            p(LFO_RATE, 0.3),
            p(LFO_WAVE, 0.0),
            p(LFO_DELAY, 0.0),
            p(AMP_ATTACK, 0.5),
            p(AMP_RELEASE, 1.2),
            p(LEVEL, -14.0),
            p(FX1_TYPE, ENSEMBLE),
            p(FX1_MIX, 0.4),
            p(FX2_TYPE, HALL),
            p(FX2_MIX, 0.35),
        ],
    ),
    (
        "Soft Sine",
        &[
            p(OSC_MODE, 1.0),
            p(OSC1_SAMPLE, SINE),
            p(OSC2_SAMPLE, SINE),
            p(OSC2_OCTAVE, OCTAVE_UP),
            p(OSC2_LEVEL, -14.0),
            p(AMP_ATTACK, 0.01),
            p(AMP_RELEASE, 0.6),
            p(LEVEL, -17.0),
            p(FX1_TYPE, HALL),
            p(FX1_MIX, 0.3),
        ],
    ),
    (
        "Noise Sweep",
        &[
            p(OSC1_SAMPLE, NOISE),
            p(CUTOFF, 300.0),
            p(RESONANCE, 0.6),
            p(KEY_TRACK, 1.0),
            p(FILTER_ENV, 6.0),
            p(FILTER_ATTACK, 2.0),
            p(FILTER_DECAY, 3.0),
            p(FILTER_SUSTAIN, 0.0),
            p(AMP_ATTACK, 0.2),
            p(AMP_RELEASE, 1.5),
            p(LEVEL, -14.0),
            p(FX1_TYPE, HALL),
            p(FX1_MIX, 0.4),
        ],
    ),
    (
        "Drum Kit",
        &[
            p(OSC1_SAMPLE, DRUMS),
            p(KEY_TRACK, 0.0),
            p(AMP_RELEASE, 2.0),
            p(VELOCITY_LEVEL, 0.8),
            p(FX1_TYPE, ROOM),
            p(FX1_MIX, 0.12),
        ],
    ),
    (
        "Glass Pad",
        &[
            p(OSC_MODE, 1.0),
            p(OSC1_SAMPLE, STRINGS),
            p(OSC2_SAMPLE, GLOCK),
            p(OSC2_LEVEL, -14.0),
            p(AMP_ATTACK, 0.4),
            p(AMP_RELEASE, 1.5),
            p(FX1_TYPE, DELAY),
            p(FX1_MIX, 0.25),
            p(FX1_A, 0.7),
            p(FX1_B, 0.45),
            p(FX2_TYPE, HALL),
            p(FX2_MIX, 0.4),
        ],
    ),
    (
        "Synth Brass",
        &[
            p(OSC_MODE, 1.0),
            p(OSC1_SAMPLE, SAW),
            p(OSC2_SAMPLE, SAW),
            p(OSC2_DETUNE, 8.0),
            p(CUTOFF, 800.0),
            p(FILTER_ENV, 3.0),
            p(FILTER_ATTACK, 0.05),
            p(FILTER_DECAY, 0.5),
            p(FILTER_SUSTAIN, 0.4),
            p(AMP_ATTACK, 0.03),
            p(AMP_RELEASE, 0.25),
            p(LEVEL, -14.0),
            p(FX1_TYPE, CHORUS),
            p(FX1_MIX, 0.3),
            p(FX2_TYPE, ROOM),
            p(FX2_MIX, 0.2),
        ],
    ),
];

/// Give the timbre program step of a factory program (2 + the index in [`PROGRAMS`]).
///
/// # Panics
///
/// Panics (at compile time in a constant) if no program has the name.
const fn program_step(name: &str) -> f64 {
    let mut i = 0;
    while i < PROGRAMS.len() {
        if str_eq(PROGRAMS[i].0, name) {
            return (i + 2) as f64;
        }
        i += 1;
    }
    panic!("no factory program with this name");
}

const fn str_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Give the changes of a timbre that plays a program on all keys at full level.
const fn layer(timbre: usize, program: &str) -> (u32, f64) {
    t(timbre, T_PROGRAM, program_step(program))
}

const COMBI: (u32, f64) = p(MODE, 1.0);

/// The factory combis: a name and the changes from the default values.
pub const COMBIS: [(&str, &[(u32, f64)]); 10] = [
    (
        "Combi Piano Strings",
        &[
            COMBI,
            layer(1, "Upright Piano"),
            layer(2, "Ensemble Strings"),
            t(2, T_LEVEL, -7.0),
            p(FX1_TYPE, HALL),
            p(FX1_MIX, 0.3),
        ],
    ),
    (
        "Combi Bass and Piano",
        &[
            COMBI,
            layer(1, "Pick Bass"),
            t(1, T_KEY_HIGH, 54.0),
            layer(2, "Upright Piano"),
            t(2, T_KEY_LOW, 55.0),
            p(FX1_TYPE, ROOM),
            p(FX1_MIX, 0.2),
        ],
    ),
    (
        "Combi Velocity Piano",
        &[
            COMBI,
            layer(1, "Upright Piano"),
            t(1, T_VELOCITY_HIGH, 100.0),
            layer(2, "Bright Piano"),
            t(2, T_VELOCITY_LOW, 101.0),
            p(FX1_TYPE, HALL),
            p(FX1_MIX, 0.25),
        ],
    ),
    (
        "Combi Orchestra",
        &[
            COMBI,
            layer(1, "Ensemble Strings"),
            layer(2, "Brass Section"),
            t(2, T_VELOCITY_LOW, 90.0),
            t(2, T_LEVEL, -4.0),
            layer(3, "Cello Solo"),
            t(3, T_KEY_HIGH, 59.0),
            t(3, T_LEVEL, -3.0),
            p(FX1_TYPE, HALL),
            p(FX1_MIX, 0.35),
        ],
    ),
    (
        "Combi Choir and Bells",
        &[
            COMBI,
            layer(1, "Choir"),
            t(1, T_LEVEL, -4.0),
            layer(2, "Bell"),
            t(2, T_TRANSPOSE, 12.0),
            t(2, T_LEVEL, -10.0),
            p(FX1_TYPE, DELAY),
            p(FX1_MIX, 0.2),
            p(FX1_A, 0.65),
            p(FX2_TYPE, HALL),
            p(FX2_MIX, 0.4),
        ],
    ),
    (
        "Combi Organ and Bass",
        &[
            COMBI,
            layer(1, "Pick Bass"),
            t(1, T_KEY_HIGH, 47.0),
            layer(2, "Drawbar Organ"),
            t(2, T_KEY_LOW, 48.0),
            p(FX1_TYPE, ENSEMBLE),
            p(FX1_MIX, 0.3),
            p(FX2_TYPE, ROOM),
            p(FX2_MIX, 0.2),
        ],
    ),
    (
        "Combi Big Pad",
        &[
            COMBI,
            layer(1, "Pulse Pad"),
            layer(2, "Choir Pad"),
            t(2, T_LEVEL, -8.0),
            layer(3, "Slow Strings"),
            t(3, T_LEVEL, -8.0),
            t(1, T_LEVEL, -4.0),
            t(1, T_PAN, -0.4),
            t(3, T_PAN, 0.4),
            p(FX1_TYPE, ENSEMBLE),
            p(FX1_MIX, 0.3),
            p(FX2_TYPE, HALL),
            p(FX2_MIX, 0.45),
            p(FX_ROUTING, 1.0),
        ],
    ),
    (
        "Combi Mallets",
        &[
            COMBI,
            layer(1, "Marimba"),
            layer(2, "Glockenspiel"),
            t(2, T_TRANSPOSE, 12.0),
            t(2, T_LEVEL, -6.0),
            layer(3, "Harp"),
            t(3, T_LEVEL, -5.0),
            p(FX1_TYPE, DELAY),
            p(FX1_MIX, 0.2),
            p(FX1_A, 0.55),
            p(FX2_TYPE, HALL),
            p(FX2_MIX, 0.3),
        ],
    ),
    (
        "Combi Wide Stack",
        &[
            COMBI,
            layer(1, "Saw Lead"),
            t(1, T_PAN, -0.7),
            t(1, T_LEVEL, -6.0),
            layer(2, "Square Lead"),
            t(2, T_PAN, 0.7),
            t(2, T_LEVEL, -6.0),
            layer(3, "Synth Brass"),
            t(3, T_LEVEL, -9.0),
            layer(4, "Soft Sine"),
            t(4, T_TRANSPOSE, -12.0),
            t(4, T_LEVEL, -6.0),
            p(FX1_TYPE, CHORUS),
            p(FX1_MIX, 0.3),
            p(FX2_TYPE, DELAY),
            p(FX2_MIX, 0.2),
            p(FX2_A, 0.6),
        ],
    ),
    (
        "Combi Drums and Bass",
        &[
            COMBI,
            layer(1, "Drum Kit"),
            t(1, T_KEY_LOW, 36.0),
            t(1, T_KEY_HIGH, 51.0),
            layer(2, "Synth Bass"),
            t(2, T_KEY_LOW, 52.0),
            t(2, T_TRANSPOSE, -12.0),
            p(FX1_TYPE, ROOM),
            p(FX1_MIX, 0.15),
        ],
    ),
];

/// The steps of the timbre program parameter: off, the Edit program, then the factory programs.
pub static TIMBRE_STEPS: [&str; PROGRAM_COUNT + 2] = timbre_steps();

const fn timbre_steps() -> [&'static str; PROGRAM_COUNT + 2] {
    let mut out = [""; PROGRAM_COUNT + 2];
    out[0] = "Off";
    out[1] = "Edit";
    let mut i = 0;
    while i < PROGRAM_COUNT {
        out[i + 2] = PROGRAMS[i].0;
        i += 1;
    }
    out
}

/// Give all factory presets for the preset files: "Init", the programs, then the combis.
pub fn factory_presets() -> Vec<(&'static str, &'static [(u32, f64)])> {
    let init: (&str, &[(u32, f64)]) = ("Init", &[]);
    std::iter::once(init)
        .chain(PROGRAMS)
        .chain(COMBIS)
        .collect()
}
