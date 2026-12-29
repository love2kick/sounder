//! Tests of the synth plugin MDRC through the CLAP host.

use std::path::{Path, PathBuf};

#[cfg(debug_assertions)]
use assert_no_alloc::AllocDisabler;
use assert_no_alloc::assert_no_alloc;
use clack_host::prelude::PluginEntry;
use sounder_core::midi::ControlKind;
use sounder_engine::PluginProvider;
use sounder_mdrc::{ID, Mdrc, PARAMS, PRESETS, index, preset_state};
use sounder_model::{InstrumentKind, InstrumentModel, TrackId};
use sounder_plugin::{Catalog, Owner, PluginHost, catalog};
use sounder_synths::SynthEntry;

const RATE: u32 = 48_000;

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

fn host() -> PluginHost {
    let path = PathBuf::from("/sounder-tests/mdrc.clap");
    let entry = PluginEntry::load_from_clack::<SynthEntry<Mdrc>>(c"/sounder-tests/mdrc.clap")
        .expect("the MDRC entry loads");
    let plugins = catalog::describe_entry(&entry, &path).expect("the entry has a plugin");
    let mut host = PluginHost::new(Catalog::from_plugins(plugins));
    host.insert_entry(Path::new(&path), entry);
    host
}

fn instrument(host: &mut PluginHost) -> InstrumentModel {
    let (plugin, params) = host.describe(ID).expect("MDRC describes itself");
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

/// Play `frames` frames without allocation and give the highest sample.
fn peak(synth: &mut Box<dyn sounder_dsp::Instrument>, frames: usize) -> f32 {
    assert_no_alloc(|| (0..frames).fold(0.0_f32, |peak, _| peak.max(synth.next_frame().0.abs())))
}

#[test]
fn mdrc_is_an_instrument_with_all_parameters() {
    let mut host = host();
    let info = host.catalog().find(ID).expect("MDRC is in the catalog");
    assert!(info.is_instrument());
    assert_eq!(info.name, "MDRC");
    let model = instrument(&mut host);
    let params = &model.plugin.as_ref().expect("a plugin reference").params;
    assert_eq!(params.len(), PARAMS.len());
    assert_eq!(params[index::VOICE_MODE].steps[1], "Three notes");
    assert_eq!(params[index::CUTOFF].module, "Filter");
}

#[test]
fn the_pedal_holds_the_notes_and_all_notes_off_ends_them() {
    let mut host = host();
    let model = instrument(&mut host);
    for mode in 0..4 {
        let mut synth = host.instrument(TrackId(1), &model, RATE);
        synth.set_param(index::VOICE_MODE, mode as f32);
        synth.note_on(60, 100);
        assert!(peak(&mut synth, 4_800) > 0.02, "mode {mode}");
        synth.control(ControlKind::Cc(64), 127);
        synth.note_off(60);
        assert!(peak(&mut synth, 48_000) > 0.02, "mode {mode}: the pedal");
        assert!(peak(&mut synth, 4_800) > 0.02, "mode {mode}: the pedal");
        synth.control(ControlKind::Cc(64), 0);
        peak(&mut synth, 48_000);
        assert_eq!(peak(&mut synth, 4_800), 0.0, "mode {mode}: the end");
        synth.note_on(60, 100);
        synth.note_on(64, 100);
        assert!(peak(&mut synth, 4_800) > 0.02, "mode {mode}");
        synth.release_all();
        peak(&mut synth, 48_000);
        assert_eq!(peak(&mut synth, 4_800), 0.0, "mode {mode}: all notes off");
    }
}

#[test]
fn a_preset_state_loads_into_a_running_instance() {
    let mut host = host();
    let model = instrument(&mut host);
    let owner = Owner::Instrument(TrackId(1));
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    synth.note_on(45, 100);
    peak(&mut synth, 4_800);
    let (_, _, changes) = PRESETS[1];
    let state = preset_state(changes);
    host.load_preset_state(owner, state.as_bytes())
        .expect("the state loads");
    peak(&mut synth, 4_800);
    let saved = host.live_state(owner).expect("a state");
    assert_eq!(String::from_utf8_lossy(&saved), state);
}
