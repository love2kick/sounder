//! Tests of the plugin host with the test plugins of `sounder-test-plugins`.

mod common;

use sounder_engine::PluginProvider;
use sounder_model::{DeviceId, DeviceKind, DeviceModel, PluginRef, TrackId};
use sounder_plugin::{BLOCK_FRAMES, Owner, PluginStatus};
use sounder_test_plugins::{GAIN_ID, GAIN_LATENCY, SINE_ID};

/// The parameter index of the "tempo as pitch" switch in the test sine plugin.
const TEMPO_PITCH: usize = 2;

use common::{RATE, device, host, instrument};

/// The parameter index of the gain in the test gain plugin.
const GAIN: usize = 0;
/// The parameter index of the mute switch in the test gain plugin.
const MUTE: usize = 1;

#[test]
fn catalog_lists_the_test_plugins() {
    let host = host();
    let catalog = host.catalog();
    // The effect with a window is only on Linux, macOS and Windows.
    let window = usize::from(cfg!(any(target_os = "linux", target_os = "macos", windows)));
    assert_eq!(catalog.plugins().len(), 3 + window);
    assert!(catalog.find(SINE_ID).unwrap().is_instrument());
    assert!(!catalog.find(GAIN_ID).unwrap().is_instrument());
    assert_eq!(catalog.effects().count(), 2 + window);
    assert_eq!(catalog.instruments().count(), 1);
}

#[test]
fn describe_gives_parameters_values_and_state() {
    let mut host = host();
    let (plugin, values) = host.describe(GAIN_ID).unwrap();
    assert_eq!(plugin.name, "Sounder Test Gain");
    let names: Vec<&str> = plugin.params.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Gain", "Mute"]);
    assert!(plugin.params[MUTE].stepped);
    assert_eq!(values, [0.0, 0.0]);
    assert!(plugin.state.is_some());
    assert!(host.describe("org.example.none").is_err());
}

#[test]
fn effect_reports_block_and_plugin_latency() {
    let mut host = host();
    let model = device(&mut host, 1, GAIN_ID);
    let mut effect = host.effect(&model, RATE);
    let latency = BLOCK_FRAMES + GAIN_LATENCY as usize;
    assert_eq!(effect.latency() as usize, latency);

    // An impulse comes out after exactly the latency.
    let out: Vec<f32> = (0..latency + 10)
        .map(|n| effect.process(if n == 0 { 1.0 } else { 0.0 }, 0.0).0)
        .collect();
    let first = out.iter().position(|s| *s != 0.0);
    assert_eq!(first, Some(latency));
    assert!((out[latency] - 1.0).abs() < 1e-6);
}

#[test]
fn parameter_change_reaches_the_plugin() {
    let mut host = host();
    let model = device(&mut host, 1, GAIN_ID);
    let mut effect = host.effect(&model, RATE);
    effect.set_param(GAIN, -6.0206);
    let out: Vec<f32> = (0..BLOCK_FRAMES * 4)
        .map(|_| effect.process(1.0, 1.0).0)
        .collect();
    assert!(
        (out[BLOCK_FRAMES * 3] - 0.5).abs() < 1e-3,
        "{}",
        out[BLOCK_FRAMES * 3]
    );
    effect.set_param(MUTE, 1.0);
    let out: Vec<f32> = (0..BLOCK_FRAMES * 4)
        .map(|_| effect.process(1.0, 1.0).0)
        .collect();
    assert_eq!(out[BLOCK_FRAMES * 3], 0.0);
}

#[test]
fn instrument_plays_notes_in_time() {
    let mut host = host();
    let model = instrument(&mut host, SINE_ID);
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    assert_eq!(synth.latency() as usize, BLOCK_FRAMES);
    for _ in 0..10 {
        synth.next_frame();
    }
    assert_eq!(synth.active_voices(), 0);
    synth.note_on(69, 100);
    synth.note_on(72, 100);
    synth.note_off(72);
    // The held notes count as the voices of a plugin.
    assert_eq!(synth.active_voices(), 1);
    let out: Vec<f32> = (0..BLOCK_FRAMES * 4)
        .map(|_| synth.next_frame().0)
        .collect();
    // The note starts at frame 10 of the first block: one block later at the output.
    let first = out.iter().position(|s| *s != 0.0).unwrap();
    assert!(
        (BLOCK_FRAMES..BLOCK_FRAMES + 12).contains(&first),
        "first sound at {first}"
    );
    assert!(out.iter().any(|s| s.abs() > 0.01));

    synth.release_all();
    let tail: Vec<f32> = (0..RATE as usize).map(|_| synth.next_frame().0).collect();
    assert!(
        tail[tail.len() - 1].abs() < 1e-6,
        "the note ends after the release"
    );
}

#[test]
fn pitch_bend_reaches_the_plugin_as_midi() {
    let mut host = host();
    let model = instrument(&mut host, SINE_ID);
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    synth.note_on(69, 100);
    let rising = |synth: &mut Box<dyn sounder_dsp::Instrument>| {
        let samples: Vec<f32> = (0..RATE as usize).map(|_| synth.next_frame().0).collect();
        samples
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count()
    };
    rising(&mut synth);
    assert!((439..=441).contains(&rising(&mut synth)));
    synth.control(sounder_core::midi::ControlKind::PitchBend, 16_383);
    rising(&mut synth);
    let bent = rising(&mut synth);
    assert!((492..=495).contains(&bent), "{bent}");
}

#[test]
fn transport_tempo_reaches_the_plugin() {
    let mut host = host();
    let model = instrument(&mut host, SINE_ID);
    let mut synth = host.instrument(TrackId(1), &model, RATE);
    synth.set_param(TEMPO_PITCH, 1.0);
    synth.set_transport(&sounder_dsp::TransportInfo {
        playing: true,
        tempo: 300.0,
        beats_per_frame: 300.0 / 60.0 / f64::from(RATE),
        ..sounder_dsp::TransportInfo::default()
    });
    synth.note_on(60, 100);
    let samples: Vec<f32> = (0..RATE as usize * 2)
        .map(|_| synth.next_frame().0)
        .collect();
    let rising = samples[RATE as usize..]
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count();
    // The plugin plays the tempo (300 BPM) as 300 Hz.
    assert!((299..=301).contains(&rising), "{rising}");
}

#[test]
fn engine_tells_the_plugin_the_tempo() {
    use sounder_engine::{Command, Engine, EngineSettings, compile_with};

    let mut host = host();
    let mut project = sounder_model::Project::new();
    let mut model = instrument(&mut host, SINE_ID);
    model.params[TEMPO_PITCH] = 1.0;
    let track = project.add_midi_track("Sine", Some(model));
    let (mut engine, mut handle) = Engine::new(RATE as f32, &EngineSettings::default());
    engine.set_graph(compile_with(&project, RATE, &mut host));
    handle.send(Command::SetMetronome(false)).unwrap();
    handle.send(Command::SetTempo(240.0)).unwrap();
    handle.send(Command::Play).unwrap();
    handle.send(Command::TrackNote(track, 60, 100)).unwrap();
    let mut left: Vec<f32> = Vec::new();
    let mut block = vec![0.0_f32; 512 * 2];
    for _ in 0..RATE as usize * 2 / 512 {
        engine.process(&mut block, 2);
        while handle.pop_status().is_some() {}
        left.extend(block.iter().step_by(2));
    }
    let second = &left[RATE as usize..];
    let rising = second
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count();
    // The plugin plays the transport tempo (240 BPM) as 240 Hz.
    assert!((238..=242).contains(&rising), "{rising}");
}

#[test]
fn second_compile_gets_a_stand_in_with_the_same_key() {
    let mut host = host();
    let model = device(&mut host, 4, GAIN_ID);
    let first = host.effect(&model, RATE);
    let second = host.effect(&model, RATE);
    assert_eq!(first.instance_key(), second.instance_key());
    assert_eq!(first.latency(), second.latency());
    assert_eq!(
        host.status(Owner::Device(DeviceId(4))),
        Some(PluginStatus::Running)
    );

    // The real processor is gone: the next compile makes a new instance.
    drop(first);
    let third = host.effect(&model, RATE);
    assert_ne!(third.instance_key(), second.instance_key());
}

#[test]
fn new_sample_rate_makes_a_new_instance() {
    let mut host = host();
    let model = device(&mut host, 2, GAIN_ID);
    let first = host.effect(&model, RATE);
    let other = host.effect(&model, 44_100);
    assert_ne!(first.instance_key(), other.instance_key());
}

#[test]
fn state_survives_a_new_instance() {
    let mut host = host();
    let mut model = device(&mut host, 1, GAIN_ID);
    let mut effect = host.effect(&model, RATE);
    effect.set_param(GAIN, -12.0);
    for _ in 0..BLOCK_FRAMES * 2 {
        effect.process(0.0, 0.0);
    }
    let owner = Owner::Device(DeviceId(1));
    model.plugin.as_mut().unwrap().state = host.base_state(owner, &[-12.0, 0.0]);
    let state = model.plugin.as_ref().unwrap().state.clone().unwrap();
    assert_eq!(state.len(), 16, "two f64 values");
    let gain = f64::from_le_bytes(state[..8].try_into().unwrap());
    assert!((gain + 12.0).abs() < 1e-9);

    // A new host loads the state: the plugin starts at -12 dB without a parameter command.
    let mut other = common::host();
    model.params.clear();
    let mut restored = other.effect(&model, RATE);
    let out: Vec<f32> = (0..BLOCK_FRAMES * 4)
        .map(|_| restored.process(1.0, 1.0).0)
        .collect();
    assert!(
        (out[BLOCK_FRAMES * 3] - 0.2512).abs() < 1e-3,
        "{}",
        out[BLOCK_FRAMES * 3]
    );
}

/// F-1: a file from a session without audio can have a state that is older
/// than its values. The first block plays the values.
#[test]
fn the_first_block_plays_the_values_of_the_project_not_of_an_old_state() {
    let mut host = host();
    let mut model = device(&mut host, 1, GAIN_ID);
    model.params[GAIN] = -12.0;
    let _effect = host.effect(&model, RATE);
    // No block ran: the plugin has the value already.
    let state = host.live_state(Owner::Device(DeviceId(1))).unwrap();
    assert_eq!(state[..8], (-12.0_f64).to_le_bytes());
}

#[test]
fn missing_plugin_passes_signal_and_keeps_its_state() {
    let mut host = host();
    let model = DeviceModel {
        old_ranges: false,
        modulation: Vec::new(),
        modulator: None,
        sidechain: None,
        id: DeviceId(9),
        kind: DeviceKind::Plugin,
        params: Vec::new(),
        bypass: false,
        plugin: Some(unknown_plugin()),
        rack: None,
        impulse: None,
        patch: None,
    };
    let mut effect = host.effect(&model, RATE);
    assert_eq!(effect.process(0.3, -0.2), (0.3, -0.2));
    assert!(matches!(
        host.status(Owner::Device(DeviceId(9))),
        Some(PluginStatus::Missing(_))
    ));
    assert_eq!(host.take_messages().len(), 1);
    // A second compile gives no second message.
    host.effect(&model, RATE);
    assert!(host.take_messages().is_empty());
    assert_eq!(model.plugin.unwrap().state, Some(vec![1, 2, 3]));
}

#[test]
fn a_plugin_waits_for_the_scan_and_loads_with_the_new_catalog() {
    // P-2: the start has the cached catalog. A plugin that is not in it waits
    // without a message while the scan runs, and runs with the scan result.
    let mut host = host();
    let model = device(&mut host, 1, GAIN_ID);
    let scanned = host.catalog().clone();
    host.set_catalog(sounder_plugin::Catalog::default());
    host.set_scan_running(true);
    let owner = Owner::Device(DeviceId(1));
    host.effect(&model, RATE);
    assert!(matches!(host.status(owner), Some(PluginStatus::Missing(_))));
    assert!(host.take_messages().is_empty());
    host.set_scan_running(false);
    host.set_catalog(scanned);
    let effect = host.effect(&model, RATE);
    assert_eq!(host.status(owner), Some(PluginStatus::Running));
    assert!(host.take_messages().is_empty());
    // A plugin that is not a Sounder synth runs on the audio thread only.
    assert!(effect.needs_audio_thread());
}

#[test]
fn collect_frees_retired_instances() {
    let mut host = host();
    let model = device(&mut host, 1, GAIN_ID);
    let effect = host.effect(&model, RATE);
    host.collect(&[]);
    assert_eq!(host.status(Owner::Device(DeviceId(1))), None);
    drop(effect);
    host.collect(&[]);
    // The next use makes a new instance.
    let again = host.effect(&model, RATE);
    assert!(again.instance_key() > 0);
}

#[test]
fn a_plugin_without_a_window_opens_none() {
    let mut host = host();
    let model = device(&mut host, 1, GAIN_ID);
    let _effect = host.effect(&model, RATE);
    let owner = Owner::Device(DeviceId(1));
    assert!(!host.has_window(owner));
    assert!(!host.has_window(Owner::Device(DeviceId(77))));
    assert!(host.open_window(owner, "Gain").is_err());
}

/// A plugin reference to a plugin that is not installed.
fn unknown_plugin() -> PluginRef {
    PluginRef {
        id: "org.example.missing".into(),
        name: "Missing".into(),
        vendor: String::new(),
        version: String::new(),
        params: Vec::new(),
        state: Some(vec![1, 2, 3]),
        favorites: Vec::new(),
        isolated: false,
        format: Default::default(),
    }
}

#[test]
fn instrument_with_an_input_port_takes_the_audio_input() {
    let mut host = host();
    let sine = instrument(&mut host, SINE_ID);
    assert!(!host.instrument(TrackId(1), &sine, RATE).takes_audio_input());
    // The gain plugin has an input port: as an instrument it gets the track input.
    let model = instrument(&mut host, GAIN_ID);
    let mut plugin = host.instrument(TrackId(2), &model, RATE);
    assert!(plugin.takes_audio_input());
    let out: Vec<f32> = (0..BLOCK_FRAMES * 4)
        .map(|_| plugin.next_frame_input((0.5, 0.5)).0)
        .collect();
    assert!(
        (out[BLOCK_FRAMES * 3] - 0.5).abs() < 1e-3,
        "{}",
        out[BLOCK_FRAMES * 3]
    );
}

#[test]
fn stand_in_of_an_instrument_with_an_input_takes_the_audio_input() {
    // A graph swap compiles a stand-in first. The graph reads the input flag
    // from it, so the stand-in must tell the same as the running plugin.
    let mut host = host();
    let model = instrument(&mut host, GAIN_ID);
    let running = host.instrument(TrackId(2), &model, RATE);
    let stand_in = host.instrument(TrackId(2), &model, RATE);
    assert_eq!(running.instance_key(), stand_in.instance_key());
    assert!(stand_in.takes_audio_input());
}

#[test]
fn grouping_a_plugin_into_a_rack_keeps_the_running_instance() {
    use sounder_engine::{Command, Engine, EngineSettings, compile_with, device_params};
    use sounder_model::{ChainRef, ChannelTarget};

    let mut host = host();
    let mut project = sounder_model::Project::new();
    let track = project.add_midi_track("Sine", Some(instrument(&mut host, SINE_ID)));
    let model = device(&mut host, 0, GAIN_ID);
    let chain = ChainRef::Channel(ChannelTarget::Track(track));
    let gain = project.insert_device_model(chain, None, model).unwrap();
    let (mut engine, mut handle) = Engine::new(RATE as f32, &EngineSettings::default());
    engine.set_graph(compile_with(&project, RATE, &mut host));
    let gain_model = project.device(gain).unwrap().clone();
    // A stand-in of a running instance has the key of that instance.
    let key = host.effect(&gain_model, RATE).instance_key();

    let params = sounder_dsp::param::defaults(device_params(DeviceKind::AudioRack));
    project
        .group_device(gain, DeviceKind::AudioRack, params)
        .unwrap();
    handle
        .send(Command::SwapGraph(compile_with(&project, RATE, &mut host)))
        .unwrap();
    let mut block = vec![0.0_f32; 512 * 2];
    for _ in 0..4 {
        engine.process(&mut block, 2);
    }
    // The UI thread frees the old graph. A real processor in it ends its instance.
    while handle.pop_returned().is_some() {}
    let gain_model = project.device(gain).unwrap().clone();
    assert_eq!(host.effect(&gain_model, RATE).instance_key(), key);
}
