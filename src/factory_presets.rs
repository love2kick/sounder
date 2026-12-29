//! The factory presets of the built-in devices, and the test that keeps the
//! preset files in `presets/builtin.<label>/` equal to this table.
//!
//! Run the tests with `SOUNDER_WRITE_PRESETS=1` to write the files again after a change.

use std::path::PathBuf;

use sounder_dsp::effects::eq::{self, PointType};
use sounder_dsp::effects::{glue, limiter};
use sounder_dsp::param::ParamInfo;
use sounder_engine::{device_params, instrument_params};
use sounder_model::{
    ChainInstrument, DeviceId, DeviceKind, DeviceModel, InstrumentKind, MacroMap, MacroTarget,
    PRESET_EXTENSION, PluginPreset, RackChain, RackModel, Zone,
};

use crate::presets;

mod delays;
mod design;
mod distortion;
mod dynamics;
mod effect_tests;
mod filters;
mod gate_tests;
mod instruments;
mod midi;
mod modulators;
mod synth2;
mod tools;
mod tracks;

use delays::*;
use distortion::*;
use dynamics::*;
use filters::*;
use instruments::*;
use midi::*;
use modulators::*;
use tools::*;

/// A preset: the name and the values that differ from the defaults (parameter name, value).
type Preset = (&'static str, &'static [(&'static str, f32)]);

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
        instrument(InstrumentKind::External, EXTERNAL),
        device(DeviceKind::Eq, EQ),
        device(DeviceKind::Compressor, COMPRESSOR),
        device(DeviceKind::Gate, GATE),
        device(DeviceKind::Delay, DELAY),
        device(DeviceKind::Reverb, REVERB),
        device(DeviceKind::Filter, FILTER),
        device(DeviceKind::Utility, UTILITY),
        device(DeviceKind::Limiter, LIMITER),
        device(DeviceKind::Glue, GLUE),
        device(DeviceKind::Multiband, MULTIBAND),
        device(DeviceKind::Saturator, SATURATOR),
        device(DeviceKind::Clipper, CLIPPER),
        device(DeviceKind::TimeShaper, TIME_SHAPER),
        device(DeviceKind::Overdrive, OVERDRIVE),
        device(DeviceKind::Distortion, DISTORTION),
        device(DeviceKind::Redux, REDUX),
        device(DeviceKind::AutoFilter, AUTO_FILTER),
        device(DeviceKind::AutoPan, AUTO_PAN),
        device(DeviceKind::Chorus, CHORUS),
        device(DeviceKind::Phaser, PHASER),
        device(DeviceKind::BeatRepeat, BEAT_REPEAT),
        device(DeviceKind::GrainDelay, GRAIN_DELAY),
        device(DeviceKind::FilterDelay, FILTER_DELAY),
        device(DeviceKind::Vocoder, VOCODER),
        device(DeviceKind::Spectrum, SPECTRUM),
        device(DeviceKind::Tuner, TUNER),
        device(DeviceKind::Arpeggiator, ARP),
        device(DeviceKind::Chord, CHORD),
        device(DeviceKind::Scale, SCALE),
        device(DeviceKind::NoteLength, LENGTH),
        device(DeviceKind::Velocity, VELOCITY),
        device(DeviceKind::Random, RANDOM),
        device(DeviceKind::Loudness, LOUDNESS),
        device(DeviceKind::Convolution, CONVOLUTION),
        device(DeviceKind::Lfo, LFO_MODULATOR),
        device(DeviceKind::EnvelopeFollower, FOLLOWER),
        device(DeviceKind::StepModulator, STEP_MODULATOR),
        device(DeviceKind::RandomModulator, RANDOM_MODULATOR),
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
                rack: None,
                tags: Vec::new(),
            });
        }
    }
    let synth2 = instrument_params(InstrumentKind::Synth2);
    for (name, tags, changes) in synth2::PRESETS {
        let changes: Vec<(String, f32)> =
            changes.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect();
        list.push(PluginPreset {
            plugin_id: presets::builtin_id(InstrumentKind::Synth2.label()),
            name: (*name).to_owned(),
            state: Some(state(synth2, &changes)),
            rack: None,
            tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        });
    }
    for design in design::presets() {
        list.push(PluginPreset {
            plugin_id: presets::builtin_id(InstrumentKind::Synth2.label()),
            name: design.name.to_owned(),
            state: Some(design.state()),
            rack: None,
            tags: design.tags.iter().map(|tag| (*tag).to_owned()).collect(),
        });
    }
    let drums = instrument_params(InstrumentKind::Drums);
    for (name, changes) in drum_presets() {
        list.push(PluginPreset {
            plugin_id: presets::builtin_id(InstrumentKind::Drums.label()),
            name: name.to_owned(),
            state: Some(state(drums, &changes)),
            rack: None,
            tags: Vec::new(),
        });
    }
    list.extend(rack_presets());
    list.extend(patch_presets());
    list
}

/// The factory presets of the Sounder Patch instrument and effect: the
/// factory patches with the default knob values.
fn patch_presets() -> Vec<PluginPreset> {
    use sounder_patch::{PatchKind, factory};
    [factory::init_instrument(), factory::init_effect()]
        .into_iter()
        .chain(factory::all())
        .map(|patch| {
            let label = match patch.kind {
                PatchKind::Instrument => InstrumentKind::Patch.label(),
                PatchKind::Effect => DeviceKind::Patch.label(),
            };
            PluginPreset {
                plugin_id: presets::builtin_id(label),
                name: patch.name.clone(),
                state: Some(presets::encode_patch(&patch).into_bytes()),
                rack: None,
                tags: patch.tags.clone(),
            }
        })
        .collect()
}

/// Give a device model with the default values and the changes (parameter name, value).
fn device(id: u32, kind: DeviceKind, changes: &[(&str, f32)]) -> DeviceModel {
    DeviceModel {
        old_ranges: false,
        modulation: Vec::new(),
        modulator: None,
        sidechain: None,
        id: DeviceId(id),
        kind,
        params: values(device_params(kind), changes),
        bypass: false,
        plugin: None,
        rack: None,
        impulse: None,
        patch: None,
    }
}

/// Give the default values of a parameter list with the changes (parameter name, value).
fn values(params: &[ParamInfo], changes: &[(&str, f32)]) -> Vec<f32> {
    let mut values = sounder_dsp::param::defaults(params);
    for (name, value) in changes {
        let index = params.iter().position(|i| i.name == *name).unwrap();
        values[index] = *value;
    }
    values
}

/// Give a chain with a name, devices and a key zone.
fn chain(name: &str, devices: Vec<DeviceModel>, keys: Zone) -> RackChain {
    let mut chain = RackChain::new(name);
    chain.devices = devices;
    chain.keys = keys;
    chain
}

/// Give a chain of an instrument rack with a synth.
fn synth_chain(name: &str, changes: &[(&str, f32)], keys: Zone) -> RackChain {
    let mut chain = chain(name, Vec::new(), keys);
    chain.instrument = Some(ChainInstrument {
        kind: InstrumentKind::Synth,
        params: values(instrument_params(InstrumentKind::Synth), changes),
        plugin: None,
        id: None,
        sample: None,
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        patch_samples: Vec::new(),
        compare: None,
    });
    chain
}

/// The factory presets of the racks: their chains and macro mappings.
fn rack_presets() -> Vec<PluginPreset> {
    let low = Zone { low: 0, high: 59 };
    let high = Zone { low: 60, high: 127 };
    let named_rack = |kind: &str,
                      name: &str,
                      chains: Vec<RackChain>,
                      maps: Vec<MacroMap>,
                      macro_names: &[&str]| {
        let rack_params = sounder_engine::device_params(DeviceKind::AudioRack);
        PluginPreset {
            plugin_id: presets::builtin_id(kind),
            name: name.to_owned(),
            state: Some(state(rack_params, &[])),
            rack: Some(RackModel {
                chains,
                maps,
                macro_names: macro_names.iter().map(|n| (*n).to_owned()).collect(),
            }),
            tags: Vec::new(),
        }
    };
    let rack = |kind: &str, name: &str, chains: Vec<RackChain>, maps: Vec<MacroMap>| {
        named_rack(kind, name, chains, maps, &[])
    };
    let map = |index, target, min, max| MacroMap {
        index,
        target,
        min,
        max,
    };
    let audio = DeviceKind::AudioRack.label();
    let midi = DeviceKind::MidiRack.label();
    let instrument = InstrumentKind::Rack.label();
    let synth = |name| {
        sounder_engine::instrument_params(InstrumentKind::Synth)
            .iter()
            .position(|i: &ParamInfo| i.name == name)
            .unwrap()
    };
    vec![
        rack(audio, "Init", Vec::new(), Vec::new()),
        rack(
            audio,
            "Parallel compression",
            vec![
                chain("Dry", Vec::new(), Zone::FULL),
                chain(
                    "Squash",
                    vec![device(
                        1,
                        DeviceKind::Compressor,
                        &[("Threshold", -36.0), ("Ratio", 10.0), ("Makeup", 12.0)],
                    )],
                    Zone::FULL,
                ),
            ],
            vec![map(0, MacroTarget::Device(DeviceId(1), 0), -12.0, -48.0)],
        ),
        rack(
            audio,
            "Wide echoes",
            vec![
                chain(
                    "Left 1/8",
                    vec![
                        device(1, DeviceKind::Delay, &[("Sync", 2.0), ("Mix", 1.0)]),
                        device(2, DeviceKind::Utility, &[("Pan", -0.8)]),
                    ],
                    Zone::FULL,
                ),
                chain(
                    "Right 1/4",
                    vec![
                        device(3, DeviceKind::Delay, &[("Sync", 3.0), ("Mix", 1.0)]),
                        device(4, DeviceKind::Utility, &[("Pan", 0.8)]),
                    ],
                    Zone::FULL,
                ),
            ],
            vec![
                map(0, MacroTarget::Device(DeviceId(1), 2), 0.0, 0.8),
                map(0, MacroTarget::Device(DeviceId(3), 2), 0.0, 0.8),
            ],
        ),
        named_rack(
            audio,
            "Mastering chain",
            vec![chain(
                "Master",
                vec![
                    device(1, DeviceKind::Eq, &[]),
                    device(
                        2,
                        DeviceKind::Glue,
                        &[("Threshold", -14.0), ("Makeup", 2.0)],
                    ),
                    device(
                        3,
                        DeviceKind::Multiband,
                        &[
                            ("Low threshold", -18.0),
                            ("Low ratio", 1.5),
                            ("Mid threshold", -18.0),
                            ("Mid ratio", 1.5),
                            ("High threshold", -18.0),
                            ("High ratio", 1.5),
                        ],
                    ),
                    device(
                        4,
                        DeviceKind::Limiter,
                        &[("Ceiling", -1.0), ("True peak", 1.0)],
                    ),
                    device(5, DeviceKind::Loudness, &[("Target", -14.0)]),
                ],
                Zone::FULL,
            )],
            vec![
                map(
                    0,
                    MacroTarget::Device(DeviceId(4), limiter::GAIN),
                    0.0,
                    12.0,
                ),
                map(
                    1,
                    MacroTarget::Device(DeviceId(2), glue::THRESHOLD),
                    -10.0,
                    -30.0,
                ),
                map(
                    2,
                    MacroTarget::Device(DeviceId(1), eq::POINT[3].gain),
                    -4.0,
                    4.0,
                ),
            ],
            &["Loudness", "Glue", "Air"],
        ),
        // A MIDI rack without a chain drops the notes: the instrument would be silent.
        rack(
            midi,
            "Init",
            vec![chain("Chain 1", Vec::new(), Zone::FULL)],
            Vec::new(),
        ),
        rack(
            midi,
            "Chords on top",
            vec![
                chain("Low keys", Vec::new(), low),
                chain("High keys", vec![device(1, DeviceKind::Chord, &[])], high),
            ],
            Vec::new(),
        ),
        rack(
            instrument,
            "Init",
            vec![synth_chain("Synth", &[], Zone::FULL)],
            Vec::new(),
        ),
        rack(
            instrument,
            "Layered pad",
            vec![
                synth_chain(
                    "Saw pad",
                    &[
                        ("Detune", 14.0),
                        ("Cutoff", 900.0),
                        ("Attack", 0.6),
                        ("Release", 1.5),
                    ],
                    Zone::FULL,
                ),
                synth_chain(
                    "Sine body",
                    &[
                        ("Wave", 3.0),
                        ("Attack", 0.3),
                        ("Release", 1.2),
                        ("Volume", -12.0),
                    ],
                    Zone::FULL,
                ),
            ],
            vec![map(
                0,
                MacroTarget::ChainInstrument(0, synth("Cutoff")),
                300.0,
                6_000.0,
            )],
        ),
        rack(
            instrument,
            "Bass and lead split",
            vec![
                synth_chain(
                    "Bass",
                    &[("Wave", 2.0), ("Cutoff", 600.0), ("Decay", 0.3)],
                    low,
                ),
                synth_chain(
                    "Lead",
                    &[("Wave", 1.0), ("Cutoff", 3_000.0), ("Resonance", 0.3)],
                    high,
                ),
            ],
            vec![
                map(
                    0,
                    MacroTarget::ChainInstrument(0, synth("Cutoff")),
                    200.0,
                    2_000.0,
                ),
                map(
                    0,
                    MacroTarget::ChainInstrument(1, synth("Cutoff")),
                    800.0,
                    8_000.0,
                ),
            ],
        ),
    ]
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
    for kind in DeviceKind::ALL
        .into_iter()
        .chain(DeviceKind::MIDI_EFFECTS)
        .chain([DeviceKind::AudioRack, DeviceKind::MidiRack])
    {
        assert!(ids.contains(&presets::builtin_id(kind.label())), "{kind:?}");
    }
    let synth2 = (
        presets::builtin_id(InstrumentKind::Synth2.label()),
        instrument_params(InstrumentKind::Synth2),
        synth2::PRESETS
            .iter()
            .map(|(name, _, changes)| (*name, *changes))
            .collect::<Vec<Preset>>(),
    );
    let mut all_tables: Vec<_> = tables()
        .into_iter()
        .map(|(id, params, list)| (id, params, list.to_vec()))
        .collect();
    all_tables.push(synth2);
    for (id, params, presets) in all_tables {
        for (name, changes) in presets {
            let text = state(
                params,
                &changes
                    .iter()
                    .map(|(n, v)| ((*n).to_owned(), *v))
                    .collect::<Vec<_>>(),
            );
            let values = presets::decode_values(params, &text).unwrap();
            for (param, value) in changes {
                let index = params.iter().position(|i| i.name == *param).unwrap();
                assert_eq!(
                    values[index], *value,
                    "{id} {name} {param}: value out of range"
                );
            }
        }
    }
}

/// Each preset of the reverb gives a finite signal for a noise at -6 dB, and
/// the older ones stay on the old sound. The new ones stay under +6 dB.
#[test]
fn the_reverb_presets_keep_the_level() {
    use sounder_dsp::Device;
    use sounder_dsp::effects::reverb::{FREEZE, PARAMS, TYPE};
    for (n, (name, changes)) in REVERB.iter().enumerate() {
        let mut values: Vec<f32> = PARAMS.iter().map(|info| info.default).collect();
        for (param, value) in *changes {
            let index = PARAMS.iter().position(|info| info.name == *param);
            values[index.unwrap()] = *value;
        }
        assert_eq!(values[TYPE] == 0.0, n < 5, "{name}");
        // A frozen empty tank is silent.
        assert_eq!(values[FREEZE], 0.0, "{name}");
        let mut device = sounder_dsp::Reverb::new(48_000.0, &values);
        let (mut peak, mut seed) = (0.0_f32, 1_u32);
        for _ in 0..96_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let x = 0.5 * (seed as f32 / u32::MAX as f32 * 2.0 - 1.0);
            let (left, right) = device.process(x, x);
            assert!(left.is_finite() && right.is_finite(), "{name}");
            peak = peak.max(left.abs()).max(right.abs());
        }
        assert!(peak > 0.02 && (n < 5 || peak < 2.0), "{name}: {peak}");
    }
}

/// Each preset of the convolution reverb gives a finite wet signal under +6 dB
/// for a noise at -6 dB. The older ones have no new value.
#[test]
fn the_convolution_presets_keep_the_level() {
    use sounder_dsp::Device;
    use sounder_dsp::effects::convolution::{DRY, PARAMS, START};
    for (n, (name, changes)) in CONVOLUTION.iter().enumerate() {
        let mut values: Vec<f32> = PARAMS.iter().map(|info| info.default).collect();
        for (param, value) in *changes {
            let index = PARAMS.iter().position(|info| info.name == *param);
            values[index.unwrap()] = *value;
        }
        let is_new = (START..PARAMS.len()).any(|i| values[i] != PARAMS[i].default);
        assert_eq!(n >= 5, is_new, "{name}");
        values[DRY] = 0.0;
        let mut device = sounder_dsp::Convolution::new(48_000.0, &values, None);
        let (mut peak, mut seed) = (0.0_f32, 1_u32);
        for _ in 0..240_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let x = 0.5 * (seed as f32 / u32::MAX as f32 * 2.0 - 1.0);
            let (left, right) = device.process(x, x);
            assert!(left.is_finite() && right.is_finite(), "{name}");
            peak = peak.max(left.abs()).max(right.abs());
        }
        assert!(peak > 0.02 && peak < 2.0, "{name}: {peak}");
    }
}

/// Each new preset of the delay stays finite and under +6 dB for a noise at
/// -6 dB. The older ones have no new value, and none starts with a frozen loop.
#[test]
fn the_delay_presets_keep_the_level() {
    use sounder_dsp::Device;
    use sounder_dsp::effects::echo::{FREEZE, OLD_PARAMS, PARAMS};
    for (n, (name, changes)) in DELAY.iter().enumerate() {
        let mut values: Vec<f32> = PARAMS.iter().map(|info| info.default).collect();
        for (param, value) in *changes {
            let index = PARAMS.iter().position(|info| info.name == *param);
            values[index.unwrap()] = *value;
        }
        let is_new = (OLD_PARAMS.len()..PARAMS.len()).any(|i| values[i] != PARAMS[i].default);
        assert!(n >= 5 || !is_new, "{name}");
        assert_eq!(values[FREEZE], 0.0, "{name}");
        let mut device = sounder_dsp::Echo::new(48_000.0, &values);
        let (mut peak, mut seed) = (0.0_f32, 1_u32);
        for _ in 0..240_000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let x = 0.5 * (seed as f32 / u32::MAX as f32 * 2.0 - 1.0);
            let (left, right) = device.process(x, x);
            assert!(left.is_finite() && right.is_finite(), "{name}");
            peak = peak.max(left.abs()).max(right.abs());
        }
        assert!(peak > 0.02 && peak < 2.0, "{name}: {peak}");
    }
}

/// Each preset of the distortion gives a finite signal under +6 dB for a loud
/// sound (-6 dB) of a low and a high tone.
#[test]
fn the_distortion_presets_keep_the_level() {
    use sounder_dsp::Device;
    use sounder_dsp::effects::distortion::PARAMS;
    for (name, changes) in DISTORTION {
        let mut values: Vec<f32> = PARAMS.iter().map(|info| info.default).collect();
        for (param, value) in *changes {
            let index = PARAMS.iter().position(|info| info.name == *param);
            values[index.unwrap()] = *value;
        }
        let mut device = sounder_dsp::Distortion::new(48_000.0, &values);
        let mut peak = 0.0_f32;
        for n in 0..48_000 {
            let phase = std::f32::consts::TAU * n as f32 / 48_000.0;
            let x = 0.25 * ((phase * 60.0).sin() + (phase * 3_100.0).sin());
            let (left, right) = device.process(x, x);
            assert!(left.is_finite() && right.is_finite(), "{name}");
            peak = peak.max(left.abs()).max(right.abs());
        }
        assert!(peak > 0.05 && peak < 2.0, "{name}: {peak}");
    }
}

/// Each new preset of the modulators uses a value of phase 180, and its output moves in its range.
/// Each new preset of a MIDI effect uses a new value and changes a chord, and the old presets use
/// none.
#[test]
fn the_midi_effect_presets_use_the_new_values() {
    use sounder_engine::midi_effect_params;
    use sounder_model::DeviceKind;
    for (kind, list, old_presets, old_values) in [
        (DeviceKind::Arpeggiator, ARP, 7, 6),
        (DeviceKind::Chord, CHORD, 5, 3),
        (DeviceKind::Scale, SCALE, 4, 2),
        (DeviceKind::NoteLength, LENGTH, 3, 2),
        (DeviceKind::Velocity, VELOCITY, 4, 3),
        (DeviceKind::Random, RANDOM, 3, 3),
    ] {
        let infos = midi_effect_params(kind).unwrap();
        assert!((2..=3).contains(&(list.len() - old_presets)), "{kind:?}");
        for (n, (name, changes)) in list.iter().enumerate() {
            let mut is_new = false;
            for (param, value) in *changes {
                let index = infos.iter().position(|info| info.name == *param);
                let index = index.unwrap_or_else(|| panic!("{name}: {param}"));
                let info = &infos[index];
                assert_eq!(info.clamp(*value), *value, "{name}: {param}");
                assert!(
                    n < old_presets || *value != info.default,
                    "{name}: {param} is the default"
                );
                is_new |= index >= old_values;
            }
            assert_eq!(is_new, n >= old_presets, "{name}");
        }
    }
}

#[test]
fn the_modulator_presets_move_in_their_range() {
    use sounder_dsp::Device;
    use sounder_dsp::modulator::{follower, lfo, random, steps};
    let check = |list: &[Preset],
                 infos: &[sounder_dsp::ParamInfo],
                 (old_presets, old_values): (usize, usize),
                 make: &dyn Fn(&[f32]) -> Box<dyn Device>| {
        assert_eq!(list.len(), old_presets + 3);
        for (n, (name, changes)) in list.iter().enumerate() {
            let mut values: Vec<f32> = infos.iter().map(|info| info.default).collect();
            for (param, value) in *changes {
                let index = infos.iter().position(|info| info.name == *param);
                values[index.unwrap()] = *value;
            }
            let is_new = (old_values..infos.len()).any(|i| values[i] != infos[i].default);
            assert_eq!(n >= old_presets, is_new, "{name}");
            let mut device = make(&values);
            let (mut low, mut high) = (1.0_f32, -1.0_f32);
            // Ten seconds of a hit and a note in each half second.
            for part in 0..15_000 {
                let is_hit = part % 750 < 75;
                if part % 750 == 0 {
                    device.note_start(0);
                }
                let mut frames = [(0.0, 0.0); 32];
                for (frame, x) in frames.iter_mut().enumerate() {
                    let time = (part * 32 + frame) as f32 / 48_000.0;
                    let tone = |hz: f32| (std::f32::consts::TAU * hz * time).sin();
                    let hit = if is_hit {
                        tone(60.0) + tone(9_000.0)
                    } else {
                        0.0
                    };
                    *x = (0.45 * hit, 0.45 * hit);
                }
                device.process_frames(&mut frames);
                let output = device.modulation().unwrap();
                (low, high) = (low.min(output), high.max(output));
            }
            assert!(
                low >= -1.0 && high <= 1.0 && high - low > 0.1,
                "{name}: {low} {high}"
            );
        }
    };
    check(LFO_MODULATOR, &lfo::PARAMS, (4, 5), &|values| {
        Box::new(sounder_dsp::LfoModulator::new(48_000.0, values))
    });
    check(FOLLOWER, &follower::PARAMS, (3, 3), &|values| {
        Box::new(sounder_dsp::EnvelopeFollower::new(48_000.0, values))
    });
    check(
        STEP_MODULATOR,
        &steps::PARAMS,
        (3, steps::SWING),
        &|values| Box::new(sounder_dsp::StepModulator::new(48_000.0, values)),
    );
    check(RANDOM_MODULATOR, &random::PARAMS, (3, 3), &|values| {
        Box::new(sounder_dsp::RandomModulator::new(48_000.0, values))
    });
}

/// Each preset of the devices with new values gives a finite sound under +6 dB for a noise at
/// -6 dB. The older ones have no value of the phases 169 to 175.
#[test]
fn the_dynamics_and_drive_presets_keep_the_level() {
    use sounder_dsp::Device;
    use sounder_dsp::effects::{
        auto_filter, auto_pan, beat_repeat, compressor, ensemble, filter, filter_delay, gate, glue,
        grain_delay, multiband, phaser, redux, saturator, time_shaper,
    };
    let check = |list: &[Preset],
                 infos: &[sounder_dsp::ParamInfo],
                 (old_presets, old_values): (usize, usize),
                 make: &dyn Fn(&[f32]) -> Box<dyn Device>| {
        for (n, (name, changes)) in list.iter().enumerate() {
            let mut values: Vec<f32> = infos.iter().map(|info| info.default).collect();
            for (param, value) in *changes {
                let index = infos.iter().position(|info| info.name == *param);
                values[index.unwrap()] = *value;
            }
            // The combs and the vowel of the filters are steps after the old ones.
            let has_new_type = infos[0].name == "Type" && values[0] > 3.0;
            let is_new =
                has_new_type || (old_values..infos.len()).any(|i| values[i] != infos[i].default);
            assert_eq!(n >= old_presets, is_new, "{name}");
            let mut device = make(&values);
            let (mut peak, mut seed) = (0.0_f32, 1_u32);
            for _ in 0..240_000 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let x = 0.5 * (seed as f32 / u32::MAX as f32 * 2.0 - 1.0);
                let (left, right) = device.process(x, x);
                assert!(left.is_finite() && right.is_finite(), "{name}");
                peak = peak.max(left.abs()).max(right.abs());
            }
            assert!(peak > 0.02 && peak < 2.0, "{name}: {peak}");
        }
    };
    // These two work only while the song plays.
    let playing = |mut device: Box<dyn Device>| {
        device.set_transport(&sounder_dsp::TransportInfo {
            playing: true,
            beats: -0.1,
            beats_per_frame: 2.0 / 48_000.0,
            ..Default::default()
        });
        device
    };
    check(BEAT_REPEAT, &beat_repeat::PARAMS, (4, 9), &|values| {
        playing(Box::new(sounder_dsp::BeatRepeat::new(48_000.0, values)))
    });
    check(TIME_SHAPER, &time_shaper::PARAMS, (10, 40), &|values| {
        playing(Box::new(sounder_dsp::TimeShaper::new(48_000.0, values)))
    });
    check(COMPRESSOR, &compressor::PARAMS, (6, 8), &|values| {
        Box::new(sounder_dsp::Compressor::new(48_000.0, values))
    });
    check(GLUE, &glue::PARAMS, (4, 8), &|values| {
        Box::new(sounder_dsp::Glue::new(48_000.0, values))
    });
    check(MULTIBAND, &multiband::PARAMS, (4, 14), &|values| {
        Box::new(sounder_dsp::Multiband::new(48_000.0, values))
    });
    check(GATE, &gate::PARAMS, (3, 6), &|values| {
        Box::new(sounder_dsp::Gate::new(48_000.0, values))
    });
    check(SATURATOR, &saturator::PARAMS, (4, 4), &|values| {
        Box::new(sounder_dsp::Saturator::new(48_000.0, values))
    });
    check(REDUX, &redux::PARAMS, (4, 4), &|values| {
        Box::new(sounder_dsp::Redux::new(48_000.0, values))
    });
    check(FILTER, &filter::PARAMS, (5, 4), &|values| {
        Box::new(sounder_dsp::FilterEffect::new(48_000.0, values))
    });
    check(AUTO_FILTER, &auto_filter::PARAMS, (4, 12), &|values| {
        Box::new(sounder_dsp::AutoFilter::new(48_000.0, values))
    });
    check(AUTO_PAN, &auto_pan::PARAMS, (4, 6), &|values| {
        Box::new(sounder_dsp::AutoPan::new(48_000.0, values))
    });
    check(CHORUS, &ensemble::PARAMS, (4, 7), &|values| {
        Box::new(sounder_dsp::Ensemble::new(48_000.0, values))
    });
    check(PHASER, &phaser::PARAMS, (4, 9), &|values| {
        Box::new(sounder_dsp::Phaser::new(48_000.0, values))
    });
    check(GRAIN_DELAY, &grain_delay::PARAMS, (4, 7), &|values| {
        Box::new(sounder_dsp::GrainDelay::new(48_000.0, values))
    });
    check(FILTER_DELAY, &filter_delay::PARAMS, (3, 19), &|values| {
        Box::new(sounder_dsp::FilterDelay::new(48_000.0, values))
    });
}

/// Each preset of the vocoder but "Init" makes a sound for a tone of a voice without a side-chain
/// source: a preset that is silent until a person chooses a track looks broken.
#[test]
fn the_vocoder_presets_need_no_side_chain() {
    use sounder_dsp::Device;
    use sounder_dsp::effects::vocoder::PARAMS;
    for (name, changes) in VOCODER.iter().filter(|(name, _)| *name != "Init") {
        let mut values: Vec<f32> = PARAMS.iter().map(|info| info.default).collect();
        for (param, value) in *changes {
            let index = PARAMS.iter().position(|info| info.name == *param);
            values[index.unwrap()] = *value;
        }
        let mut device = sounder_dsp::Vocoder::new(48_000.0, &values);
        let mut peak = 0.0_f32;
        for n in 0..96_000 {
            // A saw at 150 Hz has the harmonics of a voice.
            let x = 0.5 * ((n as f32 * 150.0 / 48_000.0).fract() * 2.0 - 1.0);
            let (left, right) = device.process(x, x);
            assert!(left.is_finite() && right.is_finite(), "{name}");
            peak = peak.max(left.abs()).max(right.abs());
        }
        assert!(peak > 0.05 && peak < 2.0, "{name}: {peak}");
    }
}

/// Give the name and the values of some presets of the synth version 2 for the tests of "Mutate".
pub fn synth2_starts() -> Vec<(&'static str, Vec<f32>)> {
    let infos = instrument_params(InstrumentKind::Synth2);
    let presets = synth2::PRESETS.iter().step_by(4);
    presets
        .map(|(name, _, changes)| (*name, values(infos, changes)))
        .collect()
}
