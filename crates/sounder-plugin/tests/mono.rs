//! Tests of the synth plugin Mono through the CLAP host.

use std::path::{Path, PathBuf};

#[cfg(debug_assertions)]
use assert_no_alloc::AllocDisabler;
use assert_no_alloc::assert_no_alloc;
use clack_host::prelude::PluginEntry;
use sounder_core::midi::ControlKind;
use sounder_dsp::TransportInfo;
use sounder_engine::PluginProvider;
use sounder_model::{InstrumentKind, InstrumentModel, TrackId};
use sounder_mono::{ID, Mono, PARAMS, index};
use sounder_plugin::{Catalog, PluginHost, catalog};
use sounder_synths::SynthEntry;

const RATE: u32 = 48_000;

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

fn host() -> PluginHost {
    let path = PathBuf::from("/sounder-tests/mono.clap");
    let entry = PluginEntry::load_from_clack::<SynthEntry<Mono>>(c"/sounder-tests/mono.clap")
        .expect("the Mono entry loads");
    let plugins = catalog::describe_entry(&entry, &path).expect("the entry has a plugin");
    let mut host = PluginHost::new(Catalog::from_plugins(plugins));
    host.insert_entry(Path::new(&path), entry);
    host
}

fn instrument(host: &mut PluginHost) -> InstrumentModel {
    let (plugin, params) = host.describe(ID).expect("Mono describes itself");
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

#[test]
fn mono_is_an_instrument_with_all_parameters() {
    let mut host = host();
    let info = host
        .catalog()
        .find(ID)
        .expect("Mono is in the catalog")
        .clone();
    assert!(info.is_instrument());
    assert_eq!(info.name, "Mono");
    let model = instrument(&mut host);
    let plugin = model.plugin.as_ref().expect("a plugin reference");
    assert_eq!(plugin.params.len(), PARAMS.len());
    assert_eq!(plugin.params[index::FILTER_MODE].steps[3], "Notch");
}

#[test]
fn host_reads_units_and_sections_of_the_parameters() {
    let mut host = host();
    let model = instrument(&mut host);
    let params = &model.plugin.as_ref().expect("a plugin reference").params;
    let cutoff = &params[index::CUTOFF];
    assert_eq!(
        (cutoff.unit.as_str(), cutoff.module.as_str()),
        ("Hz", "Filter")
    );
    let volume = &params[index::VOLUME];
    assert_eq!(
        (volume.unit.as_str(), volume.module.as_str()),
        ("dB", "Output")
    );
    assert_eq!(params[index::SAW].unit, "%", "a level is an amount");
    assert_eq!(
        params[index::FILTER_MODE].unit,
        "",
        "a stepped parameter has no unit"
    );
    let infos = sounder_engine::plugin_params(model.plugin.as_ref().unwrap());
    assert!(infos[index::CUTOFF].log);
    assert_eq!(infos[index::SAW].format(0.7), "70 %");
    assert_eq!(infos[index::CUTOFF].group, "Filter");
}

#[test]
fn mono_plays_the_arpeggiator_on_the_host_transport_without_allocation() {
    let mut host = host();
    let model = instrument(&mut host);
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    synth.set_param(index::ARP_MODE, 1.0);
    let transport = TransportInfo {
        playing: true,
        beats_per_frame: 2.0 / f64::from(RATE),
        ..TransportInfo::default()
    };
    let mut peak: f32 = 0.0;
    assert_no_alloc(|| {
        synth.note_on(48, 100);
        synth.note_on(55, 100);
        for frame in 0..RATE as usize {
            if frame % 256 == 0 {
                synth.set_transport(&transport.advanced(frame as u32));
            }
            if frame % 3_001 == 0 {
                synth.set_param(index::CUTOFF, (300 + frame % 4_000) as f32);
                synth.control(ControlKind::PitchBend, (frame % 16_384) as u16);
            }
            peak = peak.max(synth.next_frame().0.abs());
        }
        synth.release_all();
    });
    assert!(peak > 0.05 && peak < 1.0, "{peak}");
}

#[test]
fn the_sequencer_and_filter_2_play_from_the_state_without_allocation() {
    use sounder_plugin::Owner;
    let mut host = host();
    let model = instrument(&mut host);
    let owner = Owner::Instrument(TrackId(1));
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    let preset = sounder_mono::kit_presets()
        .into_iter()
        .find(|p| p.name == "Seq Acid Line")
        .expect("a sequencer preset");
    let state =
        sounder_synths::kit::replace_kit(&sounder_mono::preset_state(&preset.changes), &preset.kit);
    host.load_preset_state(owner, state.as_bytes())
        .expect("the state loads");
    let transport = TransportInfo {
        playing: true,
        beats_per_frame: 2.0 / f64::from(RATE),
        ..TransportInfo::default()
    };
    let mut peak: f32 = 0.0;
    assert_no_alloc(|| {
        synth.note_on(45, 100);
        for frame in 0..RATE as usize {
            if frame % 256 == 0 {
                synth.set_transport(&transport.advanced(frame as u32));
            }
            if frame == 12_000 {
                synth.set_param(index::FILTER2_TYPE, 11.0);
                synth.set_param(index::FILTER_ROUTING, 1.0);
            }
            peak = peak.max(synth.next_frame().0.abs());
        }
        synth.release_all();
    });
    assert!(peak > 0.05 && peak < 1.0, "{peak}");
    // The state keeps the note lane.
    let saved = host.live_state(owner).expect("a state");
    let kit = sounder_synths::kit::decode_kit(&String::from_utf8_lossy(&saved));
    assert_eq!(kit.lanes, preset.kit.lanes);
}
