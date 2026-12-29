//! The layout of MDRC: the oscillators, the filter with the chip, and the notes.

use super::{Block, Display, Page, SynthLayout};

/// Give a block without a display.
const fn plain(title: &'static str, params: &'static [&'static str]) -> Block {
    Block {
        title,
        display: Display::None,
        params,
    }
}

/// The layout of MDRC.
pub(super) const MDRC: SynthLayout = SynthLayout {
    pages: &[
        Page {
            name: "Osc",
            blocks: &[
                plain("Osc 1", &["Osc 1 *"]),
                plain("Osc 2", &["Osc 2 *"]),
                plain("Osc 3", &["Osc 3 *"]),
            ],
        },
        Page {
            name: "Filter",
            blocks: &[
                plain(
                    "Filter",
                    &[
                        "Low pass",
                        "Band pass",
                        "High pass",
                        "Cutoff",
                        "Resonance",
                        "Key track",
                        "Velocity to cutoff",
                    ],
                ),
                plain(
                    "Chip",
                    &[
                        "Chip",
                        "Clock",
                        "Character",
                        "Volume",
                        "Volume clicks",
                        "Computer output",
                        "Noise floor",
                        "Envelope fault",
                    ],
                ),
                plain("Output", &["Level"]),
            ],
        },
        Page {
            name: "Voice",
            blocks: &[
                plain(
                    "Voice",
                    &[
                        "Voice mode",
                        "Voices",
                        "Unison detune",
                        "Width",
                        "Glide",
                        "Bend range",
                        "Hard restart",
                        "Velocity to level",
                    ],
                ),
                plain(
                    "Vibrato",
                    &[
                        "Vibrato rate",
                        "Vibrato depth",
                        "Vibrato delay",
                        "Wheel to vibrato",
                    ],
                ),
                plain("Frames", &["Frame clock", "Table start"]),
            ],
        },
    ],
};
