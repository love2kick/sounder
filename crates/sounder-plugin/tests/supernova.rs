//! Tests of the synth plugin Supernova through the CLAP host.

use std::path::{Path, PathBuf};

#[cfg(debug_assertions)]
use assert_no_alloc::AllocDisabler;
use assert_no_alloc::assert_no_alloc;
use clack_host::prelude::PluginEntry;
use sounder_core::midi::ControlKind;
use sounder_dsp::{Instrument, TransportInfo};
use sounder_engine::PluginProvider;
use sounder_model::{InstrumentKind, InstrumentModel, TrackId};
use sounder_modkit::{LfoDef, ModPatch, Route, Source};
use sounder_plugin::{Catalog, Owner, PluginHost, catalog};
use sounder_supernova::{ID, PARAMS, Supernova, index};
use sounder_synths::SynthEntry;
use sounder_synths::kit::{decode_kit, replace_kit};

const RATE: u32 = 48_000;

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

fn host() -> PluginHost {
    let path = PathBuf::from("/sounder-tests/supernova.clap");
    let entry =
        PluginEntry::load_from_clack::<SynthEntry<Supernova>>(c"/sounder-tests/supernova.clap")
            .expect("the Supernova entry loads");
    let plugins = catalog::describe_entry(&entry, &path).expect("the entry has a plugin");
    let mut host = PluginHost::new(Catalog::from_plugins(plugins));
    host.insert_entry(Path::new(&path), entry);
    host
}

fn instrument(host: &mut PluginHost) -> InstrumentModel {
    let (plugin, params) = host.describe(ID).expect("Supernova describes itself");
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

/// A playing transport at 120 BPM.
fn playing() -> TransportInfo {
    TransportInfo {
        playing: true,
        beats_per_frame: 2.0 / f64::from(RATE),
        ..TransportInfo::default()
    }
}

/// Play `frames` frames with the transport. Give the peak of the left side.
fn play(synth: &mut Box<dyn Instrument>, from: usize, frames: usize) -> f32 {
    let transport = playing();
    let mut peak: f32 = 0.0;
    for frame in from..from + frames {
        if frame % 256 == 0 {
            synth.set_transport(&transport.advanced(frame as u32));
        }
        peak = peak.max(synth.next_frame().0.abs());
    }
    peak
}

/// Give the motion lines (`x <index> <value>`) of a state.
fn motion_lines(state: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(state)
        .lines()
        .filter(|line| line.starts_with("x "))
        .map(str::to_owned)
        .collect()
}

#[test]
fn supernova_is_an_instrument_with_all_parameters() {
    let mut host = host();
    let info = host
        .catalog()
        .find(ID)
        .expect("Supernova is in the catalog")
        .clone();
    assert!(info.is_instrument());
    assert_eq!(info.name, "Supernova");
    let model = instrument(&mut host);
    let plugin = model.plugin.as_ref().expect("a plugin reference");
    assert_eq!(plugin.params.len(), PARAMS.len());
    assert_eq!(plugin.params[index::OSC1_WAVE].steps[0], "Supersaw");
}

#[test]
fn supernova_plays_arpeggiator_and_motion_without_allocation() {
    let mut host = host();
    let model = instrument(&mut host);
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    synth.set_param(index::ARP_MODE, 1.0);
    synth.set_param(index::TONE_MODE, 1.0);
    synth.set_param(index::MOTION1_MODE, 2.0);
    let mut peak = 0.0;
    assert_no_alloc(|| {
        synth.note_on(48, 100);
        synth.note_on(55, 100);
        for block in 0..(RATE as usize / 3_000) {
            synth.set_param(index::CUTOFF, (300 + block * 500) as f32);
            synth.control(ControlKind::PitchBend, (block * 1_000 % 16_384) as u16);
            peak = play(&mut synth, block * 3_000, 3_000).max(peak);
        }
        synth.release_all();
    });
    assert!(peak > 0.02 && peak < 1.0, "{peak}");
}

#[test]
fn motion_recording_is_saved_in_the_plugin_state() {
    let mut host = host();
    let model = instrument(&mut host);
    let owner = Owner::Instrument(TrackId(1));
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    synth.set_param(index::MOTION1_MODE, 2.0);
    for beat in 0..4 {
        synth.set_param(index::CUTOFF, 1_000.0 * (beat + 1) as f32);
        play(&mut synth, beat * 24_000, 24_000);
    }
    let state = host.live_state(owner).expect("a state");
    let lines = motion_lines(&state);
    // The flag of set 1 and its points.
    assert!(lines.iter().any(|line| line == "x 0 1"), "{lines:?}");
    assert!(lines.len() > 30, "{}", lines.len());

    // A second instance gets the state with the recording.
    let other = Owner::Instrument(TrackId(2));
    let mut second = host.instrument(TrackId(2), &model, RATE);
    host.load_preset_state(other, &state)
        .expect("the state loads");
    play(&mut second, 0, 512);
    let copy = host.live_state(other).expect("a state");
    assert_eq!(motion_lines(&copy), lines);

    // A factory preset has no recording: the load clears it.
    let (_, init) = sounder_supernova::PRESETS[0];
    host.load_preset_state(other, sounder_supernova::preset_state(init).as_bytes())
        .expect("the preset loads");
    let cleared = host.live_state(other).expect("a state");
    assert!(motion_lines(&cleared).is_empty());
}

#[test]
fn kit_routes_load_with_the_state_and_play_without_allocation() {
    let mut host = host();
    let model = instrument(&mut host);
    let owner = Owner::Instrument(TrackId(1));
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    let patch = ModPatch {
        routes: vec![Route::new(Source::Lfo(2), index::CUTOFF as u16, 0.4)],
        lfos: vec![LfoDef::default()],
        ..ModPatch::default()
    };
    let state = host.live_state(owner).expect("a state");
    let state = replace_kit(&String::from_utf8_lossy(&state), &patch);
    host.load_preset_state(owner, state.as_bytes())
        .expect("the state loads");
    let mut peak = 0.0;
    assert_no_alloc(|| {
        synth.note_on(48, 100);
        peak = play(&mut synth, 0, 24_000);
        synth.note_off(48);
    });
    assert!(peak > 0.02 && peak < 1.0, "{peak}");
    let saved = host.live_state(owner).expect("a state");
    assert_eq!(decode_kit(&String::from_utf8_lossy(&saved)), patch);
}

#[test]
fn wavetables_and_inserts_load_with_the_state_and_play_without_allocation() {
    use sounder_dsp::synth2::{INSERT_FEEDBACK, INSERT_TYPE};
    use sounder_synths::waves::{decode_waves, replace_waves};

    let mut host = host();
    let model = instrument(&mut host);
    let owner = Owner::Instrument(TrackId(1));
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    let presets = sounder_supernova::kit_presets();
    let preset = presets
        .iter()
        .find(|p| p.name == "Table Glass Pad")
        .expect("a table preset");
    let state = replace_waves(
        &replace_kit(
            &sounder_supernova::preset_state(&preset.changes),
            &preset.kit,
        ),
        &preset.waves,
    );
    host.load_preset_state(owner, state.as_bytes())
        .expect("the state loads");
    let mut peak = 0.0;
    assert_no_alloc(|| {
        synth.set_param(index::TABLE_UNISON, 15.0);
        synth.set_param(index::insert(0, INSERT_TYPE), 6.0);
        synth.set_param(index::insert(0, INSERT_FEEDBACK), 0.8);
        synth.set_param(index::insert(1, INSERT_TYPE), 7.0);
        for key in [48, 55, 60, 64] {
            synth.note_on(key, 100);
        }
        peak = play(&mut synth, 0, 48_000);
        synth.release_all();
    });
    // A chord of four notes through a comb with feedback: loud, but bounded.
    assert!(peak > 0.02 && peak < 2.0, "{peak}");
    let saved = host.live_state(owner).expect("a state");
    assert_eq!(decode_waves(&String::from_utf8_lossy(&saved)), preset.waves);
}
