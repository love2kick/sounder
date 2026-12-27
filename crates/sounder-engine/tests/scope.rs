//! The samples of one device for the window: in a rack, and before the mute of a tuner.
//!
//! In debug builds the test binary stops if the audio callback allocates.
#![allow(clippy::unwrap_used, reason = "the helpers of the tests can panic")]

use std::sync::Arc;

use assert_no_alloc::assert_no_alloc;
use sounder_core::buffer::AudioBuffer;
use sounder_dsp::effects::tools::TUNER_MUTE;
use sounder_dsp::param::defaults;
use sounder_engine::{
    ChannelTarget, ClipParams, ClipSource, Command, DeviceId, DeviceKind, Engine, EngineHandle,
    EngineSettings, compile, device_params,
};
use sounder_model::{AudioTimelineClip, ClipModel, Project, TimelineContent};

#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

/// A project with a tuner and a spectrum analyzer in a rack on a track with the level 0.5.
fn project() -> (Project, [DeviceId; 2]) {
    let mut project = Project::new();
    let buffer = AudioBuffer::new(RATE, vec![vec![0.5; 4 * RATE as usize]]);
    let frames = buffer.frames() as u64;
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::new(buffer)),
        sample_rate: RATE,
        params: ClipParams {
            fade_in: 0,
            fade_out: 0,
            ..ClipParams::full(frames, 0.0, RATE as f32)
        },
    };
    let track = project.add_track("Level");
    let content = TimelineContent::Audio(AudioTimelineClip::new(clip));
    project.add_clip(track, "level", None, content);
    let target = ChannelTarget::Track(track);
    let devices = [DeviceKind::Tuner, DeviceKind::Spectrum].map(|kind| {
        let params = defaults(device_params(kind));
        project.add_device(target, kind, params).unwrap()
    });
    let rack = defaults(device_params(DeviceKind::AudioRack));
    (project.group_device(devices[1], DeviceKind::AudioRack, rack)).unwrap();
    (project, devices)
}

/// Play some blocks. Give the last frame of the output and the frames of the scope.
fn play(engine: &mut Engine, handle: &mut EngineHandle) -> (f32, Vec<[f32; 2]>) {
    let mut block = vec![0.0; 2 * BLOCK];
    let mut scope = Vec::new();
    for _ in 0..20 {
        assert_no_alloc(|| engine.process(&mut block, 2));
        handle.read_scope(&mut scope);
    }
    (block[2 * BLOCK - 1], scope)
}

#[test]
fn a_device_in_a_rack_sends_its_samples_also_after_a_new_graph() {
    let (project, [_, spectrum]) = project();
    let (mut engine, mut handle) = Engine::new(RATE as f32, &EngineSettings::default());
    engine.set_graph(compile(&project, RATE));
    handle.send(Command::SetMetronome(false)).unwrap();
    handle.send(Command::Play).unwrap();
    handle.send(Command::SetScope(Some(spectrum))).unwrap();
    let (_, scope) = play(&mut engine, &mut handle);
    assert_eq!(scope.len(), 20 * BLOCK);
    assert_eq!(scope[scope.len() - 1], [0.5, 0.5]);
    let graph = compile(&project, RATE);
    assert!(handle.send(Command::SwapGraph(graph)).is_ok());
    assert_eq!(play(&mut engine, &mut handle).1.len(), 20 * BLOCK);
    // Nobody sees the picture: nothing comes.
    handle.send(Command::SetScope(None)).unwrap();
    assert!(play(&mut engine, &mut handle).1.is_empty());
}

/// The mute makes the output silent. The display still gets the input.
#[test]
fn a_muted_tuner_sends_its_input() {
    let (project, [tuner, _]) = project();
    let (mut engine, mut handle) = Engine::new(RATE as f32, &EngineSettings::default());
    engine.set_graph(compile(&project, RATE));
    handle.send(Command::SetMetronome(false)).unwrap();
    handle.send(Command::Play).unwrap();
    handle.send(Command::SetScope(Some(tuner))).unwrap();
    let full = play(&mut engine, &mut handle).0;
    assert!(full > 0.1);
    let mute = |on| Command::SetDeviceParam(tuner, TUNER_MUTE, on);
    handle.send(mute(1.0)).unwrap();
    let (level, scope) = play(&mut engine, &mut handle);
    assert_eq!((level, scope[scope.len() - 1]), (0.0, [0.5, 0.5]));
    handle.send(mute(0.0)).unwrap();
    assert_eq!(play(&mut engine, &mut handle).0, full);
}
