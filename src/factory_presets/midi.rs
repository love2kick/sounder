//! The presets of the MIDI effects.

use super::*;

/// The presets of the arpeggiator.
pub(super) const ARP: &[Preset] = &[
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
pub(super) const CHORD: &[Preset] = &[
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
pub(super) const SCALE: &[Preset] = &[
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
pub(super) const LENGTH: &[Preset] = &[
    ("Eighth", &[]),
    ("Staccato", &[("Length", 0.0)]),
    ("Whole bar", &[("Length", 5.0)]),
    ("Short 40 ms", &[("Unit", 1.0), ("Time", 0.04)]),
    ("Quarter at most", &[("Length", 3.0), ("Key up", 1.0)]),
];

/// The presets of the velocity effect.
pub(super) const VELOCITY: &[Preset] = &[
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
pub(super) const RANDOM: &[Preset] = &[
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
