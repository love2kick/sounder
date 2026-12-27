//! The presets of the synth and the sampler.

use super::*;

/// The presets of the synth.
pub(super) const SYNTH: &[Preset] = &[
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
pub(super) const SAMPLER: &[Preset] = &[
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
