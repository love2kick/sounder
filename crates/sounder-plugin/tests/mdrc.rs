//! Tests of the synth plugin MDRC through the CLAP host.

use std::path::{Path, PathBuf};

#[cfg(debug_assertions)]
use assert_no_alloc::AllocDisabler;
use assert_no_alloc::assert_no_alloc;
use clack_host::prelude::PluginEntry;
use sounder_core::midi::ControlKind;
use sounder_engine::PluginProvider;
use sounder_mdrc::{
    ID, Mdrc, PARAMS, PRESETS, decode_frame_tables, index, preset_state, replace_frame_tables,
};
use sounder_model::{InstrumentKind, InstrumentModel, TrackId};
use sounder_modkit::{ModPatch, Route, Source};
use sounder_plugin::{Catalog, Owner, PluginHost, catalog};
use sounder_synths::SynthEntry;
use sounder_synths::kit::{decode_kit, replace_kit};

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
    let state = preset_state(&PRESETS[1]);
    host.load_preset_state(owner, state.as_bytes())
        .expect("the state loads");
    peak(&mut synth, 4_800);
    let saved = host.live_state(owner).expect("a state");
    assert_eq!(String::from_utf8_lossy(&saved), state);
}

/// Each factory preset plays in the plugin, and the plugin saves its values, tables and routes.
#[test]
fn all_presets_load_into_the_plugin() {
    let mut host = host();
    let model = instrument(&mut host);
    let owner = Owner::Instrument(TrackId(1));
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    // The first block sends the values of the model: a load before it would lose its values.
    peak(&mut synth, 480);
    for preset in &PRESETS {
        let state = preset_state(preset);
        host.load_preset_state(owner, state.as_bytes())
            .expect("the state loads");
        // The change of the voice mode ends all notes: it must come before the note.
        peak(&mut synth, 480);
        synth.note_on(60, 100);
        assert!(peak(&mut synth, 24_000) > 0.02, "{}", preset.name);
        synth.note_off(60);
        let saved = host.live_state(owner).expect("a state");
        let saved = String::from_utf8_lossy(&saved);
        assert!(
            state.lines().all(|line| saved.contains(line)),
            "{}",
            preset.name
        );
        assert_eq!(state.len(), saved.len(), "{}", preset.name);
    }
}

/// The state keeps the frame tables and the routes next to the values. A state without their lines
/// plays without them, also after a state that had them.
#[test]
fn the_state_keeps_the_frame_tables_and_the_routes() {
    let mut host = host();
    let model = instrument(&mut host);
    let owner = Owner::Instrument(TrackId(1));
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    let old = preset_state(&PRESETS[1]);
    assert!(!old.contains("frametables") && !old.contains("kit"));
    let line = "frametables 1 wave:o7,s1,l-,r-:- cutoff:s1,l0,r-:=900,-60*8\n";
    let tables = decode_frame_tables(line);
    let kit = ModPatch {
        routes: vec![Route::new(Source::Velocity, index::CUTOFF as u16, 0.3)],
        ..ModPatch::default()
    };
    let state = replace_kit(&replace_frame_tables(&old, &tables), &kit);
    // The first block sends the values of the model: a load before it would lose its values.
    peak(&mut synth, 480);
    host.load_preset_state(owner, state.as_bytes())
        .expect("the state loads");
    // The change of the voice mode ends all notes: it must come before the note.
    peak(&mut synth, 480);
    synth.note_on(45, 100);
    // The step without a wave: the tables play in the plugin.
    peak(&mut synth, 4_800);
    assert!(peak(&mut synth, 4_800) < 1e-3);
    let saved = host.live_state(owner).expect("a state");
    let saved = String::from_utf8_lossy(&saved);
    assert_eq!(decode_frame_tables(&saved), tables);
    assert_eq!(decode_kit(&saved).routes, kit.routes);

    host.load_preset_state(owner, old.as_bytes())
        .expect("the old state loads");
    // The note still sounds: only its table is gone.
    peak(&mut synth, 4_800);
    assert!(peak(&mut synth, 4_800) > 0.02);
    let saved = host.live_state(owner).expect("a state");
    assert_eq!(String::from_utf8_lossy(&saved), old);

    // A wrong line is no error: the synth plays without the table.
    let wrong = format!("{old}frametables 1 wave:o7,s1,l-,r-:-,Q\n");
    host.load_preset_state(owner, wrong.as_bytes())
        .expect("a state with a wrong table loads");
    assert!(peak(&mut synth, 4_800) > 0.02);
}
