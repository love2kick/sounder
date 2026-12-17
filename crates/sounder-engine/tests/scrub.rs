//! A scrub of the ruler plays the audio under the pointer for a short time.

use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_engine::{
    ClipParams, ClipSource, Command, Engine, EngineHandle, EngineSettings, Status, compile,
};
use sounder_model::{ClipModel, Project};

const RATE: u32 = 48_000;

/// One bar of 4/4 in ticks.
const BAR: f64 = 3_840.0;

/// One bar at 120 BPM in frames.
const BAR_FRAMES: usize = 96_000;

/// Give an engine with one audio clip of four bars from tick 0: the first
/// two bars have the level 0.1, the last two bars the level 0.5.
fn engine() -> (Engine, EngineHandle) {
    let samples: Vec<f32> = (0..4 * BAR_FRAMES)
        .map(|i| if i < 2 * BAR_FRAMES { 0.1 } else { 0.5 })
        .collect();
    let frames = samples.len() as u64;
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::new(AudioBuffer::new(RATE, vec![samples]))),
        sample_rate: RATE,
        params: ClipParams::full(frames, 0.0, RATE as f32),
    };
    let mut project = Project::new();
    project.add_audio_track("steps", None, clip);
    let settings = EngineSettings {
        metronome: false,
        ..EngineSettings::default()
    };
    let (mut engine, handle) = Engine::new(RATE as f32, &settings);
    engine.set_graph(compile(&project, RATE));
    (engine, handle)
}

/// Process `blocks` blocks of 256 stereo frames. Give the left channel and
/// tell if a block status said "playing".
fn run(engine: &mut Engine, handle: &mut EngineHandle, blocks: usize) -> (Vec<f32>, bool) {
    let mut left = Vec::new();
    let mut block = vec![0.0_f32; 512];
    for _ in 0..blocks {
        engine.process(&mut block, 2);
        left.extend(block.iter().step_by(2));
    }
    let mut playing = false;
    while let Some(status) = handle.pop_status() {
        if let Status::Block(block) = status {
            playing |= block.playing;
        }
    }
    (left, playing)
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |m, s| m.max(s.abs()))
}

#[test]
fn a_scrub_plays_the_audio_at_the_pointer_and_stops_again() {
    let (mut engine, mut handle) = engine();
    // Stopped: silence.
    let (out, _) = run(&mut engine, &mut handle, 4);
    assert_eq!(peak(&out), 0.0);

    // A scrub in bar 3 plays the loud part.
    handle.send(Command::Scrub(2.5 * BAR)).unwrap();
    let (out, playing) = run(&mut engine, &mut handle, 10);
    let loud = peak(&out);
    assert!(loud > 0.2, "{loud}");
    assert!(!playing, "a scrub is not a play for the window");

    // A scrub in bar 1 jumps to the quiet part.
    handle.send(Command::Scrub(0.5 * BAR)).unwrap();
    let (out, _) = run(&mut engine, &mut handle, 10);
    let quiet = peak(&out[2_000..]);
    assert!(
        (loud / quiet - 5.0).abs() < 0.5,
        "loud {loud}, quiet {quiet}"
    );

    // Without a new scrub the sound stops after 0.12 s (5760 frames).
    let (out, playing) = run(&mut engine, &mut handle, 40);
    assert!(!playing);
    assert_eq!(peak(&out[out.len() - 2_000..]), 0.0);
    // The position stays near the place of the last scrub.
    let position = engine_position(&mut engine, &mut handle);
    assert!(
        (position - 0.5 * BAR).abs() < 400.0,
        "the position is {position}"
    );
}

#[test]
fn scrub_end_stops_at_once_and_a_scrub_while_playing_is_a_locate() {
    let (mut engine, mut handle) = engine();
    handle.send(Command::Scrub(2.5 * BAR)).unwrap();
    run(&mut engine, &mut handle, 4);
    handle.send(Command::ScrubEnd).unwrap();
    // The clip player fades out, then the output is silent.
    let (out, _) = run(&mut engine, &mut handle, 10);
    assert_eq!(peak(&out[out.len() - 1_000..]), 0.0);

    handle.send(Command::Play).unwrap();
    run(&mut engine, &mut handle, 4);
    handle.send(Command::Scrub(3.0 * BAR)).unwrap();
    let (out, playing) = run(&mut engine, &mut handle, 100);
    assert!(playing, "the play goes on after the scrub");
    assert!(peak(&out[out.len() - 1_000..]) > 0.2);
    let position = engine_position(&mut engine, &mut handle);
    assert!(position > 3.0 * BAR, "the position is {position}");
}

/// Give the play position of the next block status.
fn engine_position(engine: &mut Engine, handle: &mut EngineHandle) -> f64 {
    let mut block = vec![0.0_f32; 512];
    engine.process(&mut block, 2);
    let mut position = 0.0;
    while let Some(status) = handle.pop_status() {
        if let Status::Block(block) = status {
            position = block.position;
        }
    }
    position
}
