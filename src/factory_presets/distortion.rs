//! The presets of the drive effects.

use super::*;

/// The presets of the saturator.
pub(super) const SATURATOR: &[Preset] = &[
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
pub(super) const CLIPPER: &[Preset] = &[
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

/// The presets of the overdrive.
pub(super) const OVERDRIVE: &[Preset] = &[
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
pub(super) const DISTORTION: &[Preset] = &[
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
pub(super) const REDUX: &[Preset] = &[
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
