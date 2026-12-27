//! Tests of the synth plugin FM6 through the CLAP host.

use std::path::{Path, PathBuf};

#[cfg(debug_assertions)]
use assert_no_alloc::AllocDisabler;
use assert_no_alloc::assert_no_alloc;
use clack_host::prelude::PluginEntry;
use sounder_core::midi::ControlKind;
use sounder_dsp::{Instrument, TransportInfo};
use sounder_engine::PluginProvider;
use sounder_fm6::patches::PATCHES;
use sounder_fm6::{Fm6, ID, PARAMS, index, patch_state, state_voice, voice_values};
use sounder_model::{InstrumentKind, InstrumentModel, TrackId};
use sounder_plugin::{Catalog, Owner, PluginHost, catalog};
use sounder_synths::SynthEntry;

const RATE: u32 = 48_000;

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

fn host() -> PluginHost {
    let path = PathBuf::from("/sounder-tests/fm6.clap");
    let entry = PluginEntry::load_from_clack::<SynthEntry<Fm6>>(c"/sounder-tests/fm6.clap")
        .expect("the FM6 entry loads");
    let plugins = catalog::describe_entry(&entry, &path).expect("the entry has a plugin");
    let mut host = PluginHost::new(Catalog::from_plugins(plugins));
    host.insert_entry(Path::new(&path), entry);
    host
}

fn instrument(host: &mut PluginHost) -> InstrumentModel {
    let (plugin, params) = host.describe(ID).expect("FM6 describes itself");
    InstrumentModel {
        kind: InstrumentKind::Plugin,
        params,
        samples: Vec::new(),
        plugin: Some(plugin),
        rack: None,
        pad_chains: Vec::new(),
        zones: Vec::new(),
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        compare: None,
    }
}

/// Play `frames` frames. Give the peak of the left side.
fn play(synth: &mut Box<dyn Instrument>, frames: usize) -> f32 {
    synth.set_transport(&TransportInfo::default());
    (0..frames).fold(0.0, |peak: f32, _| peak.max(synth.next_frame().0.abs()))
}

#[test]
fn fm6_is_an_instrument_with_all_parameters() {
    let mut host = host();
    let info = host
        .catalog()
        .find(ID)
        .expect("FM6 is in the catalog")
        .clone();
    assert!(info.is_instrument());
    assert_eq!(info.name, "FM6");
    let model = instrument(&mut host);
    let plugin = model.plugin.as_ref().expect("a plugin reference");
    assert_eq!(plugin.params.len(), PARAMS.len());
    assert!(plugin.params[index::ALGORITHM].steps[4].starts_with("5:"));
}

#[test]
fn fm6_plays_patches_and_controllers_without_allocation() {
    let mut host = host();
    let model = instrument(&mut host);
    let owner = Owner::Instrument(TrackId(1));
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    host.load_preset_state(owner, patch_state(&PATCHES[0]).as_bytes())
        .expect("the patch loads");
    let mut peak = 0.0;
    assert_no_alloc(|| {
        for key in [48, 55, 60, 64] {
            synth.note_on(key, 100);
        }
        for block in 0..16 {
            synth.set_param(index::ALGORITHM, (block % 32) as f32);
            synth.control(ControlKind::PitchBend, (block * 1_000 % 16_384) as u16);
            peak = play(&mut synth, 3_000).max(peak);
        }
        synth.set_param(index::VOICE_MODE, 1.0);
        peak = play(&mut synth, 3_000).max(peak);
        synth.release_all();
    });
    assert!(peak > 0.02 && peak < 1.0, "{peak}");
}

#[test]
fn plugin_state_keeps_the_voice_and_its_name() {
    let mut host = host();
    let patch = &PATCHES[11];
    // A project keeps the state and the values: the new instance gets both.
    let mut model = instrument(&mut host);
    model.params = voice_values(&patch.voice())
        .into_iter()
        .map(|v| v as f32)
        .collect();
    if let Some(plugin) = model.plugin.as_mut() {
        plugin.state = Some(patch_state(patch).into_bytes());
    }
    let owner = Owner::Instrument(TrackId(1));
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    play(&mut synth, 512);
    let state = host.live_state(owner).expect("a state");
    let voice = state_voice(&String::from_utf8_lossy(&state)).expect("a synth state");
    assert_eq!(voice, patch.voice());
    assert_eq!(voice.name(), patch.name);
}

#[test]
fn the_matrix_table_waves_and_kit_routes_play_without_allocation() {
    use sounder_fm6::designs::{design_presets, design_state};

    let mut host = host();
    let model = instrument(&mut host);
    let owner = Owner::Instrument(TrackId(1));
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    for preset in design_presets() {
        host.load_preset_state(owner, design_state(&preset).as_bytes())
            .expect("the preset loads");
        let mut peak = 0.0;
        assert_no_alloc(|| {
            synth.set_param(index::WAVE1 + 1, 2.0);
            for key in [48, 55, 60, 64] {
                synth.note_on(key, 100);
            }
            peak = play(&mut synth, 24_000);
            synth.set_param(index::fm(8, 1), 0.5);
            synth.set_param(index::OUT1 + 7, 0.5);
            peak = play(&mut synth, 3_000).max(peak);
            synth.release_all();
            play(&mut synth, 48_000);
        });
        assert!(peak > 0.02 && peak < 2.0, "{}: {peak}", preset.name);
        let saved = host.live_state(owner).expect("a state");
        assert_eq!(
            sounder_synths::kit::decode_kit(&String::from_utf8_lossy(&saved)),
            preset.kit
        );
    }
}
