//! Real-time safety of the plugin path: the host side of the audio thread
//! must not allocate or free memory.
//!
//! The global allocator of this test binary stops the process if code inside
//! `assert_no_alloc` allocates. The test plugins themselves do not allocate in
//! their process call.

mod common;

#[cfg(debug_assertions)]
use assert_no_alloc::AllocDisabler;
use assert_no_alloc::assert_no_alloc;
use sounder_engine::{
    ChannelTarget, Command, Engine, EngineSettings, PluginProvider, compile_with,
};
use sounder_model::{Project, TrackId};
use sounder_plugin::BLOCK_FRAMES;
use sounder_test_plugins::{GAIN_ID, SINE_ID};

use common::{RATE, device, host, instrument};

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn processor_path_does_not_allocate() {
    let mut host = host();
    let effect_model = device(&mut host, 1, GAIN_ID);
    let synth_model = instrument(&mut host, SINE_ID);
    let mut effect = host.effect(&effect_model, RATE);
    let mut synth = host.instrument(TrackId(1), &synth_model, RATE);

    assert_no_alloc(|| {
        for frame in 0..BLOCK_FRAMES * 20 {
            if frame % 37 == 0 {
                effect.set_param(0, -((frame % 12) as f32));
                synth.note_on((60 + frame % 12) as u8, 90);
            }
            if frame % 53 == 0 {
                synth.note_off((60 + frame % 12) as u8);
                synth.set_param(0, -6.0);
            }
            let (l, r) = synth.next_frame();
            effect.process(l, r);
        }
        synth.release_all();
        for _ in 0..BLOCK_FRAMES * 2 {
            synth.next_frame();
        }
    });
}

#[test]
fn engine_with_plugins_does_not_allocate() {
    let mut host = host();
    let mut project = Project::new();
    let synth_model = instrument(&mut host, SINE_ID);
    let track = project.add_midi_track("Plugin synth", Some(synth_model));
    let gain = device(&mut host, 0, GAIN_ID);
    let plugin = gain.plugin.clone().unwrap();
    project
        .add_plugin_device(
            ChannelTarget::Track(track),
            plugin.clone(),
            gain.params.clone(),
        )
        .unwrap();
    project
        .add_plugin_device(ChannelTarget::Master, plugin, gain.params)
        .unwrap();

    let (mut engine, mut handle) = Engine::new(RATE as f32, &EngineSettings::default());
    engine.set_graph(compile_with(&project, RATE, &mut host));
    // A second graph with stand-ins: the swap moves the running plugins.
    let swapped = compile_with(&project, RATE, &mut host);
    let device_id = project.tracks()[0].devices[0].id;
    let mut block = vec![0.0_f32; 256 * 2];

    let mut peaks = Vec::new();
    handle.send(Command::Play).unwrap();
    for i in 0..60 {
        if i == 5 {
            handle.send(Command::TrackNote(track, 64, 100)).unwrap();
        }
        if i == 20 {
            handle
                .send(Command::SetDeviceParam(device_id, 0, -3.0))
                .unwrap();
            handle
                .send(Command::SetInstrumentParam(track, 1, 0.5))
                .unwrap();
        }
        if i == 30 {
            handle.send(Command::TrackNote(track, 64, 0)).unwrap();
        }
        assert_no_alloc(|| engine.process(&mut block, 2));
        while handle.pop_status().is_some() {}
        peaks.push(block.iter().fold(0.0_f32, |m, s| m.max(s.abs())));
        if i == 10 {
            // Send the swap outside the no-allocation part: the command queue push is fine,
            // but this test sends from the same thread.
            handle
                .send(Command::SwapGraph(compile_with(&project, RATE, &mut host)))
                .unwrap();
        }
    }
    // The note sounds before the swap and after it: the swap moved the running plugins.
    assert!(peaks[8] > 0.01, "before the swap: {}", peaks[8]);
    assert!(peaks[15] > 0.01, "after the swap: {}", peaks[15]);
    drop(swapped);
    // Without the plugins, the swap stops them on the audio thread.
    let empty = compile_with(&Project::new(), RATE, &mut host);
    assert!(handle.send(Command::SwapGraph(empty)).is_ok());
    assert_no_alloc(|| engine.process(&mut block, 2));
    // The old graphs come back to this thread, which frees them.
    while handle.pop_returned().is_some() {}
}
