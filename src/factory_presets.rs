//! The factory presets of the built-in devices, and the test that keeps the
//! preset files in `presets/builtin.<label>/` equal to this table.
//!
//! Run the tests with `SOUNDER_WRITE_PRESETS=1` to write the files again after a change.

use std::path::PathBuf;

use sounder_dsp::param::ParamInfo;
use sounder_engine::{device_params, instrument_params};
use sounder_model::{DeviceKind, InstrumentKind, PRESET_EXTENSION, PluginPreset};

use crate::presets;

/// A preset: the name and the values that differ from the defaults (parameter name, value).
type Preset = (&'static str, &'static [(&'static str, f32)]);

/// The presets of the synth.
const SYNTH: &[Preset] = &[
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
const SAMPLER: &[Preset] = &[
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

/// The presets of the EQ.
const EQ: &[Preset] = &[
    ("Init", &[]),
    (
        "Low cut and air",
        &[
            ("Low gain", -12.0),
            ("High gain", 3.0),
            ("High freq", 10_000.0),
        ],
    ),
    (
        "Warm",
        &[
            ("Low gain", 3.0),
            ("Mid 2 gain", -2.0),
            ("High gain", -4.0),
            ("High freq", 6_000.0),
        ],
    ),
    (
        "Vocal presence",
        &[
            ("Low freq", 120.0),
            ("Low gain", -6.0),
            ("Mid 2 freq", 3_500.0),
            ("Mid 2 gain", 3.0),
        ],
    ),
    (
        "Telephone",
        &[
            ("Low freq", 400.0),
            ("Low gain", -18.0),
            ("High freq", 3_000.0),
            ("High gain", -18.0),
            ("Mid 1 freq", 1_200.0),
            ("Mid 1 gain", 6.0),
        ],
    ),
];

/// The presets of the compressor.
const COMPRESSOR: &[Preset] = &[
    ("Init", &[]),
    (
        "Gentle glue",
        &[
            ("Threshold", -12.0),
            ("Ratio", 2.0),
            ("Attack", 0.03),
            ("Release", 0.3),
            ("Makeup", 2.0),
        ],
    ),
    (
        "Drum punch",
        &[
            ("Threshold", -20.0),
            ("Ratio", 4.0),
            ("Attack", 0.015),
            ("Release", 0.1),
            ("Makeup", 4.0),
        ],
    ),
    (
        "Vocal leveler",
        &[
            ("Threshold", -24.0),
            ("Ratio", 3.0),
            ("Attack", 0.005),
            ("Release", 0.2),
            ("Makeup", 6.0),
        ],
    ),
    (
        "Parallel smash",
        &[
            ("Threshold", -40.0),
            ("Ratio", 20.0),
            ("Attack", 0.001),
            ("Makeup", 12.0),
            ("Mix", 0.3),
        ],
    ),
    (
        "Limiter",
        &[
            ("Threshold", -3.0),
            ("Ratio", 20.0),
            ("Attack", 0.0001),
            ("Release", 0.05),
            ("Knee", 0.0),
            ("Lookahead", 0.005),
        ],
    ),
];

/// The presets of the delay.
const DELAY: &[Preset] = &[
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
];

/// The presets of the reverb.
const REVERB: &[Preset] = &[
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
];

/// The presets of the filter.
const FILTER: &[Preset] = &[
    ("Init", &[]),
    ("Low-pass dark", &[("Cutoff", 600.0), ("Resonance", 0.1)]),
    ("High-pass thin", &[("Type", 1.0), ("Cutoff", 400.0)]),
    (
        "Band-pass radio",
        &[("Type", 2.0), ("Cutoff", 1_500.0), ("Resonance", 0.5)],
    ),
    ("Resonant sweep", &[("Cutoff", 1_000.0), ("Resonance", 0.8)]),
];

/// The presets of the utility.
const UTILITY: &[Preset] = &[
    ("Init", &[]),
    ("Mono", &[("Width", 0.0)]),
    ("Wide", &[("Width", 1.6)]),
    ("Minus 6 dB", &[("Gain", -6.0)]),
];

/// The presets of the arpeggiator.
const ARP: &[Preset] = &[
    ("Init", &[]),
    ("Up 2 octaves", &[("Octaves", 2.0)]),
    ("Down eighths", &[("Style", 1.0), ("Rate", 3.0)]),
    (
        "Random 32nds",
        &[("Style", 3.0), ("Rate", 0.0), ("Gate", 0.3)],
    ),
    (
        "Up and down triplets",
        &[("Style", 2.0), ("Rate", 2.0), ("Octaves", 2.0)],
    ),
];

/// The presets of the chord effect.
const CHORD: &[Preset] = &[
    ("Major", &[]),
    ("Minor", &[("Shift 1", 3.0)]),
    ("Seventh", &[("Shift 3", 10.0)]),
    ("Octaves", &[("Shift 1", 12.0), ("Shift 2", -12.0)]),
    ("Power", &[("Shift 1", 7.0), ("Shift 2", 12.0)]),
];

/// The presets of the scale effect.
const SCALE: &[Preset] = &[
    ("C major", &[]),
    ("A minor", &[("Root", 9.0), ("Scale", 1.0)]),
    ("C minor pentatonic", &[("Scale", 10.0)]),
    ("D dorian", &[("Root", 2.0), ("Scale", 2.0)]),
];

/// The presets of the note length effect.
const LENGTH: &[Preset] = &[
    ("Eighth", &[]),
    ("Staccato", &[("Length", 0.0)]),
    ("Whole bar", &[("Length", 5.0)]),
];

/// The presets of the velocity effect.
const VELOCITY: &[Preset] = &[
    ("Init", &[]),
    ("Soft", &[("Out high", 80.0)]),
    ("Fixed 100", &[("Out low", 100.0), ("Out high", 100.0)]),
    ("Human", &[("Random", 12.0)]),
];

/// The presets of the random pitch effect.
const RANDOM: &[Preset] = &[
    ("Init", &[]),
    ("Octave jumps", &[("Chance", 0.3), ("Range", 12.0)]),
    ("Small steps", &[("Chance", 0.5), ("Range", 2.0)]),
];

/// The preset ID, the parameter list and the presets of each built-in device
/// (the drum machine is in [`drum_presets`]).
fn tables() -> Vec<(String, &'static [ParamInfo], &'static [Preset])> {
    let instrument = |kind: InstrumentKind, list| {
        (
            presets::builtin_id(kind.label()),
            instrument_params(kind),
            list,
        )
    };
    let device =
        |kind: DeviceKind, list| (presets::builtin_id(kind.label()), device_params(kind), list);
    vec![
        instrument(InstrumentKind::Synth, SYNTH),
        instrument(InstrumentKind::Sampler, SAMPLER),
        device(DeviceKind::Eq, EQ),
        device(DeviceKind::Compressor, COMPRESSOR),
        device(DeviceKind::Delay, DELAY),
        device(DeviceKind::Reverb, REVERB),
        device(DeviceKind::Filter, FILTER),
        device(DeviceKind::Utility, UTILITY),
        device(DeviceKind::Arpeggiator, ARP),
        device(DeviceKind::Chord, CHORD),
        device(DeviceKind::Scale, SCALE),
        device(DeviceKind::NoteLength, LENGTH),
        device(DeviceKind::Velocity, VELOCITY),
        device(DeviceKind::Random, RANDOM),
    ]
}

/// The presets of the drum machine: one change for all 16 pads.
fn drum_presets() -> Vec<(&'static str, Vec<(String, f32)>)> {
    let all_pads = |name: &str, value: f32| -> Vec<(String, f32)> {
        (1..=sounder_dsp::drums::PADS)
            .map(|pad| (format!("Pad {pad} {name}"), value))
            .collect()
    };
    vec![
        ("Init", Vec::new()),
        ("Tight", all_pads("Decay", 0.12)),
        ("Dirty", all_pads("Drive", 9.0)),
        ("Lo-fi", all_pads("Cutoff", 3_500.0)),
        ("Soft hits", all_pads("Velocity to filter", 0.6)),
    ]
}

/// Give the state text of a preset: one line for each changed value.
fn state(params: &[ParamInfo], changes: &[(String, f32)]) -> Vec<u8> {
    for (name, _) in changes {
        assert!(
            params.iter().any(|info| info.name == name),
            "no parameter {name}"
        );
    }
    changes
        .iter()
        .map(|(name, value)| format!("{name} = {value}\n"))
        .collect::<String>()
        .into_bytes()
}

/// All factory presets of the built-in devices.
fn all() -> Vec<PluginPreset> {
    let mut list = Vec::new();
    for (id, params, presets) in tables() {
        for (name, changes) in presets {
            let changes: Vec<(String, f32)> =
                changes.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect();
            list.push(PluginPreset {
                plugin_id: id.clone(),
                name: (*name).to_owned(),
                state: Some(state(params, &changes)),
            });
        }
    }
    let drums = instrument_params(InstrumentKind::Drums);
    for (name, changes) in drum_presets() {
        list.push(PluginPreset {
            plugin_id: presets::builtin_id(InstrumentKind::Drums.label()),
            name: name.to_owned(),
            state: Some(state(drums, &changes)),
        });
    }
    list
}

#[test]
fn factory_preset_files_match_the_table() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("presets");
    let write = std::env::var_os("SOUNDER_WRITE_PRESETS").is_some();
    for preset in all() {
        let folder = root.join(&preset.plugin_id);
        let path = folder.join(format!("{}.{PRESET_EXTENSION}", preset.name));
        if write {
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(&path, preset.to_ron().unwrap()).unwrap();
        }
        let saved = presets::read(&path).ok();
        assert_eq!(saved.as_ref(), Some(&preset), "{}", path.display());
    }
}

#[test]
fn each_built_in_device_has_presets_that_load() {
    let ids: Vec<String> = all().into_iter().map(|p| p.plugin_id).collect();
    for kind in InstrumentKind::ALL {
        assert!(ids.contains(&presets::builtin_id(kind.label())), "{kind:?}");
    }
    for kind in DeviceKind::ALL.into_iter().chain(DeviceKind::MIDI_EFFECTS) {
        assert!(ids.contains(&presets::builtin_id(kind.label())), "{kind:?}");
    }
    for (id, params, presets) in tables() {
        for (name, changes) in presets {
            let text = state(
                params,
                &changes
                    .iter()
                    .map(|(n, v)| ((*n).to_owned(), *v))
                    .collect::<Vec<_>>(),
            );
            let values = presets::decode_values(params, &text).unwrap();
            for (param, value) in *changes {
                let index = params.iter().position(|i| i.name == *param).unwrap();
                assert_eq!(
                    values[index], *value,
                    "{id} {name} {param}: value out of range"
                );
            }
        }
    }
}
