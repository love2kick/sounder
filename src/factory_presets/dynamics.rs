//! The presets of the gate, the compressors, the limiter and the time shaper.

use super::*;

/// The presets of the gate. The closed gate is 24 dB quieter, not silent: a sound that never opens
/// the gate must not look like a defect (phase 232).
pub(super) const GATE: &[Preset] = &[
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
pub(super) const COMPRESSOR: &[Preset] = &[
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

/// The presets of the limiter.
pub(super) const LIMITER: &[Preset] = &[
    ("Init", &[]),
    ("Loud", &[("Gain", 6.0), ("Ceiling", -0.3)]),
    (
        "Safe master",
        &[("Ceiling", -1.0), ("Release", 0.1), ("True peak", 1.0)],
    ),
];

/// The presets of the glue compressor.
pub(super) const GLUE: &[Preset] = &[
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
pub(super) const MULTIBAND: &[Preset] = &[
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

/// The presets of the time shaper.
pub(super) const TIME_SHAPER: &[Preset] = &[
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
