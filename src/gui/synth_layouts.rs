//! The pages of the Sounder synth plugins (Supernova, Mono, Sketch, FM6 and
//! Workstation) in the shared synth window style
//! (see [`super::synth_ui`]): the blocks of each page with their displays
//! and the parameter names of their knobs.
//!
//! The names are the parameter names of the plugins. The tests check that
//! each layout names each parameter of its synth one time, so a new
//! parameter is never lost.

use super::synth_ui::{Block, Display, Page, SynthLayout};

/// The attack, decay, sustain and release names of the amp envelope.
const AMP: [&str; 4] = ["Amp attack", "Amp decay", "Amp sustain", "Amp release"];

/// The attack, decay, sustain and release names of the filter envelope.
const FILTER_ENV: [&str; 4] = [
    "Filter attack",
    "Filter decay",
    "Filter sustain",
    "Filter release",
];

/// The layout of Supernova.
const SUPERNOVA: SynthLayout = SynthLayout {
    pages: &[
        Page {
            name: "Osc",
            blocks: &[
                Block {
                    title: "Osc 1",
                    display: Display::Wave {
                        wave: "Osc 1 wave",
                        width: None,
                    },
                    params: &["Osc 1 wave", "Osc 1 control 1", "Osc 1 control 2"],
                },
                Block {
                    title: "Osc 2",
                    display: Display::Wave {
                        wave: "Osc 2 wave",
                        width: None,
                    },
                    params: &["Osc 2 wave", "Osc 2 coarse", "Osc 2 fine", "Osc 2 sync"],
                },
                Block {
                    title: "Mix",
                    display: Display::None,
                    params: &["Balance", "Ring mod", "Cross mod"],
                },
                Block {
                    title: "Pitch env",
                    display: Display::None,
                    params: &[
                        "Pitch env depth",
                        "Pitch env target",
                        "Pitch env attack",
                        "Pitch env decay",
                    ],
                },
            ],
        },
        Page {
            name: "Wave",
            blocks: &[
                Block {
                    title: "Wavetable",
                    display: Display::Table {
                        table: "Table",
                        position: "Table position",
                    },
                    params: &["Table", "Table mix"],
                },
                Block {
                    title: "Position, pitch and unison",
                    display: Display::None,
                    params: &[
                        "Table position",
                        "Table coarse",
                        "Table fine",
                        "Table unison",
                        "Table detune",
                        "Table blend",
                    ],
                },
            ],
        },
        Page {
            name: "Filter",
            blocks: &[
                Block {
                    title: "Filter",
                    display: Display::Filter {
                        kind: "Filter type",
                        slope: Some("Filter slope"),
                        cutoff: "Cutoff",
                        resonance: "Resonance",
                        envelope: Some(("Filter env", FILTER_ENV)),
                    },
                    params: &[
                        "Filter type",
                        "Filter slope",
                        "Cutoff",
                        "Resonance",
                        "Key track",
                        "Filter env",
                        "Velocity to cutoff",
                    ],
                },
                Block {
                    title: "Filter env",
                    display: Display::Envelope(FILTER_ENV),
                    params: &FILTER_ENV,
                },
            ],
        },
        Page {
            name: "Env",
            blocks: &[Block {
                title: "Amp",
                display: Display::Envelope(AMP),
                params: &[
                    "Amp attack",
                    "Amp decay",
                    "Amp sustain",
                    "Amp release",
                    "Velocity to amp",
                    "Volume",
                ],
            }],
        },
        Page {
            name: "LFO",
            blocks: &[
                Block {
                    title: "LFO 1",
                    display: Display::Lfo {
                        shape: Some("LFO 1 shape"),
                        rate: "LFO 1 rate",
                        sync: Some("LFO 1 sync"),
                    },
                    params: &[
                        "LFO 1 shape",
                        "LFO 1 rate",
                        "LFO 1 sync",
                        "LFO 1 fade",
                        "LFO 1 to pitch",
                        "LFO 1 to cutoff",
                        "LFO 1 to amp",
                    ],
                },
                Block {
                    title: "LFO 2",
                    display: Display::Lfo {
                        shape: None,
                        rate: "LFO 2 rate",
                        sync: Some("LFO 2 sync"),
                    },
                    params: &[
                        "LFO 2 rate",
                        "LFO 2 sync",
                        "LFO 2 to pitch",
                        "Wheel to vibrato",
                        "LFO 2 to cutoff",
                        "LFO 2 to amp",
                    ],
                },
            ],
        },
        Page {
            name: "Voice",
            blocks: &[
                Block {
                    title: "Voice",
                    display: Display::None,
                    params: &[
                        "Voice mode",
                        "Voices",
                        "Unison",
                        "Unison detune",
                        "Glide",
                        "Bend range",
                    ],
                },
                Block {
                    title: "Layers",
                    display: Display::None,
                    params: &[
                        "Tone mode",
                        "Split key",
                        "B transpose",
                        "B detune",
                        "B osc 1 wave",
                        "B cutoff",
                        "B level",
                        "Layer spread",
                    ],
                },
            ],
        },
        Page {
            name: "Arp",
            blocks: &[
                Block {
                    title: "Arp",
                    display: Display::None,
                    params: &[
                        "Arp mode",
                        "Arp rate",
                        "Arp octaves",
                        "Arp swing",
                        "Arp gate",
                    ],
                },
                Block {
                    title: "Motion",
                    display: Display::None,
                    params: &[
                        "Motion 1 target",
                        "Motion 1 mode",
                        "Motion 1 length",
                        "Motion 2 target",
                        "Motion 2 mode",
                        "Motion 2 length",
                    ],
                },
            ],
        },
        Page {
            name: "FX",
            blocks: &[
                Block {
                    title: "Chorus",
                    display: Display::None,
                    params: &["Chorus type", "Chorus rate", "Chorus depth", "Chorus mix"],
                },
                Block {
                    title: "Delay",
                    display: Display::None,
                    params: &["Delay sync", "Delay time", "Delay feedback", "Delay mix"],
                },
            ],
        },
        Page {
            name: "Insert",
            blocks: &[
                Block {
                    title: "Insert 1",
                    display: Display::None,
                    params: &["Insert 1 *"],
                },
                Block {
                    title: "Insert 2",
                    display: Display::None,
                    params: &["Insert 2 *"],
                },
            ],
        },
    ],
};

/// The layout of Mono.
const MONO: SynthLayout = SynthLayout {
    pages: &[
        Page {
            name: "Osc",
            blocks: &[
                Block {
                    title: "Oscillators",
                    display: Display::Mix {
                        levels: &[
                            ("Saw", "saw"),
                            ("Ultrasaw", "saw"),
                            ("Pulse", "pulse"),
                            ("Triangle", "triangle"),
                            ("Noise", "noise"),
                        ],
                        width: Some("Pulse width"),
                    },
                    params: &[
                        "Saw",
                        "Ultrasaw",
                        "Ultrasaw rate",
                        "Pulse",
                        "Pulse width",
                        "Triangle",
                        "Metalizer",
                        "Noise",
                    ],
                },
                Block {
                    title: "Sub",
                    display: Display::None,
                    params: &["Sub", "Sub octave", "Sub wave"],
                },
                Block {
                    title: "Env mod",
                    display: Display::None,
                    params: &["Env to width", "Env to metal"],
                },
            ],
        },
        Page {
            name: "Filter",
            blocks: &[
                Block {
                    title: "Filter",
                    display: Display::Filter {
                        kind: "Filter mode",
                        slope: None,
                        cutoff: "Cutoff",
                        resonance: "Resonance",
                        envelope: Some(("Env amount", FILTER_ENV)),
                    },
                    params: &[
                        "Filter mode",
                        "Cutoff",
                        "Resonance",
                        "Drive",
                        "Brute factor",
                        "Key track",
                        "Env amount",
                        "Velocity to cutoff",
                    ],
                },
                Block {
                    title: "Filter env",
                    display: Display::Envelope(FILTER_ENV),
                    params: &FILTER_ENV,
                },
            ],
        },
        Page {
            name: "Filter 2",
            blocks: &[Block {
                title: "Filter 2",
                display: Display::Filter {
                    kind: "Filter 2 type",
                    slope: None,
                    cutoff: "Filter 2 cutoff",
                    resonance: "Filter 2 resonance",
                    envelope: Some(("Filter 2 env", FILTER_ENV)),
                },
                params: &["Filter 2 *", "Filter routing", "Filter balance"],
            }],
        },
        Page {
            name: "Env",
            blocks: &[Block {
                title: "Amp",
                display: Display::Envelope(AMP),
                params: &[
                    "Amp attack",
                    "Amp decay",
                    "Amp sustain",
                    "Amp release",
                    "Velocity to amp",
                    "Volume",
                ],
            }],
        },
        Page {
            name: "LFO",
            blocks: &[
                Block {
                    title: "LFO 1",
                    display: Display::Lfo {
                        shape: Some("LFO 1 shape"),
                        rate: "LFO 1 rate",
                        sync: Some("LFO 1 sync"),
                    },
                    params: &[
                        "LFO 1 shape",
                        "LFO 1 rate",
                        "LFO 1 sync",
                        "LFO 1 to pitch",
                        "LFO 1 to width",
                        "LFO 1 to metal",
                        "LFO 1 to cutoff",
                        "LFO 1 to amp",
                    ],
                },
                Block {
                    title: "LFO 2",
                    display: Display::Lfo {
                        shape: Some("LFO 2 shape"),
                        rate: "LFO 2 rate",
                        sync: Some("LFO 2 sync"),
                    },
                    params: &[
                        "LFO 2 shape",
                        "LFO 2 rate",
                        "LFO 2 sync",
                        "Vibrato",
                        "Wheel to vibrato",
                    ],
                },
            ],
        },
        Page {
            name: "Voice",
            blocks: &[
                Block {
                    title: "Voice",
                    display: Display::None,
                    params: &[
                        "Note priority",
                        "Legato",
                        "Glide",
                        "Bend range",
                        "Pressure to cutoff",
                    ],
                },
                Block {
                    title: "Arp",
                    display: Display::None,
                    params: &[
                        "Arp mode",
                        "Arp rate",
                        "Arp octaves",
                        "Arp swing",
                        "Arp gate",
                    ],
                },
            ],
        },
        Page {
            name: "Seq",
            blocks: &[Block {
                title: "Note sequencer",
                display: Display::Sequencer,
                params: &["Sequencer", "Seq hold", "Seq accent", "Seq slide"],
            }],
        },
    ],
};

/// The layout of Sketch.
const SKETCH: SynthLayout = SynthLayout {
    pages: &[
        Page {
            name: "Osc",
            blocks: &[
                Block {
                    title: "Osc",
                    display: Display::Wave {
                        wave: "Wave",
                        width: None,
                    },
                    params: &["Wave", "Unison", "Detune"],
                },
                Block {
                    title: "Filter",
                    display: Display::Filter {
                        kind: "",
                        slope: None,
                        cutoff: "Cutoff",
                        resonance: "Resonance",
                        envelope: Some(("Env amount", ["Attack", "Decay", "Sustain", "Release"])),
                    },
                    params: &["Cutoff", "Resonance", "Env amount", "Key track"],
                },
                Block {
                    title: "Env",
                    display: Display::Envelope(["Attack", "Decay", "Sustain", "Release"]),
                    params: &["Attack", "Decay", "Sustain", "Release"],
                },
            ],
        },
        Page {
            name: "LFO",
            blocks: &[
                Block {
                    title: "LFO",
                    display: Display::Lfo {
                        shape: Some("LFO shape"),
                        rate: "LFO rate",
                        sync: Some("LFO sync"),
                    },
                    params: &[
                        "LFO shape",
                        "LFO rate",
                        "LFO sync",
                        "LFO to cutoff",
                        "Vibrato",
                    ],
                },
                Block {
                    title: "Voice",
                    display: Display::None,
                    params: &["Mode", "Glide", "Bend range", "Chorus", "Volume"],
                },
            ],
        },
    ],
};

/// The page of FM6 operator `$n`: its envelope, scaling, level and
/// frequency, then its wave. The block title is the start of the parameter
/// names, so the knobs show the rest (`Rate 1` for `Op 1 rate 1`).
macro_rules! fm6_operator {
    ($n:literal) => {
        Page {
            name: concat!("Op ", $n),
            blocks: &[
                Block {
                    title: concat!("Op ", $n),
                    display: Display::None,
                    params: &[
                        concat!("Op ", $n, " rate *"),
                        concat!("Op ", $n, " level *"),
                        concat!("Op ", $n, " break point"),
                        concat!("Op ", $n, " left *"),
                        concat!("Op ", $n, " right *"),
                        concat!("Op ", $n, " amp mod sens"),
                        concat!("Op ", $n, " velocity sens"),
                        concat!("Op ", $n, " output level"),
                        concat!("Op ", $n, " mode"),
                        concat!("Op ", $n, " coarse"),
                        concat!("Op ", $n, " fine"),
                        concat!("Op ", $n, " detune"),
                    ],
                },
                Block {
                    title: "Wave",
                    display: Display::None,
                    params: &[concat!("Op ", $n, " wave"), concat!("Op ", $n, " shape")],
                },
            ],
        }
    };
}

/// The layout of FM6: a page for each operator and the global page.
const FM6: SynthLayout = SynthLayout {
    pages: &[
        Page {
            name: "Routing",
            blocks: &[
                Block {
                    title: "Operators",
                    display: Display::FmRouting,
                    params: &[],
                },
                Block {
                    title: "Routing",
                    display: Display::None,
                    params: &["Routing", "Algorithm", "Feedback"],
                },
            ],
        },
        Page {
            name: "Global",
            blocks: &[
                Block {
                    title: "LFO",
                    display: Display::Lfo {
                        shape: Some("LFO wave"),
                        rate: "LFO speed",
                        sync: None,
                    },
                    params: &[
                        "LFO wave",
                        "LFO speed",
                        "LFO delay",
                        "LFO pitch depth",
                        "LFO amp depth",
                        "LFO key sync",
                        "Pitch mod sens",
                    ],
                },
                Block {
                    title: "Voice",
                    display: Display::None,
                    params: &[
                        "Voice mode",
                        "Osc key sync",
                        "Transpose",
                        "Glide",
                        "Bend range",
                        "Wheel to pitch",
                        "Wheel to amp",
                        "Output",
                        "Volume",
                    ],
                },
            ],
        },
        Page {
            name: "Pitch env",
            blocks: &[Block {
                title: "Pitch envelope",
                display: Display::None,
                params: &["Pitch rate *", "Pitch level *"],
            }],
        },
        fm6_operator!(1),
        fm6_operator!(2),
        fm6_operator!(3),
        fm6_operator!(4),
        fm6_operator!(5),
        fm6_operator!(6),
        fm6_operator!(7),
        fm6_operator!(8),
    ],
};

/// The layout of Workstation.
const WORKSTATION: SynthLayout = SynthLayout {
    pages: &[
        Page {
            name: "Osc",
            blocks: &[
                Block {
                    title: "Osc 1",
                    display: Display::None,
                    params: &[
                        "Oscillators",
                        "Osc 1 sample",
                        "Osc 1 level",
                        "Osc 1 octave",
                        "Osc 1 transpose",
                    ],
                },
                Block {
                    title: "Osc 2",
                    display: Display::None,
                    params: &[
                        "Osc 2 sample",
                        "Osc 2 level",
                        "Osc 2 octave",
                        "Osc 2 interval",
                        "Osc 2 detune",
                    ],
                },
                Block {
                    title: "Pitch env",
                    display: Display::None,
                    params: &[
                        "Pitch env start",
                        "Pitch env attack",
                        "Pitch env release level",
                        "Pitch env release",
                    ],
                },
            ],
        },
        Page {
            name: "Zones",
            blocks: &[Block {
                title: "Sample zones",
                display: Display::Zones,
                params: &[],
            }],
        },
        Page {
            name: "Filter",
            blocks: &[
                Block {
                    title: "Filter",
                    display: Display::Filter {
                        kind: "Filter type",
                        slope: None,
                        cutoff: "Cutoff",
                        resonance: "Resonance",
                        envelope: Some(("Filter env amount", FILTER_ENV)),
                    },
                    params: &[
                        "Filter type",
                        "Cutoff",
                        "Resonance",
                        "Filter morph",
                        "Filter env amount",
                        "Key tracking",
                        "Velocity to cutoff",
                        "Osc 2 cutoff",
                        "Pressure to cutoff",
                    ],
                },
                Block {
                    title: "Filter env",
                    display: Display::Envelope(FILTER_ENV),
                    params: &FILTER_ENV,
                },
            ],
        },
        Page {
            name: "Env",
            blocks: &[Block {
                title: "Amp",
                display: Display::Envelope(AMP),
                params: &[
                    "Amp attack",
                    "Amp decay",
                    "Amp sustain",
                    "Amp release",
                    "Velocity to level",
                    "Key level scaling",
                    "Level",
                    "Pan",
                ],
            }],
        },
        Page {
            name: "LFO",
            blocks: &[
                Block {
                    title: "LFO",
                    display: Display::Lfo {
                        shape: Some("LFO wave"),
                        rate: "LFO rate",
                        sync: None,
                    },
                    params: &[
                        "LFO wave",
                        "LFO rate",
                        "LFO delay",
                        "LFO to pitch",
                        "LFO to cutoff",
                    ],
                },
                Block {
                    title: "Controllers",
                    display: Display::None,
                    params: &["Mod wheel to pitch", "Bend range"],
                },
            ],
        },
        Page {
            name: "FX",
            blocks: &[
                Block {
                    title: "FX 1",
                    display: Display::None,
                    params: &["FX 1 *"],
                },
                Block {
                    title: "FX 2",
                    display: Display::None,
                    params: &["FX 2 *"],
                },
                Block {
                    title: "Routing",
                    display: Display::None,
                    params: &["FX routing"],
                },
            ],
        },
        Page {
            name: "Combi",
            blocks: &[
                Block {
                    title: "Mode",
                    display: Display::None,
                    params: &["Mode", "Voices"],
                },
                Block {
                    title: "T1",
                    display: Display::None,
                    params: &["T1 *"],
                },
                Block {
                    title: "T2",
                    display: Display::None,
                    params: &["T2 *"],
                },
                Block {
                    title: "T3",
                    display: Display::None,
                    params: &["T3 *"],
                },
                Block {
                    title: "T4",
                    display: Display::None,
                    params: &["T4 *"],
                },
            ],
        },
        Page {
            name: "Combi 5-8",
            blocks: &[
                Block {
                    title: "T5",
                    display: Display::None,
                    params: &["T5 *"],
                },
                Block {
                    title: "T6",
                    display: Display::None,
                    params: &["T6 *"],
                },
                Block {
                    title: "T7",
                    display: Display::None,
                    params: &["T7 *"],
                },
                Block {
                    title: "T8",
                    display: Display::None,
                    params: &["T8 *"],
                },
            ],
        },
    ],
};

/// Give the layout of the Sounder synth plugin `plugin_id`, or `None` for
/// another plugin (it keeps the sections of its parameter groups).
pub fn plugin_layout(plugin_id: &str) -> Option<&'static SynthLayout> {
    match plugin_id {
        sounder_supernova::ID => Some(&SUPERNOVA),
        sounder_mono::ID => Some(&MONO),
        sounder_sketch::ID => Some(&SKETCH),
        sounder_fm6::ID => Some(&FM6),
        sounder_workstation::ID => Some(&WORKSTATION),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use sounder_synths::params::ParamSpec;

    use super::*;
    use crate::gui::synth_ui::matches;

    /// Check that `layout` names each parameter of `params` one time and
    /// that each name matches a parameter (see [`matches`]).
    fn assert_complete(layout: &SynthLayout, params: &[ParamSpec], synth: &str) {
        let names: Vec<&str> = layout
            .pages
            .iter()
            .flat_map(|page| page.blocks)
            .flat_map(|block| block.params.iter().chain(block.display.params()).copied())
            .collect();
        for spec in params {
            let count = names.iter().filter(|n| matches(n, spec.name)).count();
            assert_eq!(count, 1, "{synth}: {} is named {count} times", spec.name);
        }
        for name in names {
            assert!(
                params.iter().any(|spec| matches(name, spec.name)),
                "{synth}: no parameter {name}"
            );
        }
    }

    #[test]
    fn layouts_name_each_parameter_one_time() {
        assert_complete(&SUPERNOVA, &sounder_supernova::PARAMS, "Supernova");
        assert_complete(&MONO, &sounder_mono::PARAMS, "Mono");
        assert_complete(&SKETCH, &sounder_sketch::PARAMS, "Sketch");
        assert_complete(&FM6, &sounder_fm6::PARAMS, "FM6");
        assert_complete(&WORKSTATION, &sounder_workstation::PARAMS, "Workstation");
        assert!(plugin_layout("org.example.other").is_none());
    }
}
