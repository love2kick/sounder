//! Tests of a synth plugin of the Sounder synth base (Sketch) through the CLAP host.

use std::path::{Path, PathBuf};

#[cfg(debug_assertions)]
use assert_no_alloc::AllocDisabler;
use assert_no_alloc::assert_no_alloc;
use clack_host::prelude::PluginEntry;
use sounder_core::midi::ControlKind;
use sounder_dsp::Instrument;
use sounder_engine::PluginProvider;
use sounder_model::{InstrumentKind, InstrumentModel, TrackId};
use sounder_plugin::{Catalog, Owner, PluginHost, catalog};
use sounder_sketch::{ID, PARAMS, Sketch};
use sounder_synths::SynthEntry;
use sounder_synths::params::STATE_HEADER;

const RATE: u32 = 48_000;

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

fn host() -> PluginHost {
    let path = PathBuf::from("/sounder-tests/sketch.clap");
    let entry = PluginEntry::load_from_clack::<SynthEntry<Sketch>>(c"/sounder-tests/sketch.clap")
        .expect("the Sketch entry loads");
    let plugins = catalog::describe_entry(&entry, &path).expect("the entry has a plugin");
    let mut host = PluginHost::new(Catalog::from_plugins(plugins));
    host.insert_entry(Path::new(&path), entry);
    host
}

fn instrument(host: &mut PluginHost) -> InstrumentModel {
    let (plugin, params) = host.describe(ID).expect("Sketch describes itself");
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

/// Give the peak of the next `frames` frames.
fn peak(synth: &mut Box<dyn Instrument>, frames: usize) -> f32 {
    (0..frames).fold(0.0, |peak: f32, _| peak.max(synth.next_frame().0.abs()))
}

#[test]
fn catalog_and_description_of_sketch() {
    let mut host = host();
    let info = host
        .catalog()
        .find(ID)
        .expect("Sketch is in the catalog")
        .clone();
    assert!(info.is_instrument());
    assert_eq!(info.name, "Sketch");
    let model = instrument(&mut host);
    let plugin = model.plugin.as_ref().expect("a plugin reference");
    assert_eq!(plugin.params.len(), PARAMS.len());
    assert_eq!(model.params[1], 2_500.0);
    assert_eq!(
        plugin.params[0].steps,
        ["Saw", "Square", "Triangle", "Sine"]
    );
    assert!(plugin.params[1].steps.is_empty());
    let state = String::from_utf8(plugin.state.clone().unwrap_or_default()).unwrap_or_default();
    assert!(state.starts_with(STATE_HEADER), "{state}");
}

#[test]
fn sketch_plays_and_sustain_pedal_holds_the_note() {
    let mut host = host();
    let model = instrument(&mut host);
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    synth.note_on(60, 100);
    assert!(peak(&mut synth, 4_800) > 0.05);
    synth.control(ControlKind::Cc(64), 127);
    synth.note_off(60);
    // The default release is 0.3 s: after 1 s the note is gone without the pedal.
    assert!(peak(&mut synth, 48_000) > 0.05, "the pedal holds the note");
    synth.control(ControlKind::Cc(64), 0);
    peak(&mut synth, 48_000);
    assert!(
        peak(&mut synth, 4_800) < 1e-4,
        "the pedal release ends the note"
    );
}

#[test]
fn parameter_change_reaches_sketch() {
    let mut host = host();
    let model = instrument(&mut host);
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    synth.note_on(60, 100);
    let loud = peak(&mut synth, 9_600);
    synth.set_param(sounder_sketch::index::VOLUME, -40.0);
    peak(&mut synth, 4_800);
    let quiet = peak(&mut synth, 9_600);
    assert!(quiet < loud * 0.05, "{loud} {quiet}");
}

#[test]
fn sketch_does_not_allocate_in_the_audio_thread() {
    let mut host = host();
    let model = instrument(&mut host);
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    let transport = sounder_dsp::TransportInfo {
        playing: true,
        beats_per_frame: 2.0 / f64::from(RATE),
        ..sounder_dsp::TransportInfo::default()
    };
    assert_no_alloc(|| {
        for frame in 0..RATE as usize {
            if frame % 256 == 0 {
                synth.set_transport(&transport.advanced(frame as u32));
            }
            if frame % 701 == 0 {
                synth.note_on((48 + frame % 24) as u8, 100);
                synth.set_param(sounder_sketch::index::CUTOFF, (200 + frame % 5_000) as f32);
                synth.control(ControlKind::PitchBend, (frame % 16_384) as u16);
            }
            if frame % 997 == 0 {
                synth.note_off((48 + frame % 24) as u8);
                synth.control(ControlKind::Cc(64), (frame % 128) as u16);
            }
            synth.next_frame();
        }
        synth.release_all();
    });
}

#[test]
fn preset_state_loads_into_the_running_plugin() {
    let mut host = host();
    let model = instrument(&mut host);
    let _synth = host.instrument(TrackId(1), &model, RATE);
    let owner = Owner::Instrument(TrackId(1));
    let (_, bass) = sounder_sketch::PRESETS[2];
    let values = host
        .load_preset_state(owner, sounder_sketch::preset_state(bass).as_bytes())
        .expect("the preset loads");
    assert_eq!(values[sounder_sketch::index::CUTOFF], 300.0);
    let state = String::from_utf8(host.live_state(owner).unwrap_or_default()).unwrap_or_default();
    assert!(state.lines().any(|line| line == "2 300"), "{state}");
    assert!(
        host.load_preset_state(Owner::Instrument(TrackId(9)), b"")
            .is_err()
    );
}
