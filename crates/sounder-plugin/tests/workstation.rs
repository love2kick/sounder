//! Tests of the synth plugin Workstation through the CLAP host.

use std::path::{Path, PathBuf};

#[cfg(debug_assertions)]
use assert_no_alloc::AllocDisabler;
use assert_no_alloc::assert_no_alloc;
use clack_host::prelude::PluginEntry;
use sounder_core::midi::ControlKind;
use sounder_dsp::{Instrument, TransportInfo};
use sounder_engine::PluginProvider;
use sounder_model::{InstrumentKind, InstrumentModel, TrackId};
use sounder_plugin::{Catalog, Owner, PluginHost, catalog};
use sounder_synths::SynthEntry;
use sounder_workstation::programs::COMBIS;
use sounder_workstation::{ID, PARAMS, Workstation, index, preset_state};

const RATE: u32 = 48_000;

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

fn host() -> PluginHost {
    let path = PathBuf::from("/sounder-tests/workstation.clap");
    let entry =
        PluginEntry::load_from_clack::<SynthEntry<Workstation>>(c"/sounder-tests/workstation.clap")
            .expect("the Workstation entry loads");
    let plugins = catalog::describe_entry(&entry, &path).expect("the entry has a plugin");
    let mut host = PluginHost::new(Catalog::from_plugins(plugins));
    host.insert_entry(Path::new(&path), entry);
    host
}

fn instrument(host: &mut PluginHost) -> InstrumentModel {
    let (plugin, params) = host.describe(ID).expect("Workstation describes itself");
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
fn workstation_is_an_instrument_with_all_parameters() {
    let mut host = host();
    let info = host
        .catalog()
        .find(ID)
        .expect("Workstation is in the catalog")
        .clone();
    assert!(info.is_instrument());
    assert_eq!(info.name, "Workstation");
    let model = instrument(&mut host);
    let plugin = model.plugin.as_ref().expect("a plugin reference");
    assert_eq!(plugin.params.len(), PARAMS.len());
    assert_eq!(plugin.params[index::OSC1_SAMPLE].steps[0], "Piano");
}

#[test]
fn workstation_plays_programs_and_combis_without_allocation() {
    let mut host = host();
    let model = instrument(&mut host);
    let owner = Owner::Instrument(TrackId(1));
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    // A layered combi with 3 timbres: many voices, the samples of the source tree.
    let (_, mallets) = COMBIS
        .iter()
        .find(|(name, _)| *name == "Combi Mallets")
        .expect("a factory combi");
    host.load_preset_state(owner, preset_state(mallets).as_bytes())
        .expect("the combi loads");
    let mut peak = 0.0;
    assert_no_alloc(|| {
        for key in [48, 55, 60, 64, 67, 72] {
            synth.note_on(key, 100);
        }
        for block in 0..16 {
            synth.set_param(index::FX2_TYPE, (block % 10) as f32);
            synth.control(ControlKind::PitchBend, (block * 1_000 % 16_384) as u16);
            peak = play(&mut synth, 3_000).max(peak);
        }
        synth.set_param(index::MODE, 0.0);
        synth.note_on(60, 100);
        peak = play(&mut synth, 3_000).max(peak);
        synth.release_all();
    });
    assert!(peak > 0.02 && peak < 1.0, "{peak}");
}

#[test]
fn zones_and_kit_routes_load_with_the_state_and_play_without_allocation() {
    use sounder_core::zones::{decode_zones, map_state_paths};
    use sounder_workstation::zone_presets::zone_presets;
    let mut host = host();
    let model = instrument(&mut host);
    let owner = Owner::Instrument(TrackId(1));
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../presets")
        .join(ID);
    for preset in zone_presets() {
        let state = preset.state();
        let state = map_state_paths(state.as_bytes(), |file| folder.join(file)).expect("files");
        host.load_preset_state(owner, &state)
            .expect("the state loads");
        let mut peak = 0.0;
        assert_no_alloc(|| {
            for key in [36, 38, 42, 60, 64] {
                synth.note_on(key, 100);
            }
            peak = play(&mut synth, 24_000);
            synth.release_all();
            play(&mut synth, 4_800);
        });
        assert!(peak > 0.02 && peak < 1.0, "{}: {peak}", preset.name);
        // The state keeps the zones with their paths.
        let saved = host.live_state(owner).expect("a state");
        let zones = decode_zones(&String::from_utf8_lossy(&saved));
        assert_eq!(
            zones.zones.len(),
            preset.zones.zones.len(),
            "{}",
            preset.name
        );
        assert!(
            zones.zones[0]
                .file
                .as_deref()
                .is_some_and(|f| std::path::Path::new(f).is_absolute())
        );
    }
}
