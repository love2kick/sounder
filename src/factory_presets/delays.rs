//! The presets of the delays and the reverbs.

use super::*;

/// The presets of the delay.
pub(super) const DELAY: &[Preset] = &[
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
pub(super) const REVERB: &[Preset] = &[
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

/// The presets of beat repeat.
pub(super) const BEAT_REPEAT: &[Preset] = &[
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
pub(super) const GRAIN_DELAY: &[Preset] = &[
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
pub(super) const FILTER_DELAY: &[Preset] = &[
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

/// The presets of the loudness meter: the target of the display.
pub(super) const CONVOLUTION: &[Preset] = &[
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
