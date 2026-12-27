//! The factory presets of the built-in devices, and the test that keeps the
//! preset files in `presets/builtin.<label>/` equal to this table.
//!
//! Run the tests with `SOUNDER_WRITE_PRESETS=1` to write the files again after a change.

use std::path::PathBuf;

use sounder_dsp::effects::eq::{self, PointType};
use sounder_dsp::effects::{glue, limiter};
use sounder_dsp::param::ParamInfo;
use sounder_engine::{device_params, instrument_params};
use sounder_model::{
    ChainInstrument, DeviceId, DeviceKind, DeviceModel, InstrumentKind, MacroMap, MacroTarget,
    PRESET_EXTENSION, PluginPreset, RackChain, RackModel, Zone,
};

use crate::presets;

mod design;
mod effect_tests;
mod gate_tests;
mod synth2;
mod tracks;

/// A preset: the name and the values that differ from the defaults (parameter name, value).
type Preset = (&'static str, &'static [(&'static str, f32)]);

/// The presets of the synth.
const SYNTH: &[Preset] = &[
    ("Init", &[]),
    (
        "Warm pad",
        &[
            ("Detune", 14.0),
            ("Cutoff", 900.0),
            ("Filter env", 1.0),
            ("Attack", 0.6),
            ("Sustain", 0.8),
            ("Release", 1.5),
        ],
    ),
    (
        "Pluck",
        &[
            ("Cutoff", 400.0),
            ("Filter env", 4.0),
            ("Filter decay", 0.15),
            ("Filter sustain", 0.0),
            ("Decay", 0.25),
            ("Sustain", 0.0),
            ("Release", 0.2),
        ],
    ),
    (
        "Square lead",
        &[
            ("Wave", 1.0),
            ("Detune", 4.0),
            ("Cutoff", 3_000.0),
            ("Resonance", 0.3),
            ("Sustain", 0.9),
        ],
    ),
    (
        "Soft bass",
        &[
            ("Wave", 2.0),
            ("Osc 2", 0.2),
            ("Cutoff", 600.0),
            ("Filter env", 1.5),
            ("Decay", 0.3),
            ("Sustain", 0.5),
            ("Release", 0.1),
        ],
    ),
    (
        "Brass",
        &[
            ("Detune", 10.0),
            ("Cutoff", 700.0),
            ("Filter env", 3.0),
            ("Filter decay", 0.4),
            ("Filter sustain", 0.5),
            ("Attack", 0.05),
            ("Sustain", 0.8),
        ],
    ),
];

/// The presets of the sampler.
const SAMPLER: &[Preset] = &[
    ("Init", &[]),
    (
        "One-shot",
        &[("Sustain", 0.0), ("Decay", 2.0), ("Release", 2.0)],
    ),
    ("Soft pad", &[("Attack", 0.4), ("Release", 1.2)]),
    (
        "Short",
        &[("Decay", 0.15), ("Sustain", 0.0), ("Release", 0.05)],
    ),
];

/// The presets of the EQ.
const EQ: &[Preset] = &[
    ("Init", &[]),
    (
        "Low cut and air",
        &[
            ("Point 1 gain", -12.0),
            ("Point 4 gain", 3.0),
            ("Point 4 freq", 10_000.0),
        ],
    ),
    (
        "Warm",
        &[
            ("Point 1 gain", 3.0),
            ("Point 3 gain", -2.0),
            ("Point 4 gain", -4.0),
            ("Point 4 freq", 6_000.0),
        ],
    ),
    (
        "Vocal presence",
        &[
            ("Point 1 freq", 120.0),
            ("Point 1 gain", -6.0),
            ("Point 3 freq", 3_500.0),
            ("Point 3 gain", 3.0),
        ],
    ),
    (
        "Telephone",
        &[
            ("Point 1 freq", 400.0),
            ("Point 1 gain", -18.0),
            ("Point 4 freq", 3_000.0),
            ("Point 4 gain", -18.0),
            ("Point 2 freq", 1_200.0),
            ("Point 2 gain", 6.0),
        ],
    ),
    (
        "3 points",
        &[
            ("Point 1 type", PointType::LowShelf.value()),
            ("Point 1 freq", 100.0),
            ("Point 1 Q", 0.707),
            ("Point 2 type", PointType::Bell.value()),
            ("Point 2 freq", 1_000.0),
            ("Point 2 Q", 1.0),
            ("Point 3 type", PointType::HighShelf.value()),
            ("Point 3 freq", 8_000.0),
            ("Point 3 Q", 0.707),
            ("Point 4 state", eq::STATE_NONE),
        ],
    ),
    (
        "5 points",
        &[
            ("Point 1 type", PointType::LowShelf.value()),
            ("Point 1 freq", 80.0),
            ("Point 1 Q", 0.707),
            ("Point 2 type", PointType::Bell.value()),
            ("Point 2 freq", 250.0),
            ("Point 2 Q", 1.0),
            ("Point 3 type", PointType::Bell.value()),
            ("Point 3 freq", 1_000.0),
            ("Point 3 Q", 1.0),
            ("Point 4 type", PointType::Bell.value()),
            ("Point 4 freq", 4_000.0),
            ("Point 4 Q", 1.0),
            ("Point 5 type", PointType::HighShelf.value()),
            ("Point 5 freq", 10_000.0),
            ("Point 5 Q", 0.707),
            ("Point 5 state", eq::STATE_ON),
        ],
    ),
    (
        "Rumble cut",
        &[
            ("Point 1 type", PointType::LowCut24.value()),
            ("Point 1 freq", 35.0),
            ("Point 1 Q", 0.707),
            ("Point 2 state", eq::STATE_NONE),
            ("Point 3 state", eq::STATE_NONE),
            ("Point 4 state", eq::STATE_NONE),
        ],
    ),
    (
        "Vocal clean",
        &[
            ("Point 1 type", PointType::LowCut12.value()),
            ("Point 1 freq", 90.0),
            ("Point 1 Q", 0.707),
            ("Point 2 type", PointType::Bell.value()),
            ("Point 2 freq", 300.0),
            ("Point 2 gain", -3.0),
            ("Point 2 Q", 1.4),
            ("Point 3 type", PointType::Bell.value()),
            ("Point 3 freq", 3_500.0),
            ("Point 3 gain", 2.5),
            ("Point 3 Q", 1.0),
            ("Point 4 type", PointType::HighShelf.value()),
            ("Point 4 freq", 11_000.0),
            ("Point 4 gain", 2.0),
            ("Point 4 Q", 0.707),
        ],
    ),
    (
        "Kick punch",
        &[
            ("Point 1 type", PointType::LowCut24.value()),
            ("Point 1 freq", 30.0),
            ("Point 1 Q", 0.707),
            ("Point 2 type", PointType::Bell.value()),
            ("Point 2 freq", 60.0),
            ("Point 2 gain", 3.0),
            ("Point 2 Q", 1.2),
            ("Point 3 type", PointType::Bell.value()),
            ("Point 3 freq", 350.0),
            ("Point 3 gain", -4.0),
            ("Point 3 Q", 1.5),
            ("Point 4 type", PointType::Bell.value()),
            ("Point 4 freq", 4_000.0),
            ("Point 4 gain", 3.0),
            ("Point 4 Q", 1.5),
        ],
    ),
    (
        "Hum notch 50 Hz",
        &[
            ("Point 1 type", PointType::Notch.value()),
            ("Point 1 freq", 50.0),
            ("Point 1 Q", 8.0),
            ("Point 2 type", PointType::Notch.value()),
            ("Point 2 freq", 100.0),
            ("Point 2 Q", 8.0),
            ("Point 3 type", PointType::Notch.value()),
            ("Point 3 freq", 150.0),
            ("Point 3 Q", 8.0),
            ("Point 4 state", eq::STATE_NONE),
        ],
    ),
    (
        "Master air",
        &[
            ("Point 1 type", PointType::LowCut12.value()),
            ("Point 1 freq", 25.0),
            ("Point 1 Q", 0.707),
            ("Point 2 type", PointType::Bell.value()),
            ("Point 2 freq", 250.0),
            ("Point 2 gain", -1.0),
            ("Point 2 Q", 0.7),
            ("Point 3 type", PointType::HighShelf.value()),
            ("Point 3 freq", 12_000.0),
            ("Point 3 gain", 1.5),
            ("Point 3 Q", 0.707),
            ("Point 4 state", eq::STATE_NONE),
        ],
    ),
];

/// The presets of the gate. The closed gate is 24 dB quieter, not silent: a sound that never opens
/// the gate must not look like a defect (phase 232).
const GATE: &[Preset] = &[
    ("Init", &[]),
    (
        "Tight drums",
        &[
            ("Threshold", -30.0),
            ("Range", -24.0),
            ("Hold", 0.01),
            ("Release", 0.05),
        ],
    ),
    (
        "Side-chain chop",
        &[
            ("Threshold", -30.0),
            ("Range", -24.0),
            ("Attack", 0.000_5),
            ("Hold", 0.005),
            ("Release", 0.03),
        ],
    ),
    // The presets with the side-chain filter of phase 171.
    (
        "Kick only",
        &[
            ("Threshold", -20.0),
            ("Return", 4.0),
            ("Range", -24.0),
            ("Hold", 0.03),
            ("Release", 0.05),
            ("Side-chain high cut", 200.0),
        ],
    ),
    (
        "Snare without kick",
        &[
            ("Threshold", -24.0),
            ("Return", 4.0),
            ("Range", -24.0),
            ("Attack", 0.000_3),
            ("Hold", 0.05),
            ("Release", 0.12),
            ("Side-chain low cut", 2_000.0),
        ],
    ),
    (
        "Quiet voice pauses",
        &[
            ("Threshold", -42.0),
            ("Return", 8.0),
            ("Range", -14.0),
            ("Attack", 0.003),
            ("Hold", 0.15),
            ("Release", 0.3),
            ("Side-chain low cut", 120.0),
            ("Side-chain high cut", 7_000.0),
        ],
    ),
];

/// The presets of the compressor.
const COMPRESSOR: &[Preset] = &[
    ("Init", &[]),
    (
        "Gentle glue",
        &[
            ("Threshold", -12.0),
            ("Ratio", 2.0),
            ("Attack", 0.03),
            ("Release", 0.3),
            ("Makeup", 2.0),
        ],
    ),
    (
        "Drum punch",
        &[
            ("Threshold", -20.0),
            ("Ratio", 4.0),
            ("Attack", 0.015),
            ("Release", 0.1),
            ("Makeup", 4.0),
        ],
    ),
    (
        "Vocal leveler",
        &[
            ("Threshold", -24.0),
            ("Ratio", 3.0),
            ("Attack", 0.005),
            ("Release", 0.2),
            ("Makeup", 6.0),
        ],
    ),
    (
        "Parallel smash",
        &[
            ("Threshold", -40.0),
            ("Ratio", 20.0),
            ("Attack", 0.001),
            ("Makeup", 12.0),
            ("Mix", 0.3),
        ],
    ),
    (
        "Limiter",
        &[
            ("Threshold", -3.0),
            ("Ratio", 20.0),
            ("Attack", 0.0001),
            ("Release", 0.05),
            ("Knee", 0.0),
            ("Lookahead", 0.005),
        ],
    ),
    // The presets with the functions of phase 169.
    (
        "Bass-safe bus",
        &[
            ("Threshold", -20.0),
            ("Ratio", 2.5),
            ("Attack", 0.02),
            ("Release", 0.12),
            ("Makeup", 2.0),
            ("Detector", 1.0),
            ("Auto release", 1.0),
            ("Side-chain low cut", 150.0),
        ],
    ),
    (
        "Smooth voice RMS",
        &[
            ("Threshold", -24.0),
            ("Ratio", 3.0),
            ("Attack", 0.01),
            ("Release", 0.08),
            ("Knee", 12.0),
            ("Makeup", 4.0),
            ("Detector", 1.0),
            ("Auto release", 1.0),
            ("Side-chain low cut", 100.0),
        ],
    ),
    (
        "Kick pump",
        &[
            ("Threshold", -30.0),
            ("Ratio", 8.0),
            ("Attack", 0.002),
            ("Release", 0.18),
            ("Side-chain high cut", 200.0),
        ],
    ),
    (
        "Tame harsh highs",
        &[
            ("Threshold", -30.0),
            ("Ratio", 3.0),
            ("Attack", 0.002),
            ("Release", 0.06),
            ("Side-chain low cut", 2_000.0),
        ],
    ),
];

/// The presets of the delay.
const DELAY: &[Preset] = &[
    ("Init", &[]),
    (
        "Slapback",
        &[
            ("Sync", 0.0),
            ("Time", 0.09),
            ("Feedback", 0.1),
            ("Mix", 0.25),
        ],
    ),
    ("Dotted eighth", &[("Feedback", 0.45), ("Mix", 0.3)]),
    (
        "Ping-pong quarter",
        &[("Sync", 4.0), ("Ping-pong", 1.0), ("Feedback", 0.4)],
    ),
    (
        "Dark echo",
        &[("Feedback", 0.6), ("High cut", 2_500.0), ("Mix", 0.25)],
    ),
    (
        "Lead dotted duck",
        &[
            ("Feedback", 0.45),
            ("Low cut", 250.0),
            ("High cut", 6_000.0),
            ("Ducking", 0.6),
            ("Mix", 0.28),
        ],
    ),
    (
        "Dub echo",
        &[
            ("Feedback", 0.7),
            ("Drive", 0.45),
            ("Modulation", 0.2),
            ("Mod rate", 0.4),
            ("Low cut", 300.0),
            ("High cut", 2_800.0),
            ("Mix", 1.0),
        ],
    ),
    (
        "Tape slap",
        &[
            ("Sync", 0.0),
            ("Time", 0.11),
            ("Feedback", 0.15),
            ("Drive", 0.3),
            ("Modulation", 0.15),
            ("High cut", 6_000.0),
            ("Mix", 0.2),
        ],
    ),
    (
        "Wide ping-pong",
        &[
            ("Sync", 2.0),
            ("Right time", 1.5),
            ("Ping-pong", 1.0),
            ("Feedback", 0.5),
            ("Mix", 0.3),
        ],
    ),
    (
        "Fill throw",
        &[
            ("Sync", 4.0),
            ("Feedback", 0.75),
            ("Drive", 0.2),
            ("Low cut", 400.0),
            ("High cut", 5_000.0),
            ("Mix", 1.0),
        ],
    ),
    (
        "Ambient wash",
        &[
            ("Sync", 5.0),
            ("Right time", 4.0 / 3.0),
            ("Feedback", 0.8),
            ("Diffusion", 0.85),
            ("Modulation", 0.3),
            ("Mod rate", 0.3),
            ("Low cut", 200.0),
            ("High cut", 4_500.0),
            ("Mix", 0.45),
        ],
    ),
    (
        "Reverse swell",
        &[
            ("Reverse", 1.0),
            ("Sync", 6.0),
            ("Feedback", 0.2),
            ("High cut", 8_000.0),
            ("Mix", 0.5),
        ],
    ),
    (
        "Dark techno",
        &[
            ("Feedback", 0.62),
            ("Drive", 0.55),
            ("Width", 0.7),
            ("Low cut", 150.0),
            ("High cut", 1_800.0),
            ("Ducking", 0.5),
            ("Mix", 0.22),
        ],
    ),
    (
        "Triplet bounce",
        &[
            ("Sync", 2.0),
            ("Triplet", 1.0),
            ("Ping-pong", 1.0),
            ("Feedback", 0.4),
            ("High cut", 7_000.0),
            ("Mix", 0.25),
        ],
    ),
    (
        "Short double",
        &[
            ("Sync", 0.0),
            ("Time", 0.025),
            ("Right time", 4.0 / 3.0),
            ("Feedback", 0.0),
            ("Character", 1.0),
            ("Modulation", 0.4),
            ("Mod rate", 1.2),
            ("Mix", 0.35),
        ],
    ),
];

/// The presets of the reverb.
const REVERB: &[Preset] = &[
    // The first 5 are older than the types: they are `Classic`.
    ("Init", &[]),
    (
        "Small room",
        &[("Size", 0.35), ("Damping", 0.6), ("Mix", 0.2)],
    ),
    (
        "Large hall",
        &[
            ("Size", 0.9),
            ("Damping", 0.3),
            ("Pre-delay", 0.03),
            ("Mix", 0.35),
        ],
    ),
    (
        "Plate",
        &[
            ("Size", 0.6),
            ("Damping", 0.15),
            ("Pre-delay", 0.01),
            ("Mix", 0.3),
        ],
    ),
    ("Send (full wet)", &[("Size", 0.75), ("Mix", 1.0)]),
    ("Hall", &[("Type", 2.0), ("Damping", 0.35)]),
    (
        "Vocal silk",
        &[
            ("Type", 3.0),
            ("Decay", 1.4),
            ("Size", 0.6),
            ("Pre-delay", 0.04),
            ("Damping", 0.3),
            ("High freq", 7_000.0),
            ("Low cut", 180.0),
            ("Diffusion", 0.9),
            ("Balance", 0.3),
            ("Mix", 0.22),
        ],
    ),
    (
        "Drum room",
        &[
            ("Type", 1.0),
            ("Decay", 0.5),
            ("Size", 0.45),
            ("Pre-delay", 0.005),
            ("Damping", 0.4),
            ("Low decay", 0.8),
            ("Low cut", 90.0),
            ("Modulation", 0.1),
            ("Mix", 0.18),
        ],
    ),
    (
        "Snare plate",
        &[
            ("Type", 3.0),
            ("Decay", 1.1),
            ("Size", 0.5),
            ("Pre-delay", 0.015),
            ("Damping", 0.2),
            ("Low cut", 250.0),
            ("High cut", 11_000.0),
            ("Diffusion", 1.0),
            ("Mix", 0.25),
        ],
    ),
    (
        "Pad cathedral",
        &[
            ("Type", 2.0),
            ("Decay", 7.0),
            ("Size", 1.0),
            ("Pre-delay", 0.03),
            ("Damping", 0.55),
            ("High freq", 4_500.0),
            ("Low decay", 1.2),
            ("Modulation", 0.6),
            ("Balance", 0.6),
            ("Mix", 0.45),
        ],
    ),
    (
        "Close ambience",
        &[
            ("Type", 4.0),
            ("Decay", 0.3),
            ("Size", 0.4),
            ("Pre-delay", 0.0),
            ("Balance", -0.5),
            ("Damping", 0.3),
            ("Modulation", 0.0),
            ("Mix", 0.2),
        ],
    ),
    (
        "Small wood room",
        &[
            ("Type", 1.0),
            ("Decay", 0.35),
            ("Size", 0.25),
            ("Pre-delay", 0.002),
            ("Damping", 0.45),
            ("High freq", 5_000.0),
            ("Low decay", 0.9),
            ("Diffusion", 0.6),
            ("Modulation", 0.0),
            ("Balance", -0.2),
            ("Mix", 0.15),
        ],
    ),
    (
        "Kick rumble",
        &[
            ("Type", 2.0),
            ("Decay", 2.8),
            ("Size", 0.85),
            ("Pre-delay", 0.0),
            ("Damping", 0.0),
            ("Low decay", 1.5),
            ("Low freq", 150.0),
            ("Low cut", 30.0),
            ("High cut", 220.0),
            ("Balance", 1.0),
            ("Ducking", 0.8),
            ("Modulation", 0.15),
            ("Mix", 1.0),
        ],
    ),
    (
        "Dub chamber",
        &[
            ("Type", 2.0),
            ("Decay", 4.0),
            ("Size", 0.8),
            ("Pre-delay", 0.06),
            ("Damping", 0.4),
            ("Low cut", 300.0),
            ("High cut", 3_500.0),
            ("Modulation", 0.4),
            ("Ducking", 0.4),
            ("Mix", 1.0),
        ],
    ),
    (
        "Frozen air",
        &[
            ("Type", 2.0),
            ("Decay", 20.0),
            ("Size", 0.9),
            ("Damping", 0.25),
            ("Modulation", 0.8),
            ("Balance", 1.0),
            ("Mix", 0.6),
        ],
    ),
];

/// The presets of the filter.
const FILTER: &[Preset] = &[
    ("Init", &[]),
    ("Low-pass dark", &[("Cutoff", 600.0), ("Resonance", 0.1)]),
    ("High-pass thin", &[("Type", 1.0), ("Cutoff", 400.0)]),
    (
        "Band-pass radio",
        &[("Type", 2.0), ("Cutoff", 1_500.0), ("Resonance", 0.5)],
    ),
    ("Resonant sweep", &[("Cutoff", 1_000.0), ("Resonance", 0.8)]),
    (
        "Steep low-pass",
        &[("Slope", 1.0), ("Cutoff", 900.0), ("Resonance", 0.3)],
    ),
    (
        "Dirty low-pass",
        &[
            ("Slope", 1.0),
            ("Cutoff", 1_200.0),
            ("Resonance", 0.5),
            ("Drive", 14.0),
        ],
    ),
    (
        "Ringing comb",
        &[
            ("Type", 4.0),
            ("Cutoff", 220.0),
            ("Resonance", 0.8),
            ("Mix", 0.6),
        ],
    ),
    (
        "Hollow comb",
        &[("Type", 5.0), ("Cutoff", 330.0), ("Resonance", 0.5)],
    ),
    (
        "Vowel O",
        &[
            ("Type", 6.0),
            ("Cutoff", 3_557.0),
            ("Resonance", 0.4),
            ("Drive", 6.0),
        ],
    ),
];

/// The presets of the utility.
const UTILITY: &[Preset] = &[
    ("Init", &[]),
    ("Mono", &[("Width", 0.0)]),
    ("Wide", &[("Width", 1.6)]),
    ("Minus 6 dB", &[("Gain", -6.0)]),
    ("Mono bass", &[("Bass mono", 1.0)]),
    ("Mid only", &[("Channels", 4.0)]),
    ("Side only", &[("Channels", 5.0)]),
    ("Swap sides", &[("Channels", 3.0)]),
    ("Remove DC", &[("DC filter", 1.0)]),
];

/// The presets of the arpeggiator.
const ARP: &[Preset] = &[
    ("Init", &[]),
    ("Up 2 octaves", &[("Octaves", 2.0)]),
    ("Down eighths", &[("Style", 1.0), ("Rate", 3.0)]),
    ("Note repeat 16ths", &[("Style", 5.0), ("Gate", 0.4)]),
    (
        "Note repeat 32nds",
        &[("Style", 5.0), ("Rate", 0.0), ("Gate", 0.4)],
    ),
    (
        "Random 32nds",
        &[("Style", 3.0), ("Rate", 0.0), ("Gate", 0.3)],
    ),
    (
        "Up and down triplets",
        &[("Style", 2.0), ("Rate", 2.0), ("Octaves", 2.0)],
    ),
    (
        "Bass groove 16ths",
        &[
            ("Gate", 0.6),
            ("Step 2 velocity", 0.0),
            ("Step 3 velocity", 0.7),
            ("Step 3 transpose", 12.0),
            ("Step 5 velocity", 0.0),
            ("Step 6 velocity", 0.8),
            ("Step 7 tie", 1.0),
            ("Step 8 velocity", 0.6),
            ("Step 8 transpose", 12.0),
        ],
    ),
    (
        "Accents 3 3 2",
        &[
            ("Octaves", 2.0),
            ("Step 2 velocity", 0.45),
            ("Step 3 velocity", 0.45),
            ("Step 5 velocity", 0.45),
            ("Step 6 velocity", 0.45),
            ("Step 8 velocity", 0.45),
        ],
    ),
    (
        "Held chord pulse",
        &[
            ("Style", 5.0),
            ("Rate", 3.0),
            ("Hold", 1.0),
            ("Steps", 4.0),
            ("Step 1 velocity", 0.5),
            ("Step 3 velocity", 0.6),
            ("Step 4 tie", 1.0),
        ],
    ),
];

/// The presets of the chord effect.
const CHORD: &[Preset] = &[
    ("Major", &[]),
    ("Minor", &[("Shift 1", 3.0)]),
    ("Seventh", &[("Shift 3", 10.0)]),
    ("Octaves", &[("Shift 1", 12.0), ("Shift 2", -12.0)]),
    ("Power", &[("Shift 1", 7.0), ("Shift 2", 12.0)]),
    (
        "Minor 9 strum",
        &[
            ("Shift 1", 3.0),
            ("Shift 3", 10.0),
            ("Shift 4", 14.0),
            ("Velocity 3", 0.8),
            ("Velocity 4", 0.7),
            ("Strum", 0.025),
        ],
    ),
    (
        "Soft octave above",
        &[("Shift 1", 12.0), ("Shift 2", 0.0), ("Velocity 1", 0.4)],
    ),
    (
        "Open major 7",
        &[
            ("Shift 1", 7.0),
            ("Shift 2", 16.0),
            ("Shift 3", 23.0),
            ("Velocity 2", 0.8),
            ("Velocity 3", 0.7),
        ],
    ),
];

/// The presets of the scale effect.
const SCALE: &[Preset] = &[
    ("C major", &[]),
    ("A minor", &[("Root", 9.0), ("Scale", 1.0)]),
    ("C minor pentatonic", &[("Scale", 10.0)]),
    ("D dorian", &[("Root", 2.0), ("Scale", 2.0)]),
    ("Third above in C major", &[("Shift", 2.0)]),
    ("Only C minor keys", &[("Scale", 1.0), ("Outside", 3.0)]),
    (
        "Own keys C F G",
        &[
            ("Keys", 1.0),
            ("Own key 3", 0.0),
            ("Own key 5", 0.0),
            ("Own key 10", 0.0),
            ("Own key 12", 0.0),
        ],
    ),
];

/// The presets of the note length effect.
const LENGTH: &[Preset] = &[
    ("Eighth", &[]),
    ("Staccato", &[("Length", 0.0)]),
    ("Whole bar", &[("Length", 5.0)]),
    ("Short 40 ms", &[("Unit", 1.0), ("Time", 0.04)]),
    ("Quarter at most", &[("Length", 3.0), ("Key up", 1.0)]),
];

/// The presets of the velocity effect.
const VELOCITY: &[Preset] = &[
    ("Init", &[]),
    ("Soft", &[("Out high", 80.0)]),
    ("Fixed 100", &[("Out low", 100.0), ("Out high", 100.0)]),
    ("Human", &[("Random", 12.0)]),
    (
        "Soft start",
        &[
            ("Curve at 12.5 %", 0.03),
            ("Curve at 25 %", 0.08),
            ("Curve at 37.5 %", 0.16),
            ("Curve at 50 %", 0.28),
            ("Curve at 62.5 %", 0.42),
            ("Curve at 75 %", 0.6),
            ("Curve at 87.5 %", 0.79),
        ],
    ),
    (
        "Two levels",
        &[
            ("Out low", 50.0),
            ("Out high", 115.0),
            ("Curve at 12.5 %", 0.0),
            ("Curve at 25 %", 0.0),
            ("Curve at 37.5 %", 0.0),
            ("Curve at 50 %", 0.0),
            ("Curve at 62.5 %", 1.0),
            ("Curve at 75 %", 1.0),
            ("Curve at 87.5 %", 1.0),
        ],
    ),
];

/// The presets of the random pitch effect.
const RANDOM: &[Preset] = &[
    ("Init", &[]),
    ("Octave jumps", &[("Chance", 0.3), ("Range", 12.0)]),
    ("Small steps", &[("Chance", 0.5), ("Range", 2.0)]),
    (
        "Fifths and ninths up",
        &[
            ("Chance", 0.25),
            ("Range", 14.0),
            ("Direction", 0.0),
            ("Interval", 7.0),
        ],
    ),
    ("Loose timing", &[("Chance", 0.0), ("Late", 0.015)]),
    (
        "Octaves both ways",
        &[("Chance", 0.4), ("Range", 24.0), ("Interval", 12.0)],
    ),
];

/// The presets of the limiter.
const LIMITER: &[Preset] = &[
    ("Init", &[]),
    ("Loud", &[("Gain", 6.0), ("Ceiling", -0.3)]),
    (
        "Safe master",
        &[("Ceiling", -1.0), ("Release", 0.1), ("True peak", 1.0)],
    ),
];

/// The presets of the glue compressor.
const GLUE: &[Preset] = &[
    ("Init", &[]),
    (
        "Drum bus",
        &[
            ("Threshold", -18.0),
            ("Ratio", 1.0),
            ("Attack", 3.0),
            ("Release", 1.0),
            ("Makeup", 4.0),
        ],
    ),
    (
        "Mix glue",
        &[("Threshold", -12.0), ("Attack", 5.0), ("Makeup", 2.0)],
    ),
    (
        "Crush",
        &[
            ("Threshold", -30.0),
            ("Ratio", 2.0),
            ("Attack", 0.0),
            ("Makeup", 10.0),
            ("Soft clip", 1.0),
            ("Mix", 0.5),
        ],
    ),
    // The presets with the functions of phase 169.
    (
        "Bass-safe mix",
        &[
            ("Threshold", -14.0),
            ("Attack", 5.0),
            ("Makeup", 2.0),
            ("Side-chain low cut", 100.0),
        ],
    ),
    (
        "Soft RMS master",
        &[
            ("Threshold", -16.0),
            ("Attack", 5.0),
            ("Makeup", 1.5),
            ("Knee", 12.0),
            ("Detector", 1.0),
            ("Side-chain low cut", 80.0),
        ],
    ),
    (
        "Hard knee drums",
        &[
            ("Threshold", -20.0),
            ("Ratio", 1.0),
            ("Attack", 4.0),
            ("Release", 0.0),
            ("Makeup", 4.0),
            ("Knee", 0.0),
            ("Side-chain low cut", 120.0),
        ],
    ),
];

/// The presets of the multiband compressor.
const MULTIBAND: &[Preset] = &[
    ("Init", &[]),
    (
        "Master tighten",
        &[
            ("Low threshold", -18.0),
            ("Low ratio", 2.0),
            ("Mid ratio", 1.5),
            ("High threshold", -20.0),
            ("High ratio", 2.0),
        ],
    ),
    (
        "De-ess",
        &[
            ("High split", 5_000.0),
            ("High threshold", -30.0),
            ("High ratio", 8.0),
            ("Low ratio", 1.0),
            ("Mid ratio", 1.0),
        ],
    ),
    (
        "Bass control",
        &[
            ("Low threshold", -30.0),
            ("Low ratio", 6.0),
            ("Mid ratio", 1.0),
            ("High ratio", 1.0),
        ],
    ),
    // The presets with the functions of phase 170.
    (
        "Dense and loud",
        &[
            ("Low split", 120.0),
            ("High split", 2_500.0),
            ("Low threshold", -30.0),
            ("Low ratio", 6.0),
            ("Mid threshold", -30.0),
            ("Mid ratio", 6.0),
            ("High threshold", -34.0),
            ("High ratio", 8.0),
            ("Low up threshold", -36.0),
            ("Low up ratio", 3.0),
            ("Mid up threshold", -36.0),
            ("Mid up ratio", 3.0),
            ("High up threshold", -40.0),
            ("High up ratio", 3.0),
            ("Low release", 1.5),
            ("High release", 0.6),
            ("Up limit", 18.0),
            ("Low gain", 5.0),
            ("Mid gain", 5.0),
            ("High gain", 5.0),
            ("Amount", 0.7),
        ],
    ),
    (
        "Lift the details",
        &[
            ("Low ratio", 1.0),
            ("Mid ratio", 1.0),
            ("High ratio", 1.0),
            ("Mid up ratio", 2.0),
            ("High up threshold", -44.0),
            ("High up ratio", 2.5),
            ("Release", 0.25),
            ("Up limit", 9.0),
            ("Up floor", -65.0),
        ],
    ),
    (
        "Drum room up",
        &[
            ("Low ratio", 1.0),
            ("Mid threshold", -20.0),
            ("Mid ratio", 2.0),
            ("High threshold", -24.0),
            ("High ratio", 2.0),
            ("Mid up threshold", -30.0),
            ("Mid up ratio", 4.0),
            ("High up threshold", -34.0),
            ("High up ratio", 4.0),
            ("Attack", 0.003),
            ("Release", 0.06),
            ("Up floor", -60.0),
        ],
    ),
    (
        "Gentle master",
        &[
            ("Low split", 150.0),
            ("High split", 4_000.0),
            ("Low threshold", -20.0),
            ("Low ratio", 1.8),
            ("Mid threshold", -22.0),
            ("Mid ratio", 1.5),
            ("High threshold", -26.0),
            ("High ratio", 1.6),
            ("Attack", 0.015),
            ("Release", 0.2),
            ("Low attack", 2.0),
            ("Low release", 1.6),
            ("High attack", 0.4),
            ("High release", 0.5),
            ("Mid up ratio", 1.3),
            ("High up ratio", 1.4),
            ("Up limit", 4.0),
        ],
    ),
];

/// The presets of the saturator.
const SATURATOR: &[Preset] = &[
    ("Init", &[]),
    ("Warm", &[("Drive", 4.0), ("Curve", 1.0)]),
    ("Hot", &[("Drive", 18.0), ("Curve", 0.0), ("Output", -8.0)]),
    (
        "Fold",
        &[
            ("Drive", 12.0),
            ("Curve", 3.0),
            ("Output", -6.0),
            ("Mix", 0.6),
        ],
    ),
    (
        "Tube warmth",
        &[
            ("Drive", 6.0),
            ("Curve", 4.0),
            ("Output", -2.0),
            ("Tone before", -2.0),
            ("DC filter", 1.0),
        ],
    ),
    (
        "Bright tape",
        &[
            ("Drive", 12.0),
            ("Curve", 1.0),
            ("Output", -6.0),
            ("Tone before", 6.0),
            ("Tone after", -4.5),
        ],
    ),
    (
        "Diode bass",
        &[
            ("Drive", 15.0),
            ("Curve", 5.0),
            ("Output", -6.0),
            ("Mix", 0.6),
            ("Tone after", -3.0),
            ("DC filter", 1.0),
        ],
    ),
    (
        "Drawn edge",
        &[
            ("Drive", 6.0),
            ("Curve", 7.0),
            ("Output", -5.0),
            ("DC filter", 1.0),
            ("Curve at -100 %", -0.8),
            ("Curve at -75 %", -0.9),
            ("Curve at -50 %", -0.75),
            ("Curve at -25 %", -0.5),
            ("Curve at 25 %", 0.6),
            ("Curve at 50 %", 0.85),
            ("Curve at 75 %", 0.8),
            ("Curve at 100 %", 1.0),
        ],
    ),
];

/// The presets of the clipper.
const CLIPPER: &[Preset] = &[
    ("Init", &[]),
    ("Kick", &[("Gain", 6.0), ("Ceiling", -1.0), ("Knee", 0.0)]),
    (
        "Hardcore kick",
        &[
            ("Gain", 18.0),
            ("Ceiling", -1.0),
            ("Knee", 0.6),
            ("Oversampling", 1.0),
        ],
    ),
    (
        "Drum bus",
        &[
            ("Gain", 4.0),
            ("Ceiling", -1.0),
            ("Knee", 0.4),
            ("Mix", 0.8),
        ],
    ),
    (
        "Master",
        &[
            ("Gain", 2.0),
            ("Ceiling", -2.0),
            ("Knee", 0.3),
            ("Oversampling", 1.0),
        ],
    ),
];

/// The presets of the time shaper.
const TIME_SHAPER: &[Preset] = &[
    ("Init", &[]),
    ("Tape stop", &[("Pattern", 1.0)]),
    ("Brake", &[("Pattern", 2.0)]),
    ("Half-time", &[("Pattern", 3.0), ("Length", 1.0)]),
    ("Reverse", &[("Pattern", 4.0)]),
    ("Stutter", &[("Pattern", 7.0)]),
    (
        "Stutter gate",
        &[("Pattern", 6.0), ("Gate", 4.0), ("Gate width", 0.6)],
    ),
    ("Scratch", &[("Pattern", 9.0)]),
    ("Trance gate", &[("Gate", 3.0), ("Gate width", 0.55)]),
    (
        "Break fill",
        // Three beats as they are, then the start of the bar for 1/8, 1/16
        // and two times 1/32: the hits of the last beat get faster.
        &[
            ("Pattern", 10.0),
            ("Points", 10.0),
            ("Point 1 time", 0.0),
            ("Point 1 back", 0.0),
            ("Point 2 time", 0.75),
            ("Point 2 back", 0.0),
            ("Point 3 time", 0.75),
            ("Point 3 back", 0.75),
            ("Point 4 time", 0.875),
            ("Point 4 back", 0.75),
            ("Point 5 time", 0.875),
            ("Point 5 back", 0.875),
            ("Point 6 time", 0.9375),
            ("Point 6 back", 0.875),
            ("Point 7 time", 0.9375),
            ("Point 7 back", 0.9375),
            ("Point 8 time", 0.96875),
            ("Point 8 back", 0.9375),
            ("Point 9 time", 0.96875),
            ("Point 9 back", 0.96875),
            ("Point 10 time", 1.0),
            ("Point 10 back", 0.96875),
        ],
    ),
    (
        "Pump",
        // The volume curve starts low in each quarter note.
        &[
            ("Volume curve", 1.0),
            ("Volume point 1 level", 0.1),
            ("Volume point 1 line", 1.0),
        ],
    ),
    (
        "Rewind",
        // The last beat runs backward, faster and faster.
        &[
            ("Pattern", 10.0),
            ("Points", 3.0),
            ("Point 2 time", 0.75),
            ("Point 2 back", 0.0),
            ("Point 2 line", 1.0),
            ("Point 3 time", 1.0),
            ("Point 3 back", 0.9),
        ],
    ),
    (
        "Fading stutter",
        // The volume falls over the four slices of 1/8.
        &[
            ("Pattern", 6.0),
            ("Volume curve", 1.0),
            ("Volume repeats", 1.0),
            ("Volume points", 2.0),
            ("Volume point 1 level", 1.0),
            ("Volume point 1 line", 1.0),
            ("Volume point 2 time", 1.0),
            ("Volume point 2 level", 0.25),
        ],
    ),
];

/// The presets of the overdrive.
const OVERDRIVE: &[Preset] = &[
    ("Init", &[]),
    ("Crunch", &[("Drive", 12.0), ("Tone", 3_000.0)]),
    (
        "Fuzz bass",
        &[
            ("Low", 40.0),
            ("Drive", 30.0),
            ("Tone", 1_500.0),
            ("Output", -12.0),
        ],
    ),
    (
        "Telephone",
        &[("Low", 500.0), ("High", 3_000.0), ("Drive", 8.0)],
    ),
];

/// The presets of the distortion.
const DISTORTION: &[Preset] = &[
    ("Init", &[]),
    (
        "Soft warmth",
        &[
            ("Bands", 0.0),
            ("Band 1 type", 1.0),
            ("Band 1 drive", 6.0),
            ("Band 1 shape", 0.2),
            ("Band 1 filter", 1.0),
            ("Band 1 cutoff", 14_000.0),
            ("Mix", 0.5),
        ],
    ),
    (
        "Drum crunch",
        &[
            ("Bands", 2.0),
            ("Split 1", 120.0),
            ("Split 2", 3_000.0),
            ("Band 1 type", 0.0),
            ("Band 2 type", 2.0),
            ("Band 2 drive", 14.0),
            ("Band 3 type", 1.0),
            ("Band 3 drive", 8.0),
            ("Band 3 filter", 1.0),
            ("Band 3 cutoff", 9_000.0),
            ("Band 3 level", -2.0),
        ],
    ),
    (
        "Hardcore kick",
        &[
            ("Split 1", 90.0),
            ("Band 1 type", 1.0),
            ("Band 1 drive", 6.0),
            ("Band 2 type", 3.0),
            ("Band 2 drive", 30.0),
            ("Band 2 shape", 0.1),
            ("Band 2 bias", 0.15),
            ("Band 2 filter", 1.0),
            ("Band 2 cutoff", 6_000.0),
            ("Band 2 level", -3.0),
            ("Output", -3.0),
        ],
    ),
    (
        "Bass growl",
        &[
            ("Bands", 2.0),
            ("Split 1", 110.0),
            ("Split 2", 900.0),
            ("Band 1 type", 0.0),
            ("Band 2 type", 5.0),
            ("Band 2 drive", 18.0),
            ("Band 2 shape", 0.3),
            ("Band 3 type", 4.0),
            ("Band 3 drive", 20.0),
            ("Band 3 filter", 1.0),
            ("Band 3 cutoff", 5_000.0),
            ("Band 3 level", -6.0),
        ],
    ),
    (
        "Acid bite",
        &[
            ("Split 1", 200.0),
            ("Band 1 type", 0.0),
            ("Band 2 type", 2.0),
            ("Band 2 drive", 24.0),
            ("Band 2 bias", 0.2),
            ("Band 2 filter", 3.0),
            ("Band 2 cutoff", 1_200.0),
            ("Band 2 resonance", 2.0),
            ("Mix", 0.8),
        ],
    ),
    (
        "Lead scream",
        &[
            ("Split 1", 300.0),
            ("Band 1 type", 1.0),
            ("Band 1 drive", 6.0),
            ("Band 2 type", 3.0),
            ("Band 2 drive", 24.0),
            ("Band 2 shape", 0.5),
            ("Band 2 filter", 1.0),
            ("Band 2 cutoff", 8_000.0),
        ],
    ),
    (
        "Clean high lead",
        &[
            ("Split 1", 200.0),
            ("Band 1 type", 0.0),
            ("Band 2 type", 1.0),
            ("Band 2 drive", 24.0),
            ("Band 2 shape", 0.2),
            ("Band 2 level", -2.0),
            ("Oversampling", 1.0),
        ],
    ),
    (
        "Vocal grit",
        &[
            ("Bands", 2.0),
            ("Split 1", 250.0),
            ("Split 2", 4_000.0),
            ("Band 1 type", 0.0),
            ("Band 2 type", 2.0),
            ("Band 2 drive", 10.0),
            ("Band 2 mix", 0.5),
            ("Band 3 type", 0.0),
        ],
    ),
    (
        "Bit hats",
        &[
            ("Split 1", 2_000.0),
            ("Band 1 type", 0.0),
            ("Band 2 type", 7.0),
            ("Band 2 drive", 6.0),
            ("Band 2 shape", 0.6),
        ],
    ),
    (
        "Broken speaker",
        &[
            ("Bands", 0.0),
            ("Band 1 type", 8.0),
            ("Band 1 drive", 20.0),
            ("Band 1 shape", 0.4),
            ("Band 1 filter", 3.0),
            ("Band 1 cutoff", 1_000.0),
            ("Band 1 resonance", 0.7),
        ],
    ),
    (
        "Octave fuzz",
        &[
            ("Bands", 0.0),
            ("Band 1 type", 6.0),
            ("Band 1 drive", 18.0),
            ("Band 1 shape", 1.0),
            ("Band 1 filter", 1.0),
            ("Band 1 cutoff", 6_000.0),
        ],
    ),
    (
        "Thick drums",
        &[
            ("Band 1 type", 1.0),
            ("Band 1 drive", 4.0),
            ("Band 1 dynamics", -0.4),
            ("Band 2 type", 2.0),
            ("Band 2 drive", 8.0),
            ("Band 2 dynamics", -0.6),
        ],
    ),
    (
        "Snap",
        &[
            ("Band 1 type", 0.0),
            ("Band 1 dynamics", 0.4),
            ("Band 2 type", 1.0),
            ("Band 2 drive", 6.0),
            ("Band 2 dynamics", 0.7),
        ],
    ),
    (
        "Gated buzz",
        &[
            ("Split 1", 200.0),
            ("Band 1 type", 0.0),
            ("Band 2 type", 4.0),
            ("Band 2 drive", 20.0),
            ("Band 2 gate", -30.0),
            ("Band 2 gate release", 0.06),
        ],
    ),
    (
        "Feedback howl",
        &[
            ("Bands", 2.0),
            ("Split 1", 150.0),
            ("Split 2", 2_500.0),
            ("Band 1 type", 0.0),
            ("Band 2 type", 2.0),
            ("Band 2 drive", 12.0),
            ("Band 2 feedback", 0.6),
            ("Band 2 feedback freq", 220.0),
            ("Band 3 type", 0.0),
        ],
    ),
    (
        "Wide top",
        &[
            ("Split 1", 3_000.0),
            ("Band 1 type", 0.0),
            ("Band 2 type", 1.0),
            ("Band 2 drive", 6.0),
            ("Band 2 width", 1.5),
        ],
    ),
];

/// The presets of the redux effect.
const REDUX: &[Preset] = &[
    ("Init", &[]),
    ("8-bit", &[("Bits", 8.0), ("Rate", 22_050.0)]),
    (
        "Lo-fi",
        &[("Bits", 10.0), ("Rate", 8_000.0), ("Jitter", 0.2)],
    ),
    ("Crushed", &[("Bits", 3.0), ("Rate", 4_000.0), ("Mix", 0.7)]),
    (
        "Smooth 8-bit",
        &[
            ("Bits", 8.0),
            ("Rate", 22_050.0),
            ("High cut before", 9_000.0),
            ("High cut after", 11_000.0),
            ("Dither", 1.0),
        ],
    ),
    (
        "Old sampler",
        &[
            ("Bits", 12.0),
            ("Rate", 26_000.0),
            ("High cut after", 10_000.0),
            ("Dither", 0.5),
        ],
    ),
    (
        "Dark dust",
        &[
            ("Bits", 6.0),
            ("Rate", 6_000.0),
            ("Jitter", 0.15),
            ("High cut before", 2_500.0),
            ("High cut after", 3_000.0),
            ("Dither", 0.8),
        ],
    ),
];

/// The presets of the auto filter.
const AUTO_FILTER: &[Preset] = &[
    ("Init", &[]),
    (
        "Slow sweep",
        &[("Sync", 3.0), ("LFO amount", 3.0), ("Cutoff", 800.0)],
    ),
    (
        "Wah",
        &[
            ("Type", 2.0),
            ("Env amount", 3.0),
            ("LFO amount", 0.0),
            ("Cutoff", 400.0),
            ("Resonance", 0.6),
        ],
    ),
    (
        "Gated eighths",
        &[("Shape", 4.0), ("Sync", 6.0), ("LFO amount", 2.5)],
    ),
    (
        "Wobble",
        &[
            ("Slope", 1.0),
            ("Cutoff", 500.0),
            ("Resonance", 0.5),
            ("LFO amount", 2.5),
            ("Sync", 6.0),
            ("Drive", 10.0),
        ],
    ),
    (
        "Talking wah",
        &[
            ("Type", 6.0),
            ("Cutoff", 100.0),
            ("Resonance", 0.5),
            ("LFO amount", 0.0),
            ("Env amount", 4.0),
            ("Env release", 0.3),
            ("Drive", 8.0),
        ],
    ),
    (
        "Wide comb",
        &[
            ("Type", 4.0),
            ("Cutoff", 300.0),
            ("Resonance", 0.6),
            ("LFO amount", 1.0),
            ("Sync", 2.0),
            ("Phase", 90.0),
            ("Mix", 0.5),
        ],
    ),
    (
        "Random steps",
        &[
            ("Slope", 1.0),
            ("Cutoff", 900.0),
            ("Resonance", 0.6),
            ("LFO amount", 2.0),
            ("Shape", 5.0),
            ("Sync", 8.0),
        ],
    ),
];

/// The presets of the auto pan.
const AUTO_PAN: &[Preset] = &[
    ("Init", &[]),
    ("Tremolo", &[("Phase", 0.0), ("Amount", 0.6), ("Rate", 6.0)]),
    ("Ping eighths", &[("Sync", 6.0), ("Shape", 4.0)]),
    ("Slow wide", &[("Rate", 0.25), ("Amount", 0.5)]),
    (
        "Trance gate",
        &[
            ("Shape", 7.0),
            ("Sync", 3.0),
            ("Phase", 0.0),
            ("Line", 2.0),
            ("Soften", 0.002),
            ("Points", 12.0),
            ("Point 2 time", 0.0625),
            ("Point 3 time", 0.125),
            ("Point 4 time", 0.25),
            ("Point 4 level", 0.0),
            ("Point 5 time", 0.375),
            ("Point 6 time", 0.4375),
            ("Point 6 level", 0.0),
            ("Point 7 time", 0.5),
            ("Point 8 time", 0.5625),
            ("Point 8 level", 0.0),
            ("Point 9 time", 0.625),
            ("Point 10 time", 0.75),
            ("Point 10 level", 0.0),
            ("Point 11 time", 0.8125),
            ("Point 12 time", 0.9375),
            ("Point 12 level", 0.0),
        ],
    ),
    (
        "Drawn pump",
        &[
            ("Shape", 7.0),
            ("Sync", 5.0),
            ("Phase", 0.0),
            ("Amount", 0.8),
            ("Line", 1.0),
            ("Points", 3.0),
            ("Point 1 level", 0.0),
            ("Point 2 level", 0.9),
            ("Point 3 time", 0.95),
        ],
    ),
    (
        "Round square",
        &[
            ("Shape", 4.0),
            ("Sync", 5.0),
            ("Amount", 0.7),
            ("Soften", 0.03),
        ],
    ),
];

/// The presets of the chorus and ensemble effect.
const CHORUS: &[Preset] = &[
    ("Init", &[]),
    ("Ensemble", &[("Mode", 1.0), ("Amount", 0.7), ("Mix", 0.6)]),
    ("Vibrato", &[("Mode", 2.0), ("Rate", 5.0), ("Amount", 0.4)]),
    ("Thick", &[("Feedback", 0.4), ("Mix", 0.7), ("Delay", 0.02)]),
    (
        "Eight voices",
        &[
            ("Voices", 8.0),
            ("Rate", 0.5),
            ("Amount", 0.6),
            ("Mix", 0.6),
        ],
    ),
    (
        "String machine",
        &[("Mode", 1.0), ("Voices", 6.0), ("Rate", 0.6), ("Mix", 0.7)],
    ),
    (
        "Wide triangle",
        &[
            ("Voices", 4.0),
            ("Shape", 1.0),
            ("Rate", 0.4),
            ("Spread", 2.0),
        ],
    ),
];

/// The presets of the phaser and flanger.
const PHASER: &[Preset] = &[
    ("Init", &[]),
    (
        "Flanger",
        &[("Mode", 1.0), ("Feedback", 0.7), ("Center", 500.0)],
    ),
    (
        "Slow phase",
        &[("Rate", 0.1), ("Stages", 3.0), ("Feedback", 0.6)],
    ),
    ("Synced 1 bar", &[("Sync", 3.0), ("Amount", 0.8)]),
    (
        "Random notches",
        &[
            ("Shape", 5.0),
            ("Sync", 8.0),
            ("Stages", 2.0),
            ("Feedback", 0.6),
        ],
    ),
    (
        "Endless rise",
        &[
            ("Shape", 2.0),
            ("Rate", 0.2),
            ("Stages", 4.0),
            ("Feedback", 0.7),
        ],
    ),
    (
        "Hollow flanger",
        &[
            ("Mode", 1.0),
            ("Shape", 1.0),
            ("Rate", 0.15),
            ("Center", 400.0),
            ("Feedback", -0.6),
        ],
    ),
];

/// The presets of beat repeat.
const BEAT_REPEAT: &[Preset] = &[
    ("Init", &[]),
    (
        "Stutter sixteenths",
        &[("Grid", 1.0), ("Gate", 4.0), ("Mode", 1.0)],
    ),
    (
        "Roll 32nds",
        &[("Grid", 0.0), ("Gate", 8.0), ("Decay", 0.1), ("Mode", 1.0)],
    ),
    (
        "Random fills",
        &[
            ("Chance", 0.4),
            ("Interval", 1.0),
            ("Grid", 2.0),
            ("Offset", 4.0),
        ],
    ),
    (
        "Triplet roll",
        &[
            ("Grid", 1.0),
            ("Triplet", 1.0),
            ("Gate", 8.0),
            ("Decay", 0.05),
            ("Mode", 1.0),
        ],
    ),
    (
        "Dark fall",
        &[
            ("Grid", 1.0),
            ("Gate", 8.0),
            ("Mode", 1.0),
            ("Decay", 0.1),
            ("Pitch decay", 1.0),
            ("Filter", 2.0),
            ("Filter freq", 1_800.0),
            ("Filter Q", 1.5),
        ],
    ),
    (
        "Changing lengths",
        &[
            ("Interval", 1.0),
            ("Offset", 4.0),
            ("Chance", 0.6),
            ("Variation", 0.6),
            ("Mode", 1.0),
        ],
    ),
];

/// The presets of the grain delay.
const GRAIN_DELAY: &[Preset] = &[
    ("Init", &[]),
    ("Octave up", &[("Pitch", 12.0), ("Mix", 0.4)]),
    (
        "Shimmer",
        &[
            ("Pitch", 12.0),
            ("Feedback", 0.7),
            ("Spray", 0.05),
            ("Mix", 0.35),
        ],
    ),
    (
        "Cloud",
        &[
            ("Spray", 0.2),
            ("Frequency", 8.0),
            ("Feedback", 0.6),
            ("Pitch", -5.0),
        ],
    ),
    (
        "Wide cloud",
        &[
            ("Grains", 2.0),
            ("Spray", 0.2),
            ("Frequency", 6.0),
            ("Random pitch", 0.15),
            ("Spread", 1.0),
            ("Feedback", 0.5),
        ],
    ),
    (
        "Reverse shimmer",
        &[
            ("Grains", 1.0),
            ("Time", 0.4),
            ("Spray", 0.08),
            ("Frequency", 4.0),
            ("Pitch", 12.0),
            ("Reverse", 1.0),
            ("Spread", 0.7),
            ("Feedback", 0.6),
            ("Mix", 0.35),
        ],
    ),
    (
        "Scattered pitches",
        &[
            ("Sync", 2.0),
            ("Spray", 0.1),
            ("Frequency", 8.0),
            ("Random pitch", 12.0),
            ("Reverse", 0.3),
            ("Spread", 1.0),
            ("Mix", 0.4),
        ],
    ),
];

/// The presets of the filter delay.
const FILTER_DELAY: &[Preset] = &[
    ("Init", &[]),
    ("Three echoes", &[("Line 2 volume", -6.0)]),
    (
        "Telephone echo",
        &[
            ("Line 1 freq", 1_500.0),
            ("Line 3 freq", 1_500.0),
            ("Line 1 feedback", 0.6),
            ("Line 3 feedback", 0.6),
        ],
    ),
    (
        "Dark to bright",
        &[
            ("Line 2 volume", -8.0),
            ("Line 1 type", 1.0),
            ("Line 1 freq", 900.0),
            ("Line 1 Q", 1.0),
            ("Line 1 feedback", 0.6),
            ("Line 3 type", 2.0),
            ("Line 3 freq", 2_500.0),
            ("Line 3 Q", 1.0),
            ("Line 3 feedback", 0.6),
        ],
    ),
    (
        "Three resonant tones",
        &[
            ("Line 2 volume", -6.0),
            ("Line 1 Q", 7.0),
            ("Line 1 freq", 440.0),
            ("Line 1 feedback", 0.7),
            ("Line 2 Q", 7.0),
            ("Line 2 freq", 880.0),
            ("Line 2 feedback", 0.7),
            ("Line 3 Q", 7.0),
            ("Line 3 freq", 1_320.0),
            ("Line 3 feedback", 0.7),
        ],
    ),
    (
        "Hollow repeats",
        &[
            ("Line 1 type", 3.0),
            ("Line 1 freq", 800.0),
            ("Line 1 Q", 0.7),
            ("Line 1 feedback", 0.7),
            ("Line 3 type", 3.0),
            ("Line 3 freq", 1_600.0),
            ("Line 3 Q", 0.7),
            ("Line 3 feedback", 0.7),
        ],
    ),
];

/// The presets of the vocoder.
const VOCODER: &[Preset] = &[
    ("Init", &[]),
    ("Robot noise", &[("Carrier", 1.0), ("Bands", 0.0)]),
    (
        "Fine 32",
        &[("Carrier", 2.0), ("Bands", 3.0), ("Width", 0.3)],
    ),
    (
        "Clear words",
        &[
            ("Carrier", 2.0),
            ("Bands", 3.0),
            ("Width", 0.35),
            ("Attack", 0.002),
            ("Release", 0.04),
            ("Consonants", 0.6),
            ("Consonant type", 1.0),
            ("Gate", -50.0),
        ],
    ),
    (
        "Small robot",
        &[
            ("Carrier", 2.0),
            ("Formant", 6.0),
            ("Release", 0.05),
            ("Consonants", 0.4),
        ],
    ),
    (
        "Wide choir",
        &[
            ("Carrier", 2.0),
            ("Bands", 2.0),
            ("Width", 0.6),
            ("Attack", 0.02),
            ("Release", 0.35),
            ("Spread", 0.8),
        ],
    ),
    (
        "Bright whisper",
        &[
            ("Carrier", 1.0),
            ("Bands", 3.0),
            ("Width", 0.35),
            ("Release", 0.05),
            ("Band gain 1", -18.0),
            ("Band gain 2", -15.0),
            ("Band gain 3", -12.0),
            ("Band gain 4", -10.0),
            ("Band gain 5", -8.0),
            ("Band gain 6", -6.0),
            ("Band gain 7", -5.0),
            ("Band gain 8", -4.0),
            ("Band gain 9", -3.0),
            ("Band gain 10", -2.0),
            ("Band gain 11", -1.0),
            ("Band gain 15", 1.0),
            ("Band gain 16", 1.0),
            ("Band gain 17", 2.0),
            ("Band gain 18", 2.0),
            ("Band gain 19", 3.0),
            ("Band gain 20", 3.0),
            ("Band gain 21", 3.0),
            ("Band gain 22", 4.0),
            ("Band gain 23", 4.0),
            ("Band gain 24", 4.0),
            ("Band gain 25", 5.0),
            ("Band gain 26", 5.0),
            ("Band gain 27", 5.0),
            ("Band gain 28", 5.0),
            ("Band gain 29", 5.0),
            ("Band gain 30", 5.0),
            ("Band gain 31", 5.0),
            ("Band gain 32", 5.0),
        ],
    ),
];

/// The presets of the spectrum analyzer.
const SPECTRUM: &[Preset] = &[
    ("Init", &[]),
    ("Mix balance", &[("Average", 3.0), ("Tilt", 4.5)]),
    ("Low notes", &[("View", 2.0), ("Resolution", 2.0)]),
    ("Left against right", &[("Channels", 1.0), ("Average", 2.0)]),
];

/// The presets of the tuner.
const TUNER: &[Preset] = &[("Init", &[]), ("Baroque 415", &[("Reference", 415.0)])];

/// The presets of the loudness meter: the target of the display.
const CONVOLUTION: &[Preset] = &[
    ("Init", &[]),
    ("Small room", &[("Space", 0.0), ("Wet", 0.25)]),
    (
        "Vocal plate",
        &[("Space", 1.0), ("Pre-delay", 20.0), ("Wet", 0.3)],
    ),
    (
        "Big hall",
        &[("Space", 2.0), ("Pre-delay", 30.0), ("Wet", 0.35)],
    ),
    (
        "Send (full wet)",
        &[("Space", 2.0), ("Dry", 0.0), ("Wet", 1.0)],
    ),
    (
        "Gated snare",
        &[
            ("Space", 2.0),
            ("Length", 0.12),
            ("Fade out", 0.15),
            ("High gain", 3.0),
            ("Low cut", 200.0),
            ("Wet", 0.45),
        ],
    ),
    (
        "Tight drum room",
        &[
            ("Space", 0.0),
            ("Stretch", 0.6),
            ("Fade out", 0.6),
            ("Low cut", 120.0),
            ("Wet", 0.25),
        ],
    ),
    (
        "Vocal space",
        &[
            ("Space", 1.0),
            ("Pre-delay", 30.0),
            ("High gain", -6.0),
            ("High freq", 5_000.0),
            ("Low cut", 180.0),
            ("Ducking", 0.5),
            ("Wet", 0.35),
        ],
    ),
    (
        "Dark cavern",
        &[
            ("Space", 2.0),
            ("Stretch", 1.8),
            ("Pre-delay", 40.0),
            ("High gain", -12.0),
            ("High freq", 2_500.0),
            ("Low cut", 60.0),
            ("Wet", 0.35),
        ],
    ),
    (
        "Slow bloom",
        &[
            ("Space", 2.0),
            ("Fade in", 0.35),
            ("Fade out", 0.4),
            ("Low cut", 250.0),
            ("Wet", 1.0),
        ],
    ),
    (
        "Dub send",
        &[
            ("Space", 2.0),
            ("Length", 0.8),
            ("Fade out", 0.3),
            ("Low cut", 300.0),
            ("High cut", 4_000.0),
            ("Ducking", 0.6),
            ("Dry", 0.0),
            ("Wet", 1.0),
        ],
    ),
];

const EXTERNAL: &[Preset] = &[
    ("Init", &[]),
    ("Mono synth", &[("Channels", 0.0)]),
    (
        "Stereo synth, inputs 3 and 4",
        &[("Input", 2.0), ("Channels", 1.0)],
    ),
];

const LOUDNESS: &[Preset] = &[
    ("Init", &[]),
    ("Streaming -14", &[("Target", -14.0)]),
    ("Broadcast -23", &[("Target", -23.0)]),
    ("Loud master -9", &[("Target", -9.0)]),
];

/// The presets of the LFO modulator.
const LFO_MODULATOR: &[Preset] = &[
    ("Init", &[]),
    ("Slow sweep", &[("Rate", 0.1), ("Shape", 1.0)]),
    ("Quarter pulse", &[("Sync", 5.0), ("Shape", 4.0)]),
    (
        "Bar ramp",
        &[("Sync", 3.0), ("Shape", 2.0), ("Polarity", 1.0)],
    ),
    (
        "Note envelope",
        &[
            ("Shape", 7.0),
            ("Rate", 1.5),
            ("Polarity", 1.0),
            ("Soften", 0.002),
            ("Retrigger", 2.0),
            ("Points", 4.0),
            ("Point 1 level", 0.0),
            ("Point 2 time", 0.03),
            ("Point 2 level", 1.0),
            ("Point 3 time", 0.3),
            ("Point 3 level", 0.35),
            ("Point 4 level", 0.0),
        ],
    ),
    (
        "Late vibrato",
        &[
            ("Rate", 5.5),
            ("Retrigger", 1.0),
            ("Delay", 0.25),
            ("Fade in", 0.6),
        ],
    ),
    (
        "Drawn rhythm",
        &[
            ("Shape", 7.0),
            ("Sync", 3.0),
            ("Polarity", 1.0),
            ("Line", 2.0),
            ("Soften", 0.004),
            ("Points", 6.0),
            ("Point 2 time", 0.1875),
            ("Point 3 time", 0.375),
            ("Point 3 level", 0.75),
            ("Point 4 time", 0.5625),
            ("Point 4 level", 0.0),
            ("Point 5 time", 0.75),
            ("Point 5 level", 0.5),
            ("Point 6 time", 0.875),
            ("Point 6 level", 0.0),
        ],
    ),
];

/// The presets of the envelope follower.
const FOLLOWER: &[Preset] = &[
    ("Init", &[]),
    (
        "Fast duck",
        &[("Attack", 0.001), ("Release", 0.08), ("Gain", 6.0)],
    ),
    ("Slow swell", &[("Attack", 0.2), ("Release", 1.0)]),
    (
        "Only the kick",
        &[
            ("Gain", 6.0),
            ("Attack", 0.002),
            ("Release", 0.12),
            ("High cut", 200.0),
        ],
    ),
    (
        "Only the hats",
        &[
            ("Gain", 12.0),
            ("Attack", 0.001),
            ("Release", 0.05),
            ("Low cut", 2_000.0),
        ],
    ),
    (
        "Loud hits",
        &[
            ("Gain", 6.0),
            ("Attack", 0.001),
            ("Release", 0.1),
            ("Floor", 0.5),
        ],
    ),
];

/// The presets of the step modulator.
const STEP_MODULATOR: &[Preset] = &[
    ("Init", &[]),
    (
        "Eighth gate",
        &[("Sync", 6.0), ("Length", 2.0), ("Step 2", -1.0)],
    ),
    ("Smooth steps", &[("Glide", 0.5)]),
    ("Swing steps", &[("Glide", 0.2), ("Swing", 0.33)]),
    (
        "Note pluck",
        &[
            ("Glide", 1.0),
            ("Retrigger", 2.0),
            ("Step 2", 0.4),
            ("Step 3", 0.1),
            ("Step 4", -0.2),
            ("Step 5", -0.5),
            ("Step 6", -0.7),
            ("Step 7", -0.9),
            ("Step 8", -1.0),
        ],
    ),
    (
        "Two bar build",
        &[
            ("Length", 32.0),
            ("Step 1", -1.0),
            ("Step 2", -1.0),
            ("Step 3", -0.8),
            ("Step 4", -1.0),
            ("Step 6", -0.9),
            ("Step 7", -0.6),
            ("Step 8", -0.9),
            ("Step 9", -0.8),
            ("Step 10", -0.8),
            ("Step 11", -0.4),
            ("Step 12", -0.8),
            ("Step 13", -0.7),
            ("Step 14", -0.7),
            ("Step 15", -0.2),
            ("Step 16", -0.7),
            ("Step 17", -0.5),
            ("Step 18", -0.5),
            ("Step 20", -0.5),
            ("Step 21", -0.3),
            ("Step 22", -0.3),
            ("Step 23", 0.3),
            ("Step 24", -0.2),
            ("Step 25", 0.0),
            ("Step 26", 0.1),
            ("Step 27", 0.5),
            ("Step 28", 0.2),
            ("Step 29", 0.4),
            ("Step 30", 0.6),
            ("Step 31", 0.8),
            ("Step 32", 1.0),
        ],
    ),
];

/// The presets of the random modulator.
const RANDOM_MODULATOR: &[Preset] = &[
    ("Init", &[]),
    ("Sixteenth hold", &[("Sync", 8.0)]),
    ("Slow drift", &[("Rate", 0.3), ("Smooth", 1.0)]),
    (
        "Each note",
        &[("New value", 1.0), ("Low", -0.5), ("High", 0.5)],
    ),
    (
        "Rare jumps",
        &[("Sync", 8.0), ("Chance", 0.25), ("Soften", 0.005)],
    ),
    ("Only up", &[("Sync", 5.0), ("Smooth", 1.0), ("Low", 0.0)]),
];

/// The preset ID, the parameter list and the presets of each built-in device
/// (the drum machine is in [`drum_presets`]).
fn tables() -> Vec<(String, &'static [ParamInfo], &'static [Preset])> {
    let instrument = |kind: InstrumentKind, list| {
        (
            presets::builtin_id(kind.label()),
            instrument_params(kind),
            list,
        )
    };
    let device =
        |kind: DeviceKind, list| (presets::builtin_id(kind.label()), device_params(kind), list);
    vec![
        instrument(InstrumentKind::Synth, SYNTH),
        instrument(InstrumentKind::Sampler, SAMPLER),
        instrument(InstrumentKind::External, EXTERNAL),
        device(DeviceKind::Eq, EQ),
        device(DeviceKind::Compressor, COMPRESSOR),
        device(DeviceKind::Gate, GATE),
        device(DeviceKind::Delay, DELAY),
        device(DeviceKind::Reverb, REVERB),
        device(DeviceKind::Filter, FILTER),
        device(DeviceKind::Utility, UTILITY),
        device(DeviceKind::Limiter, LIMITER),
        device(DeviceKind::Glue, GLUE),
        device(DeviceKind::Multiband, MULTIBAND),
        device(DeviceKind::Saturator, SATURATOR),
        device(DeviceKind::Clipper, CLIPPER),
        device(DeviceKind::TimeShaper, TIME_SHAPER),
        device(DeviceKind::Overdrive, OVERDRIVE),
        device(DeviceKind::Distortion, DISTORTION),
        device(DeviceKind::Redux, REDUX),
        device(DeviceKind::AutoFilter, AUTO_FILTER),
        device(DeviceKind::AutoPan, AUTO_PAN),
        device(DeviceKind::Chorus, CHORUS),
        device(DeviceKind::Phaser, PHASER),
        device(DeviceKind::BeatRepeat, BEAT_REPEAT),
        device(DeviceKind::GrainDelay, GRAIN_DELAY),
        device(DeviceKind::FilterDelay, FILTER_DELAY),
        device(DeviceKind::Vocoder, VOCODER),
        device(DeviceKind::Spectrum, SPECTRUM),
        device(DeviceKind::Tuner, TUNER),
        device(DeviceKind::Arpeggiator, ARP),
        device(DeviceKind::Chord, CHORD),
        device(DeviceKind::Scale, SCALE),
        device(DeviceKind::NoteLength, LENGTH),
        device(DeviceKind::Velocity, VELOCITY),
        device(DeviceKind::Random, RANDOM),
        device(DeviceKind::Loudness, LOUDNESS),
        device(DeviceKind::Convolution, CONVOLUTION),
        device(DeviceKind::Lfo, LFO_MODULATOR),
        device(DeviceKind::EnvelopeFollower, FOLLOWER),
        device(DeviceKind::StepModulator, STEP_MODULATOR),
        device(DeviceKind::RandomModulator, RANDOM_MODULATOR),
    ]
}

/// The presets of the drum machine: one change for all 16 pads.
fn drum_presets() -> Vec<(&'static str, Vec<(String, f32)>)> {
    let all_pads = |name: &str, value: f32| -> Vec<(String, f32)> {
        (1..=sounder_dsp::drums::PADS)
            .map(|pad| (format!("Pad {pad} {name}"), value))
            .collect()
    };
    vec![
        ("Init", Vec::new()),
        ("Tight", all_pads("Decay", 0.12)),
        ("Dirty", all_pads("Drive", 9.0)),
        ("Lo-fi", all_pads("Cutoff", 3_500.0)),
        ("Soft hits", all_pads("Velocity to filter", 0.6)),
    ]
}

/// Give the state text of a preset: one line for each changed value.
fn state(params: &[ParamInfo], changes: &[(String, f32)]) -> Vec<u8> {
    for (name, _) in changes {
        assert!(
            params.iter().any(|info| info.name == name),
            "no parameter {name}"
        );
    }
    changes
        .iter()
        .map(|(name, value)| format!("{name} = {value}\n"))
        .collect::<String>()
        .into_bytes()
}

/// All factory presets of the built-in devices.
fn all() -> Vec<PluginPreset> {
    let mut list = Vec::new();
    for (id, params, presets) in tables() {
        for (name, changes) in presets {
            let changes: Vec<(String, f32)> =
                changes.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect();
            list.push(PluginPreset {
                plugin_id: id.clone(),
                name: (*name).to_owned(),
                state: Some(state(params, &changes)),
                rack: None,
                tags: Vec::new(),
            });
        }
    }
    let synth2 = instrument_params(InstrumentKind::Synth2);
    for (name, tags, changes) in synth2::PRESETS {
        let changes: Vec<(String, f32)> =
            changes.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect();
        list.push(PluginPreset {
            plugin_id: presets::builtin_id(InstrumentKind::Synth2.label()),
            name: (*name).to_owned(),
            state: Some(state(synth2, &changes)),
            rack: None,
            tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        });
    }
    for design in design::presets() {
        list.push(PluginPreset {
            plugin_id: presets::builtin_id(InstrumentKind::Synth2.label()),
            name: design.name.to_owned(),
            state: Some(design.state()),
            rack: None,
            tags: design.tags.iter().map(|tag| (*tag).to_owned()).collect(),
        });
    }
    let drums = instrument_params(InstrumentKind::Drums);
    for (name, changes) in drum_presets() {
        list.push(PluginPreset {
            plugin_id: presets::builtin_id(InstrumentKind::Drums.label()),
            name: name.to_owned(),
            state: Some(state(drums, &changes)),
            rack: None,
            tags: Vec::new(),
        });
    }
    list.extend(rack_presets());
    list.extend(patch_presets());
    list
}

/// The factory presets of the Sounder Patch instrument and effect: the
/// factory patches with the default knob values.
fn patch_presets() -> Vec<PluginPreset> {
    use sounder_patch::{PatchKind, factory};
    [factory::init_instrument(), factory::init_effect()]
        .into_iter()
        .chain(factory::all())
        .map(|patch| {
            let label = match patch.kind {
                PatchKind::Instrument => InstrumentKind::Patch.label(),
                PatchKind::Effect => DeviceKind::Patch.label(),
            };
            PluginPreset {
                plugin_id: presets::builtin_id(label),
                name: patch.name.clone(),
                state: Some(presets::encode_patch(&patch).into_bytes()),
                rack: None,
                tags: patch.tags.clone(),
            }
        })
        .collect()
}

/// Give a device model with the default values and the changes (parameter name, value).
fn device(id: u32, kind: DeviceKind, changes: &[(&str, f32)]) -> DeviceModel {
    DeviceModel {
        old_ranges: false,
        modulation: Vec::new(),
        modulator: None,
        sidechain: None,
        id: DeviceId(id),
        kind,
        params: values(device_params(kind), changes),
        bypass: false,
        plugin: None,
        rack: None,
        impulse: None,
        patch: None,
    }
}

/// Give the default values of a parameter list with the changes (parameter name, value).
fn values(params: &[ParamInfo], changes: &[(&str, f32)]) -> Vec<f32> {
    let mut values = sounder_dsp::param::defaults(params);
    for (name, value) in changes {
        let index = params.iter().position(|i| i.name == *name).unwrap();
        values[index] = *value;
    }
    values
}

/// Give a chain with a name, devices and a key zone.
fn chain(name: &str, devices: Vec<DeviceModel>, keys: Zone) -> RackChain {
    let mut chain = RackChain::new(name);
    chain.devices = devices;
    chain.keys = keys;
    chain
}

/// Give a chain of an instrument rack with a synth.
fn synth_chain(name: &str, changes: &[(&str, f32)], keys: Zone) -> RackChain {
    let mut chain = chain(name, Vec::new(), keys);
    chain.instrument = Some(ChainInstrument {
        kind: InstrumentKind::Synth,
        params: values(instrument_params(InstrumentKind::Synth), changes),
        plugin: None,
        id: None,
        sample: None,
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        patch_samples: Vec::new(),
        compare: None,
    });
    chain
}

/// The factory presets of the racks: their chains and macro mappings.
fn rack_presets() -> Vec<PluginPreset> {
    let low = Zone { low: 0, high: 59 };
    let high = Zone { low: 60, high: 127 };
    let named_rack = |kind: &str,
                      name: &str,
                      chains: Vec<RackChain>,
                      maps: Vec<MacroMap>,
                      macro_names: &[&str]| {
        let rack_params = sounder_engine::device_params(DeviceKind::AudioRack);
        PluginPreset {
            plugin_id: presets::builtin_id(kind),
            name: name.to_owned(),
            state: Some(state(rack_params, &[])),
            rack: Some(RackModel {
                chains,
                maps,
                macro_names: macro_names.iter().map(|n| (*n).to_owned()).collect(),
            }),
            tags: Vec::new(),
        }
    };
    let rack = |kind: &str, name: &str, chains: Vec<RackChain>, maps: Vec<MacroMap>| {
        named_rack(kind, name, chains, maps, &[])
    };
    let map = |index, target, min, max| MacroMap {
        index,
        target,
        min,
        max,
    };
    let audio = DeviceKind::AudioRack.label();
    let midi = DeviceKind::MidiRack.label();
    let instrument = InstrumentKind::Rack.label();
    let synth = |name| {
        sounder_engine::instrument_params(InstrumentKind::Synth)
            .iter()
            .position(|i: &ParamInfo| i.name == name)
            .unwrap()
    };
    vec![
        rack(audio, "Init", Vec::new(), Vec::new()),
        rack(
            audio,
            "Parallel compression",
            vec![
                chain("Dry", Vec::new(), Zone::FULL),
                chain(
                    "Squash",
                    vec![device(
                        1,
                        DeviceKind::Compressor,
                        &[("Threshold", -36.0), ("Ratio", 10.0), ("Makeup", 12.0)],
                    )],
                    Zone::FULL,
                ),
            ],
            vec![map(0, MacroTarget::Device(DeviceId(1), 0), -12.0, -48.0)],
        ),
        rack(
            audio,
            "Wide echoes",
            vec![
                chain(
                    "Left 1/8",
                    vec![
                        device(1, DeviceKind::Delay, &[("Sync", 2.0), ("Mix", 1.0)]),
                        device(2, DeviceKind::Utility, &[("Pan", -0.8)]),
                    ],
                    Zone::FULL,
                ),
                chain(
                    "Right 1/4",
                    vec![
                        device(3, DeviceKind::Delay, &[("Sync", 3.0), ("Mix", 1.0)]),
                        device(4, DeviceKind::Utility, &[("Pan", 0.8)]),
                    ],
                    Zone::FULL,
                ),
            ],
            vec![
                map(0, MacroTarget::Device(DeviceId(1), 2), 0.0, 0.8),
                map(0, MacroTarget::Device(DeviceId(3), 2), 0.0, 0.8),
            ],
        ),
        named_rack(
            audio,
            "Mastering chain",
            vec![chain(
                "Master",
                vec![
                    device(1, DeviceKind::Eq, &[]),
                    device(
                        2,
                        DeviceKind::Glue,
                        &[("Threshold", -14.0), ("Makeup", 2.0)],
                    ),
                    device(
                        3,
                        DeviceKind::Multiband,
                        &[
                            ("Low threshold", -18.0),
                            ("Low ratio", 1.5),
                            ("Mid threshold", -18.0),
                            ("Mid ratio", 1.5),
                            ("High threshold", -18.0),
                            ("High ratio", 1.5),
                        ],
                    ),
                    device(
                        4,
                        DeviceKind::Limiter,
                        &[("Ceiling", -1.0), ("True peak", 1.0)],
                    ),
                    device(5, DeviceKind::Loudness, &[("Target", -14.0)]),
                ],
                Zone::FULL,
            )],
            vec![
                map(
                    0,
                    MacroTarget::Device(DeviceId(4), limiter::GAIN),
                    0.0,
                    12.0,
                ),
                map(
                    1,
                    MacroTarget::Device(DeviceId(2), glue::THRESHOLD),
                    -10.0,
                    -30.0,
                ),
                map(
                    2,
                    MacroTarget::Device(DeviceId(1), eq::POINT[3].gain),
                    -4.0,
                    4.0,
                ),
            ],
            &["Loudness", "Glue", "Air"],
        ),
        // A MIDI rack without a chain drops the notes: the instrument would be silent.
        rack(
            midi,
            "Init",
            vec![chain("Chain 1", Vec::new(), Zone::FULL)],
            Vec::new(),
        ),
        rack(
            midi,
            "Chords on top",
            vec![
                chain("Low keys", Vec::new(), low),
                chain("High keys", vec![device(1, DeviceKind::Chord, &[])], high),
            ],
            Vec::new(),
        ),
        rack(
            instrument,
            "Init",
            vec![synth_chain("Synth", &[], Zone::FULL)],
            Vec::new(),
        ),
        rack(
            instrument,
            "Layered pad",
            vec![
                synth_chain(
                    "Saw pad",
                    &[
                        ("Detune", 14.0),
                        ("Cutoff", 900.0),
                        ("Attack", 0.6),
                        ("Release", 1.5),
                    ],
                    Zone::FULL,
                ),
                synth_chain(
                    "Sine body",
                    &[
                        ("Wave", 3.0),
                        ("Attack", 0.3),
                        ("Release", 1.2),
                        ("Volume", -12.0),
                    ],
                    Zone::FULL,
                ),
            ],
            vec![map(
                0,
                MacroTarget::ChainInstrument(0, synth("Cutoff")),
                300.0,
                6_000.0,
            )],
        ),
        rack(
            instrument,
            "Bass and lead split",
            vec![
                synth_chain(
                    "Bass",
                    &[("Wave", 2.0), ("Cutoff", 600.0), ("Decay", 0.3)],
                    low,
                ),
                synth_chain(
                    "Lead",
                    &[("Wave", 1.0), ("Cutoff", 3_000.0), ("Resonance", 0.3)],
                    high,
                ),
            ],
            vec![
                map(
                    0,
                    MacroTarget::ChainInstrument(0, synth("Cutoff")),
                    200.0,
                    2_000.0,
                ),
                map(
                    0,
                    MacroTarget::ChainInstrument(1, synth("Cutoff")),
                    800.0,
                    8_000.0,
                ),
            ],
        ),
    ]
}

#[test]
fn factory_preset_files_match_the_table() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("presets");
    let write = std::env::var_os("SOUNDER_WRITE_PRESETS").is_some();
    for preset in all() {
        let folder = root.join(&preset.plugin_id);
        let path = folder.join(format!("{}.{PRESET_EXTENSION}", preset.name));
        if write {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(&path, preset.to_ron().unwrap()).unwrap();
        }
        let saved = presets::read(&path).ok();
        assert_eq!(saved.as_ref(), Some(&preset), "{}", path.display());
    }
}

#[test]
fn each_built_in_device_has_presets_that_load() {
    let ids: Vec<String> = all().into_iter().map(|p| p.plugin_id).collect();
    for kind in InstrumentKind::ALL {
        assert!(ids.contains(&presets::builtin_id(kind.label())), "{kind:?}");
    }
    for kind in DeviceKind::ALL
        .into_iter()
        .chain(DeviceKind::MIDI_EFFECTS)
        .chain([DeviceKind::AudioRack, DeviceKind::MidiRack])
    {
        assert!(ids.contains(&presets::builtin_id(kind.label())), "{kind:?}");
    }
    let synth2 = (
        presets::builtin_id(InstrumentKind::Synth2.label()),
        instrument_params(InstrumentKind::Synth2),
        synth2::PRESETS
            .iter()
            .map(|(name, _, changes)| (*name, *changes))
            .collect::<Vec<Preset>>(),
    );
    let mut all_tables: Vec<_> = tables()
        .into_iter()
        .map(|(id, params, list)| (id, params, list.to_vec()))
        .collect();
    all_tables.push(synth2);
    for (id, params, presets) in all_tables {
        for (name, changes) in presets {
            let text = state(
                params,
                &changes
                    .iter()
                    .map(|(n, v)| ((*n).to_owned(), *v))
                    .collect::<Vec<_>>(),
            );
            let values = presets::decode_values(params, &text).unwrap();
            for (param, value) in changes {
                let index = params.iter().position(|i| i.name == *param).unwrap();
                assert_eq!(
                    values[index], *value,
                    "{id} {name} {param}: value out of range"
                );
            }
        }
    }
}

/// Each preset of the reverb gives a finite signal for a noise at -6 dB, and
/// the older ones stay on the old sound. The new ones stay under +6 dB.
#[test]
fn the_reverb_presets_keep_the_level() {
    use sounder_dsp::Device;
    use sounder_dsp::effects::reverb::{FREEZE, PARAMS, TYPE};
    for (n, (name, changes)) in REVERB.iter().enumerate() {
        let mut values: Vec<f32> = PARAMS.iter().map(|info| info.default).collect();
        for (param, value) in *changes {
            let index = PARAMS.iter().position(|info| info.name == *param);
            values[index.unwrap()] = *value;
        }
        assert_eq!(values[TYPE] == 0.0, n < 5, "{name}");
        // A frozen empty tank is silent.
        assert_eq!(values[FREEZE], 0.0, "{name}");
        let mut device = sounder_dsp::Reverb::new(48_000.0, &values);
        let (mut peak, mut seed) = (0.0_f32, 1_u32);
        for _ in 0..96_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let x = 0.5 * (seed as f32 / u32::MAX as f32 * 2.0 - 1.0);
            let (left, right) = device.process(x, x);
            assert!(left.is_finite() && right.is_finite(), "{name}");
            peak = peak.max(left.abs()).max(right.abs());
        }
        assert!(peak > 0.02 && (n < 5 || peak < 2.0), "{name}: {peak}");
    }
}

/// Each preset of the convolution reverb gives a finite wet signal under +6 dB
/// for a noise at -6 dB. The older ones have no new value.
#[test]
fn the_convolution_presets_keep_the_level() {
    use sounder_dsp::Device;
    use sounder_dsp::effects::convolution::{DRY, PARAMS, START};
    for (n, (name, changes)) in CONVOLUTION.iter().enumerate() {
        let mut values: Vec<f32> = PARAMS.iter().map(|info| info.default).collect();
        for (param, value) in *changes {
            let index = PARAMS.iter().position(|info| info.name == *param);
            values[index.unwrap()] = *value;
        }
        let is_new = (START..PARAMS.len()).any(|i| values[i] != PARAMS[i].default);
        assert_eq!(n >= 5, is_new, "{name}");
        values[DRY] = 0.0;
        let mut device = sounder_dsp::Convolution::new(48_000.0, &values, None);
        let (mut peak, mut seed) = (0.0_f32, 1_u32);
        for _ in 0..240_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let x = 0.5 * (seed as f32 / u32::MAX as f32 * 2.0 - 1.0);
            let (left, right) = device.process(x, x);
            assert!(left.is_finite() && right.is_finite(), "{name}");
            peak = peak.max(left.abs()).max(right.abs());
        }
        assert!(peak > 0.02 && peak < 2.0, "{name}: {peak}");
    }
}

/// Each new preset of the delay stays finite and under +6 dB for a noise at
/// -6 dB. The older ones have no new value, and none starts with a frozen loop.
#[test]
fn the_delay_presets_keep_the_level() {
    use sounder_dsp::Device;
    use sounder_dsp::effects::echo::{FREEZE, OLD_PARAMS, PARAMS};
    for (n, (name, changes)) in DELAY.iter().enumerate() {
        let mut values: Vec<f32> = PARAMS.iter().map(|info| info.default).collect();
        for (param, value) in *changes {
            let index = PARAMS.iter().position(|info| info.name == *param);
            values[index.unwrap()] = *value;
        }
        let is_new = (OLD_PARAMS.len()..PARAMS.len()).any(|i| values[i] != PARAMS[i].default);
        assert!(n >= 5 || !is_new, "{name}");
        assert_eq!(values[FREEZE], 0.0, "{name}");
        let mut device = sounder_dsp::Echo::new(48_000.0, &values);
        let (mut peak, mut seed) = (0.0_f32, 1_u32);
        for _ in 0..240_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let x = 0.5 * (seed as f32 / u32::MAX as f32 * 2.0 - 1.0);
            let (left, right) = device.process(x, x);
            assert!(left.is_finite() && right.is_finite(), "{name}");
            peak = peak.max(left.abs()).max(right.abs());
        }
        assert!(peak > 0.02 && peak < 2.0, "{name}: {peak}");
    }
}

/// Each preset of the distortion gives a finite signal under +6 dB for a loud
/// sound (-6 dB) of a low and a high tone.
#[test]
fn the_distortion_presets_keep_the_level() {
    use sounder_dsp::Device;
    use sounder_dsp::effects::distortion::PARAMS;
    for (name, changes) in DISTORTION {
        let mut values: Vec<f32> = PARAMS.iter().map(|info| info.default).collect();
        for (param, value) in *changes {
            let index = PARAMS.iter().position(|info| info.name == *param);
            values[index.unwrap()] = *value;
        }
        let mut device = sounder_dsp::Distortion::new(48_000.0, &values);
        let mut peak = 0.0_f32;
        for n in 0..48_000 {
            let phase = std::f32::consts::TAU * n as f32 / 48_000.0;
            let x = 0.25 * ((phase * 60.0).sin() + (phase * 3_100.0).sin());
            let (left, right) = device.process(x, x);
            assert!(left.is_finite() && right.is_finite(), "{name}");
            peak = peak.max(left.abs()).max(right.abs());
        }
        assert!(peak > 0.05 && peak < 2.0, "{name}: {peak}");
    }
}

/// Each new preset of the modulators uses a value of phase 180, and its output moves in its range.
/// Each new preset of a MIDI effect uses a new value and changes a chord, and the old presets use
/// none.
#[test]
fn the_midi_effect_presets_use_the_new_values() {
    use sounder_engine::midi_effect_params;
    use sounder_model::DeviceKind;
    for (kind, list, old_presets, old_values) in [
        (DeviceKind::Arpeggiator, ARP, 7, 6),
        (DeviceKind::Chord, CHORD, 5, 3),
        (DeviceKind::Scale, SCALE, 4, 2),
        (DeviceKind::NoteLength, LENGTH, 3, 2),
        (DeviceKind::Velocity, VELOCITY, 4, 3),
        (DeviceKind::Random, RANDOM, 3, 3),
    ] {
        let infos = midi_effect_params(kind).unwrap();
        assert!((2..=3).contains(&(list.len() - old_presets)), "{kind:?}");
        for (n, (name, changes)) in list.iter().enumerate() {
            let mut is_new = false;
            for (param, value) in *changes {
                let index = infos.iter().position(|info| info.name == *param);
                let index = index.unwrap_or_else(|| panic!("{name}: {param}"));
                let info = &infos[index];
                assert_eq!(info.clamp(*value), *value, "{name}: {param}");
                assert!(
                    n < old_presets || *value != info.default,
                    "{name}: {param} is the default"
                );
                is_new |= index >= old_values;
            }
            assert_eq!(is_new, n >= old_presets, "{name}");
        }
    }
}

#[test]
fn the_modulator_presets_move_in_their_range() {
    use sounder_dsp::Device;
    use sounder_dsp::modulator::{follower, lfo, random, steps};
    let check = |list: &[Preset],
                 infos: &[sounder_dsp::ParamInfo],
                 (old_presets, old_values): (usize, usize),
                 make: &dyn Fn(&[f32]) -> Box<dyn Device>| {
        assert_eq!(list.len(), old_presets + 3);
        for (n, (name, changes)) in list.iter().enumerate() {
            let mut values: Vec<f32> = infos.iter().map(|info| info.default).collect();
            for (param, value) in *changes {
                let index = infos.iter().position(|info| info.name == *param);
                values[index.unwrap()] = *value;
            }
            let is_new = (old_values..infos.len()).any(|i| values[i] != infos[i].default);
            assert_eq!(n >= old_presets, is_new, "{name}");
            let mut device = make(&values);
            let (mut low, mut high) = (1.0_f32, -1.0_f32);
            // Ten seconds of a hit and a note in each half second.
            for part in 0..15_000 {
                let is_hit = part % 750 < 75;
                if part % 750 == 0 {
                    device.note_start(0);
                }
                let mut frames = [(0.0, 0.0); 32];
                for (frame, x) in frames.iter_mut().enumerate() {
                    let time = (part * 32 + frame) as f32 / 48_000.0;
                    let tone = |hz: f32| (std::f32::consts::TAU * hz * time).sin();
                    let hit = if is_hit {
                        tone(60.0) + tone(9_000.0)
                    } else {
                        0.0
                    };
                    *x = (0.45 * hit, 0.45 * hit);
                }
                device.process_frames(&mut frames);
                let output = device.modulation().unwrap();
                (low, high) = (low.min(output), high.max(output));
            }
            assert!(
                low >= -1.0 && high <= 1.0 && high - low > 0.1,
                "{name}: {low} {high}"
            );
        }
    };
    check(LFO_MODULATOR, &lfo::PARAMS, (4, 5), &|values| {
        Box::new(sounder_dsp::LfoModulator::new(48_000.0, values))
    });
    check(FOLLOWER, &follower::PARAMS, (3, 3), &|values| {
        Box::new(sounder_dsp::EnvelopeFollower::new(48_000.0, values))
    });
    check(
        STEP_MODULATOR,
        &steps::PARAMS,
        (3, steps::SWING),
        &|values| Box::new(sounder_dsp::StepModulator::new(48_000.0, values)),
    );
    check(RANDOM_MODULATOR, &random::PARAMS, (3, 3), &|values| {
        Box::new(sounder_dsp::RandomModulator::new(48_000.0, values))
    });
}

/// Each preset of the devices with new values gives a finite sound under +6 dB for a noise at
/// -6 dB. The older ones have no value of the phases 169 to 175.
#[test]
fn the_dynamics_and_drive_presets_keep_the_level() {
    use sounder_dsp::Device;
    use sounder_dsp::effects::{
        auto_filter, auto_pan, beat_repeat, compressor, ensemble, filter, filter_delay, gate, glue,
        grain_delay, multiband, phaser, redux, saturator, time_shaper,
    };
    let check = |list: &[Preset],
                 infos: &[sounder_dsp::ParamInfo],
                 (old_presets, old_values): (usize, usize),
                 make: &dyn Fn(&[f32]) -> Box<dyn Device>| {
        for (n, (name, changes)) in list.iter().enumerate() {
            let mut values: Vec<f32> = infos.iter().map(|info| info.default).collect();
            for (param, value) in *changes {
                let index = infos.iter().position(|info| info.name == *param);
                values[index.unwrap()] = *value;
            }
            // The combs and the vowel of the filters are steps after the old ones.
            let has_new_type = infos[0].name == "Type" && values[0] > 3.0;
            let is_new =
                has_new_type || (old_values..infos.len()).any(|i| values[i] != infos[i].default);
            assert_eq!(n >= old_presets, is_new, "{name}");
            let mut device = make(&values);
            let (mut peak, mut seed) = (0.0_f32, 1_u32);
            for _ in 0..240_000 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let x = 0.5 * (seed as f32 / u32::MAX as f32 * 2.0 - 1.0);
                let (left, right) = device.process(x, x);
                assert!(left.is_finite() && right.is_finite(), "{name}");
                peak = peak.max(left.abs()).max(right.abs());
            }
            assert!(peak > 0.02 && peak < 2.0, "{name}: {peak}");
        }
    };
    // These two work only while the song plays.
    let playing = |mut device: Box<dyn Device>| {
        device.set_transport(&sounder_dsp::TransportInfo {
            playing: true,
            beats: -0.1,
            beats_per_frame: 2.0 / 48_000.0,
            ..Default::default()
        });
        device
    };
    check(BEAT_REPEAT, &beat_repeat::PARAMS, (4, 9), &|values| {
        playing(Box::new(sounder_dsp::BeatRepeat::new(48_000.0, values)))
    });
    check(TIME_SHAPER, &time_shaper::PARAMS, (10, 40), &|values| {
        playing(Box::new(sounder_dsp::TimeShaper::new(48_000.0, values)))
    });
    check(COMPRESSOR, &compressor::PARAMS, (6, 8), &|values| {
        Box::new(sounder_dsp::Compressor::new(48_000.0, values))
    });
    check(GLUE, &glue::PARAMS, (4, 8), &|values| {
        Box::new(sounder_dsp::Glue::new(48_000.0, values))
    });
    check(MULTIBAND, &multiband::PARAMS, (4, 14), &|values| {
        Box::new(sounder_dsp::Multiband::new(48_000.0, values))
    });
    check(GATE, &gate::PARAMS, (3, 6), &|values| {
        Box::new(sounder_dsp::Gate::new(48_000.0, values))
    });
    check(SATURATOR, &saturator::PARAMS, (4, 4), &|values| {
        Box::new(sounder_dsp::Saturator::new(48_000.0, values))
    });
    check(REDUX, &redux::PARAMS, (4, 4), &|values| {
        Box::new(sounder_dsp::Redux::new(48_000.0, values))
    });
    check(FILTER, &filter::PARAMS, (5, 4), &|values| {
        Box::new(sounder_dsp::FilterEffect::new(48_000.0, values))
    });
    check(AUTO_FILTER, &auto_filter::PARAMS, (4, 12), &|values| {
        Box::new(sounder_dsp::AutoFilter::new(48_000.0, values))
    });
    check(AUTO_PAN, &auto_pan::PARAMS, (4, 6), &|values| {
        Box::new(sounder_dsp::AutoPan::new(48_000.0, values))
    });
    check(CHORUS, &ensemble::PARAMS, (4, 7), &|values| {
        Box::new(sounder_dsp::Ensemble::new(48_000.0, values))
    });
    check(PHASER, &phaser::PARAMS, (4, 9), &|values| {
        Box::new(sounder_dsp::Phaser::new(48_000.0, values))
    });
    check(GRAIN_DELAY, &grain_delay::PARAMS, (4, 7), &|values| {
        Box::new(sounder_dsp::GrainDelay::new(48_000.0, values))
    });
    check(FILTER_DELAY, &filter_delay::PARAMS, (3, 19), &|values| {
        Box::new(sounder_dsp::FilterDelay::new(48_000.0, values))
    });
}

/// Each preset of the vocoder but "Init" makes a sound for a tone of a voice without a side-chain
/// source: a preset that is silent until a person chooses a track looks broken.
#[test]
fn the_vocoder_presets_need_no_side_chain() {
    use sounder_dsp::Device;
    use sounder_dsp::effects::vocoder::PARAMS;
    for (name, changes) in VOCODER.iter().filter(|(name, _)| *name != "Init") {
        let mut values: Vec<f32> = PARAMS.iter().map(|info| info.default).collect();
        for (param, value) in *changes {
            let index = PARAMS.iter().position(|info| info.name == *param);
            values[index.unwrap()] = *value;
        }
        let mut device = sounder_dsp::Vocoder::new(48_000.0, &values);
        let mut peak = 0.0_f32;
        for n in 0..96_000 {
            // A saw at 150 Hz has the harmonics of a voice.
            let x = 0.5 * ((n as f32 * 150.0 / 48_000.0).fract() * 2.0 - 1.0);
            let (left, right) = device.process(x, x);
            assert!(left.is_finite() && right.is_finite(), "{name}");
            peak = peak.max(left.abs()).max(right.abs());
        }
        assert!(peak > 0.05 && peak < 2.0, "{name}: {peak}");
    }
}
