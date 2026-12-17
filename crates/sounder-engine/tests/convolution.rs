//! A convolution reverb follows a new space or impulse after a graph swap.
//!
//! A graph swap moves the state of a device with the same ID into the new
//! graph. The convolution reverb must not keep the old impulse when its space
//! or its impulse file changes (D59).

use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_engine::{
    ClipParams, ClipSource, Command, Engine, EngineSettings, RenderGraph, compile,
};
use sounder_model::{
    AudioTimelineClip, ChannelTarget, ClipModel, DeviceKind, Project, TimelineContent,
};

const RATE: u32 = 48_000;
const BLOCK: usize = 512;

/// Make a project with one short burst on a track with a convolution reverb
/// of factory space `space` (0 room, 2 hall), only the wet signal.
fn project(space: f32) -> Project {
    let mut project = Project::new();
    let track = project.add_track("Burst");
    let mut samples = vec![0.0_f32; RATE as usize * 6];
    samples[100..2_000].fill(0.5);
    let buffer = Arc::new(AudioBuffer::new(RATE, vec![samples]));
    let frames = buffer.frames() as u64;
    let clip = ClipModel {
        source: ClipSource::Memory(buffer),
        sample_rate: RATE,
        params: ClipParams {
            fade_in: 0,
            fade_out: 0,
            ..ClipParams::full(frames, 0.0, RATE as f32)
        },
    };
    project.add_clip(
        track,
        "burst",
        None,
        TimelineContent::Audio(AudioTimelineClip::new(clip)),
    );
    // Space, pre-delay, dry, wet.
    project.add_device(
        ChannelTarget::Track(track),
        DeviceKind::Convolution,
        vec![space, 0.0, 0.0, 1.0],
    );
    project
}

/// Play the graph `first`, swap to `second` before the play when it is
/// given, and give the energy of the output after 1.5 s (the late tail).
fn late_energy_of(first: Box<RenderGraph>, second: Option<Box<RenderGraph>>) -> f32 {
    let (mut engine, mut handle) = Engine::new(RATE as f32, &EngineSettings::default());
    let mut out = vec![0.0_f32; BLOCK * 2];
    let _ = handle.send(Command::SetMetronome(false));
    let _ = handle.send(Command::SwapGraph(first));
    for _ in 0..4 {
        engine.process(&mut out, 2);
    }
    if let Some(second) = second {
        let _ = handle.send(Command::SwapGraph(second));
        for _ in 0..4 {
            engine.process(&mut out, 2);
        }
    }
    let _ = handle.send(Command::Play);
    let mut energy = 0.0;
    for block in 0..RATE as usize * 3 / BLOCK {
        engine.process(&mut out, 2);
        if block * BLOCK > RATE as usize * 3 / 2 {
            energy += out.iter().map(|x| x * x).sum::<f32>();
        }
    }
    energy
}

/// Play the graph of `first`, swap to `second` before the play when it is
/// given, and give the energy of the output after 1.5 s (the late tail).
fn late_energy(first: f32, second: Option<f32>) -> f32 {
    late_energy_of(
        compile(&project(first), RATE),
        second.map(|space| compile(&project(space), RATE)),
    )
}

#[test]
fn a_new_space_after_a_swap_gives_the_tail_of_the_new_space() {
    let hall = late_energy(2.0, None);
    let room = late_energy(0.0, None);
    let swapped = late_energy(0.0, Some(2.0));
    assert!(hall > 100.0 * room.max(1e-9), "hall {hall}, room {room}");
    assert!(
        (swapped - hall).abs() < hall * 0.05,
        "room swapped to hall {swapped}, hall {hall}"
    );
}

#[test]
fn a_reverb_sounds_after_its_impulse_file_loads() {
    // A project opens: the first graph comes before the impulse file loads.
    let file = std::path::PathBuf::from("/no/such/folder/d59-hall.wav");
    let mut opened = project(0.0);
    let id = opened.tracks()[0].devices[0].id;
    opened.device_mut(id).unwrap().impulse = Some(file.clone());
    let hall = sounder_dsp::effects::convolution::factory_impulse(2, RATE as f32);
    let before_load = compile(&opened, RATE);
    sounder_engine::impulses()
        .lock()
        .unwrap()
        .insert((file, RATE), Arc::new(hall));
    let loaded = late_energy_of(before_load, Some(compile(&opened, RATE)));
    assert!(loaded > 0.1, "after the load {loaded}");
}
