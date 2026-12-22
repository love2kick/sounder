//! Tests that a save during the playback keeps the values that the user set
//! (F-1): automation, clip envelopes and modulators move the values of the
//! running plugins, but not the values of the project.

use std::path::Path;

use clack_host::prelude::PluginEntry;
use sounder_engine::{ChannelTarget, Command, DeviceKind, Engine, EngineHandle};
use sounder_model::{AutomationOwner, AutomationTarget, DeviceId, InstrumentKind, TrackId};
use sounder_plugin::catalog::{self, Scanner};
use sounder_plugin::{Catalog, Owner};
use sounder_test_plugins::{GAIN_ID, SINE_ID, TestEntry};

use super::mods::{ModOwner, Modulator};
use super::{Controller, DeviceChoice, InstrumentChoice, NewTrack, offline_controller};

const RATE: u32 = 48_000;
const BEAT: f64 = 960.0;

/// A controller that knows the Sounder synths and the CLAP test plugins.
fn controller() -> Controller {
    super::plugins::register_builtin_synths();
    let path = Path::new("/sounder-tests/sounder-test.clap");
    let entry = PluginEntry::load_from_clack::<TestEntry>(c"/sounder-tests/sounder-test.clap")
        .expect("the test entry loads");
    let empty = std::env::temp_dir().join(format!("sounder-test-drift-{}", std::process::id()));
    let mut plugins = catalog::scan(&[empty], &Scanner::InProcess, None, false)
        .plugins()
        .to_vec();
    plugins.extend(catalog::describe_entry(&entry, path).expect("the entry has plugins"));
    let mut controller = offline_controller();
    controller
        .plugins
        .set_catalog(Catalog::from_plugins(plugins));
    controller.plugins.insert_entry(path, entry);
    controller
}

/// The parts of the test song.
struct Song {
    controller: Controller,
    /// All plugins of the song. A parameter of each one moves.
    owners: Vec<Owner>,
}

/// Move the parameter `target` of `owner` from its lowest to its highest value.
fn sweep(c: &mut Controller, owner: AutomationOwner, target: AutomationTarget, range: (f32, f32)) {
    c.draw_automation(
        owner,
        target,
        &[(0.0, range.0), (16.0 * BEAT, range.1)],
        false,
    )
    .unwrap();
}

/// A song with a synth, a foreign instrument, a rack chain with a synth,
/// effects, an effect in a rack and an effect that an LFO moves.
fn song() -> Song {
    let mut c = controller();
    let mut owners = Vec::new();
    let midi = |c: &mut Controller, choice: InstrumentChoice| -> TrackId {
        c.add_track(NewTrack::Midi(Some(choice)), None).unwrap()
    };
    let gain = |c: &mut Controller, track: TrackId| -> DeviceId {
        let choice = DeviceChoice::Plugin(GAIN_ID.into());
        c.insert_device(ChannelTarget::Track(track), None, &choice)
            .unwrap()
    };
    let range = |c: &Controller, owner: Owner, index: usize| {
        let param = &c.plugin_ref(owner).unwrap().params[index];
        (param.min, param.max)
    };

    // Arrangement automation on a synth, a clip envelope on a foreign instrument.
    let synth = midi(&mut c, InstrumentChoice::Plugin(sounder_mono::ID.into()));
    let owner = Owner::Instrument(synth);
    let span = range(&c, owner, 0);
    let target = AutomationTarget::Instrument(0);
    sweep(&mut c, AutomationOwner::Track(synth), target, span);
    owners.push(owner);
    let foreign = midi(&mut c, InstrumentChoice::Plugin(SINE_ID.into()));
    let owner = Owner::Instrument(foreign);
    let clip = c
        .insert_timeline_midi_clip(foreign, 0.0, 16.0 * BEAT)
        .unwrap();
    let span = range(&c, owner, 0);
    sweep(&mut c, AutomationOwner::Clip(foreign, clip), target, span);
    owners.push(owner);

    // A modulator on a synth parameter and on a foreign effect, and a
    // foreign effect in a rack with automation.
    let modulated = midi(
        &mut c,
        InstrumentChoice::Plugin(sounder_supernova::ID.into()),
    );
    let owner = Owner::Instrument(modulated);
    // A value in the middle of its range: the LFO moves it to both sides.
    let params = &c.plugin_ref(owner).unwrap().params;
    let middle = params
        .iter()
        .position(|p| !p.stepped && (0.3..0.7).contains(&((p.default - p.min) / (p.max - p.min))))
        .unwrap();
    owners.push(owner);
    let effect = gain(&mut c, modulated);
    owners.push(Owner::Device(effect));
    let channel = ChannelTarget::Track(modulated);
    let lfo = c
        .insert_device(channel, None, &DeviceChoice::Builtin(DeviceKind::Lfo))
        .unwrap();
    c.set_modulation(lfo, AutomationTarget::Instrument(middle), Some(0.5))
        .unwrap();
    c.set_modulation(lfo, AutomationTarget::Device(effect, 0), Some(0.5))
        .unwrap();
    let nested = gain(&mut c, foreign);
    c.group_into_rack(nested).unwrap();
    let owner = Owner::Device(nested);
    let span = range(&c, owner, 0);
    let target = AutomationTarget::Device(nested, 0);
    sweep(&mut c, AutomationOwner::Track(foreign), target, span);
    owners.push(owner);

    // An own plugin of a chain: no lane can move it, but its state is in the file.
    let rack = InstrumentChoice::Builtin(InstrumentKind::Rack);
    let racked = midi(&mut c, rack);
    let rack = sounder_model::RackOwner::Instrument(racked);
    if c.project.rack(rack).unwrap().chains.is_empty() {
        c.add_rack_chain(rack).unwrap();
    }
    c.set_chain_plugin(racked, 0, sounder_mono::ID).unwrap();
    owners.extend(c.project.chain_plugin_ids().into_iter().map(Owner::Chain));
    assert_eq!(owners.len(), 6);
    Song {
        controller: c,
        owners,
    }
}

/// Start the song in an engine without an audio device.
fn start(c: &mut Controller) -> (Engine, EngineHandle) {
    let (mut engine, mut handle) = Engine::new(RATE as f32, &c.settings);
    engine.set_graph(c.compile_graph(RATE));
    handle.send(Command::Play).unwrap();
    (engine, handle)
}

/// Play `beats` beats at 120 BPM, with the work of the window between the blocks.
fn play(c: &mut Controller, engine: &mut Engine, handle: &mut EngineHandle, beats: usize) {
    let mut block = vec![0.0; 512 * 2];
    for _ in 0..beats * RATE as usize / 2 / 512 {
        engine.process(&mut block, 2);
        while handle.pop_status().is_some() {}
        c.handle_plugins();
        c.collect_plugins();
    }
}

/// The project text that a save writes now.
fn saved_text(c: &mut Controller) -> String {
    c.store_plugin_states();
    c.document(None).0.to_text().unwrap()
}

#[test]
fn a_save_during_the_playback_writes_the_text_of_before_the_playback() {
    let mut song = song();
    let c = &mut song.controller;
    let (mut engine, mut handle) = start(c);
    let before = saved_text(c);
    for pass in 0..3 {
        play(c, &mut engine, &mut handle, 3);
        for &owner in &song.owners {
            let live = c.plugins.live_state(owner).unwrap();
            let base = c.base_plugin_state(owner).unwrap();
            // The chain plugin has no lane: all others play a moved value.
            let moved = !matches!(owner, Owner::Chain(_));
            assert_eq!(live != base, moved, "pass {pass}, {owner:?}");
        }
        assert_eq!(saved_text(c), before, "pass {pass}");
    }
}

#[test]
fn an_edit_during_the_automation_is_in_the_saved_text() {
    let mut song = song();
    let c = &mut song.controller;
    let (mut engine, mut handle) = start(c);
    play(c, &mut engine, &mut handle, 2);
    let before = saved_text(c);
    // Another parameter of the synth and of the foreign effect in the rack.
    let edits = [(song.owners[0], 1, 0.25), (song.owners[4], 1, 1.0)];
    for (owner, index, value) in edits {
        c.plugin_params_mut(owner).unwrap()[index] = value;
    }
    engine.set_graph(c.compile_graph(RATE));
    play(c, &mut engine, &mut handle, 2);
    let after = saved_text(c);
    assert_ne!(after, before);
    play(c, &mut engine, &mut handle, 2);
    assert_eq!(saved_text(c), after);
    let state = c.plugin_ref(edits[1].0).unwrap().state.clone().unwrap();
    assert_eq!(state[8..16], 1.0_f64.to_le_bytes(), "the mute switch is on");
}

#[test]
fn a_new_route_during_the_automation_keeps_the_project_values() {
    let mut song = song();
    let c = &mut song.controller;
    let (mut engine, mut handle) = start(c);
    let before = saved_text(c);
    play(c, &mut engine, &mut handle, 2);
    let owner = song.owners[0];
    let Owner::Instrument(track) = owner else {
        panic!("a track instrument");
    };
    let live = c.plugins.live_state(owner).unwrap();
    let settings = [("rate".to_owned(), "3".to_owned())];
    let place = ModOwner::Track(track);
    let first = c.mods(place).unwrap().kit.first_lfo + 1;
    c.set_mod_modulator(place, Modulator::Lfo, first, &settings)
        .unwrap();
    // The plugin plays the automation value on, and the project keeps its own.
    let values = |state: &[u8]| -> Vec<String> {
        String::from_utf8_lossy(state)
            .lines()
            .filter(|line| line.starts_with(|c: char| c.is_ascii_digit()))
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(values(&c.plugins.live_state(owner).unwrap()), values(&live));
    let state = c.plugin_ref(owner).unwrap().state.clone().unwrap();
    assert_ne!(values(&state), values(&live));
    let after = saved_text(c);
    assert_ne!(after, before, "the new LFO is in the file");
    c.undo().unwrap();
    assert_eq!(saved_text(c), before);
}
