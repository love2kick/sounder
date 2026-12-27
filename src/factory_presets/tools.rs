//! The presets of the utility and the meters.

use super::*;

/// The presets of the utility.
pub(super) const UTILITY: &[Preset] = &[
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

/// The presets of the spectrum analyzer.
pub(super) const SPECTRUM: &[Preset] = &[
    ("Init", &[]),
    ("Mix balance", &[("Average", 3.0), ("Tilt", 4.5)]),
    ("Low notes", &[("View", 2.0), ("Resolution", 2.0)]),
    ("Left against right", &[("Channels", 1.0), ("Average", 2.0)]),
];

/// The presets of the tuner.
pub(super) const TUNER: &[Preset] = &[("Init", &[]), ("Baroque 415", &[("Reference", 415.0)])];

pub(super) const EXTERNAL: &[Preset] = &[
    ("Init", &[]),
    ("Mono synth", &[("Channels", 0.0)]),
    (
        "Stereo synth, inputs 3 and 4",
        &[("Input", 2.0), ("Channels", 1.0)],
    ),
];

pub(super) const LOUDNESS: &[Preset] = &[
    ("Init", &[]),
    ("Streaming -14", &[("Target", -14.0)]),
    ("Broadcast -23", &[("Target", -23.0)]),
    ("Loud master -9", &[("Target", -9.0)]),
];
