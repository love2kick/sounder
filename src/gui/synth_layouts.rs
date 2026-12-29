//! The pages of the Sounder synth plugins (Supernova, Mono, Sketch, FM6,
//! Workstation and MDRC) in the shared synth window style
//! (see [`super::synth_ui`]): the blocks of each page with their displays
//! and the parameter names of their knobs.
//!
//! The names are the parameter names of the plugins. The tests check that
//! each layout names each parameter of its synth one time, so a new
//! parameter is never lost.

mod layout;
mod mdrc;

pub use self::layout::{
    Block, Display, FilterNames, LfoNames, MdrcPage, Page, SynthLayout, UnisonNames,
};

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
                    display: Display::Unison(UnisonNames {
                        wave: "Osc 1 wave",
                        detune: "Osc 1 control 1",
                        mix: "Osc 1 control 2",
                        unison: "Unison",
                        spread: "Unison detune",
                    }),
                    params: &[
                        "Osc 1 wave",
                        "Osc 1 control 1",
                        "Osc 1 control 2",
                        "Unison",
                        "Unison detune",
                    ],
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
                    display: Display::Filter(FilterNames {
                        kind: "Filter type",
                        slope: Some("Filter slope"),
                        cutoff: "Cutoff",
                        resonance: "Resonance",
                        envelope: Some(("Filter env", FILTER_ENV)),
                    }),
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
            blocks: &[
                Block {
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
            name: "LFO",
            blocks: &[
                Block {
                    title: "LFO 1",
                    display: Display::Lfo(LfoNames {
                        shape: Some("LFO 1 shape"),
                        rate: "LFO 1 rate",
                        sync: Some("LFO 1 sync"),
                    }),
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
                    display: Display::Lfo(LfoNames {
                        shape: None,
                        rate: "LFO 2 rate",
                        sync: Some("LFO 2 sync"),
                    }),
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
                    params: &["Voice mode", "Voices", "Glide", "Bend range"],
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

/// The layout of Mono: one page (its skin has no tabs) with the modules in
/// the signal order. The note sequencer shows under the modules (see
/// [`Display::Sequencer`]).
const MONO: SynthLayout = SynthLayout {
    pages: &[Page {
        name: "Mono",
        blocks: &[
            Block {
                title: "Osc",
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
                    "Env to width",
                    "Env to metal",
                ],
            },
            Block {
                title: "Sub",
                display: Display::None,
                params: &["Sub", "Sub octave", "Sub wave"],
            },
            Block {
                title: "Filter 1",
                display: Display::None,
                params: &[
                    "Filter mode",
                    "Cutoff",
                    "Resonance",
                    "Drive",
                    "Brute factor",
                    "Key track",
                    "Env amount",
                    "Velocity to cutoff",
                    "Pressure to cutoff",
                ],
            },
            Block {
                title: "Filter 2",
                display: Display::None,
                params: &["Filter 2 *", "Filter routing", "Filter balance"],
            },
            Block {
                title: "Filter env",
                display: Display::None,
                params: &FILTER_ENV,
            },
            Block {
                title: "Amp",
                display: Display::None,
                params: &[
                    "Amp attack",
                    "Amp decay",
                    "Amp sustain",
                    "Amp release",
                    "Velocity to amp",
                    "Volume",
                ],
            },
            Block {
                title: "LFO 1",
                display: Display::Lfo(LfoNames {
                    shape: Some("LFO 1 shape"),
                    rate: "LFO 1 rate",
                    sync: Some("LFO 1 sync"),
                }),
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
                display: Display::Lfo(LfoNames {
                    shape: Some("LFO 2 shape"),
                    rate: "LFO 2 rate",
                    sync: Some("LFO 2 sync"),
                }),
                params: &[
                    "LFO 2 shape",
                    "LFO 2 rate",
                    "LFO 2 sync",
                    "Vibrato",
                    "Wheel to vibrato",
                ],
            },
            Block {
                title: "Voice",
                display: Display::None,
                params: &["Note priority", "Legato", "Glide", "Bend range"],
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
            Block {
                title: "Seq",
                display: Display::Sequencer,
                params: &["Sequencer", "Seq hold", "Seq accent", "Seq slide"],
            },
        ],
    }],
};

/// The layout of Sketch: one page (its skin has no tabs) with all blocks in one row.
const SKETCH: SynthLayout = SynthLayout {
    pages: &[Page {
        name: "Sketch",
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
                display: Display::None,
                params: &["Cutoff", "Resonance", "Env amount", "Key track"],
            },
            Block {
                title: "Env",
                display: Display::Envelope(["Attack", "Decay", "Sustain", "Release"]),
                params: &["Attack", "Decay", "Sustain", "Release"],
            },
            Block {
                title: "LFO",
                display: Display::Lfo(LfoNames {
                    shape: Some("LFO shape"),
                    rate: "LFO rate",
                    sync: Some("LFO sync"),
                }),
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
            // At the end: the knobs keep their places.
            Block {
                title: "Filter curve",
                display: Display::SketchFilter,
                params: &[],
            },
        ],
    }],
};

/// The layout of FM6. The home page is the routing with the knobs of the
/// selected operator: `#` in a name is the number of the selected operator
/// (see [`super::synth_hero::operator`]).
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
                Block {
                    title: "Op #",
                    display: Display::FmOperator,
                    params: &[
                        "Op # mode",
                        "Op # coarse",
                        "Op # fine",
                        "Op # detune",
                        "Op # velocity sens",
                        "Op # amp mod sens",
                    ],
                },
            ],
        },
        Page {
            name: "Ops",
            blocks: &[
                Block {
                    title: "Op # envelope",
                    display: Display::FmOperator,
                    params: &["Op # rate *", "Op # level *"],
                },
                Block {
                    title: "Envelopes",
                    display: Display::FmEnvelopes,
                    params: &[],
                },
                Block {
                    title: "Op # keyboard scaling",
                    display: Display::None,
                    params: &["Op # break point", "Op # left *", "Op # right *"],
                },
                Block {
                    title: "Op # wave",
                    display: Display::None,
                    params: &["Op # wave", "Op # shape"],
                },
            ],
        },
        Page {
            name: "Global",
            blocks: &[Block {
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
            }],
        },
        Page {
            name: "LFO",
            blocks: &[Block {
                title: "LFO",
                display: Display::Lfo(LfoNames {
                    shape: Some("LFO wave"),
                    rate: "LFO speed",
                    sync: None,
                }),
                params: &[
                    "LFO wave",
                    "LFO speed",
                    "LFO delay",
                    "LFO pitch depth",
                    "LFO amp depth",
                    "LFO key sync",
                    "Pitch mod sens",
                ],
            }],
        },
        Page {
            name: "Pitch",
            blocks: &[Block {
                title: "Pitch envelope",
                display: Display::None,
                params: &["Pitch rate *", "Pitch level *"],
            }],
        },
    ],
};

/// The layout of Workstation.
const WORKSTATION: SynthLayout = SynthLayout {
    pages: &[
        Page {
            name: "Program",
            blocks: &[Block {
                title: "Programs, zones and parts",
                display: Display::Rompler,
                params: &[],
            }],
        },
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
            name: "Filter",
            blocks: &[
                Block {
                    title: "Filter",
                    display: Display::Filter(FilterNames {
                        kind: "Filter type",
                        slope: None,
                        cutoff: "Cutoff",
                        resonance: "Resonance",
                        envelope: Some(("Filter env amount", FILTER_ENV)),
                    }),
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
                    display: Display::Lfo(LfoNames {
                        shape: Some("LFO wave"),
                        rate: "LFO rate",
                        sync: None,
                    }),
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
        sounder_mdrc::ID => Some(&mdrc::MDRC),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use sounder_synths::params::ParamSpec;

    use super::layout::matches;
    use super::*;

    /// Check that `layout` names each parameter of `params` one time and
    /// that each name matches a parameter (see [`matches`]).
    fn assert_complete(layout: &SynthLayout, params: &[ParamSpec], synth: &str) {
        // `#` stands for each FM6 operator.
        let names: Vec<String> = layout
            .pages
            .iter()
            .flat_map(|page| page.blocks)
            .flat_map(|block| block.params.iter().chain(block.display.params()))
            .flat_map(|name| match name.contains('#') {
                true => (1..=8)
                    .map(|op| name.replace('#', &op.to_string()))
                    .collect(),
                false => vec![(*name).to_owned()],
            })
            .collect();
        for spec in params {
            let count = names.iter().filter(|n| matches(n, spec.name)).count();
            assert_eq!(count, 1, "{synth}: {} is named {count} times", spec.name);
        }
        for name in names {
            assert!(
                params.iter().any(|spec| matches(&name, spec.name)),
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
        assert_complete(&mdrc::MDRC, &sounder_mdrc::PARAMS, "MDRC");
        assert!(plugin_layout("org.example.other").is_none());
    }
}
