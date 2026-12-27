//! The presets of the modulators.

use super::*;

/// The presets of the LFO modulator.
pub(super) const LFO_MODULATOR: &[Preset] = &[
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
pub(super) const FOLLOWER: &[Preset] = &[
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
pub(super) const STEP_MODULATOR: &[Preset] = &[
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
pub(super) const RANDOM_MODULATOR: &[Preset] = &[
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
