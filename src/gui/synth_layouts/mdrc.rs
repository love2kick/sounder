//! The layout of MDRC: the page "Sound" with all parts of the chip, and the page of the frame tables.
//! [`crate::gui::mdrc_panel`] draws them. The names here tell the page of each parameter.

use super::{Block, Display, MdrcPage, Page, SynthLayout};

/// The layout of MDRC.
pub(super) const MDRC: SynthLayout = SynthLayout {
    pages: &[
        Page {
            name: "Sound",
            blocks: &[Block {
                title: "Sound",
                display: Display::Mdrc(MdrcPage::Sound),
                params: &[
                    "Osc 1 *",
                    "Osc 2 *",
                    "Osc 3 *",
                    "Low pass",
                    "Band pass",
                    "High pass",
                    "Cutoff",
                    "Resonance",
                    "Key track",
                    "Velocity to cutoff",
                    "Chip",
                    "Clock",
                    "Character",
                    "Volume",
                    "Volume clicks",
                    "Computer output",
                    "Noise floor",
                    "Envelope fault",
                    "Level",
                    "Voice mode",
                    "Voices",
                    "Unison detune",
                    "Width",
                    "Glide",
                    "Bend range",
                    "Velocity to level",
                    "Vibrato *",
                    "Wheel to vibrato",
                ],
            }],
        },
        Page {
            name: "Tables",
            blocks: &[Block {
                title: "Tables",
                display: Display::Mdrc(MdrcPage::Tables),
                params: &["Frame clock", "Table start", "Hard restart"],
            }],
        },
    ],
};
