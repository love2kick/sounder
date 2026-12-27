//! The presets of the filters and the effects that move the sound.

use super::*;

/// The presets of the EQ.
pub(super) const EQ: &[Preset] = &[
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

/// The presets of the filter.
pub(super) const FILTER: &[Preset] = &[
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

/// The presets of the auto filter.
pub(super) const AUTO_FILTER: &[Preset] = &[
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
pub(super) const AUTO_PAN: &[Preset] = &[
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
pub(super) const CHORUS: &[Preset] = &[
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
pub(super) const PHASER: &[Preset] = &[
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

/// The presets of the vocoder.
pub(super) const VOCODER: &[Preset] = &[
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
