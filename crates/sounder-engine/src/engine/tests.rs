use sounder_core::midi::MidiEvent;
use sounder_model::{ClipParams, MidiOutputRoute, Monitor, RecordedEvent};

use super::*;

mod midi;
mod recording;
mod scenes;
mod scope;
mod tail;
mod transport;

const SAMPLE_RATE: f32 = 48_000.0;
const BLOCK_FRAMES: usize = 256;

/// Run the engine for `blocks` blocks and give the samples of the first channel.
fn render(engine: &mut Engine, channels: usize, blocks: usize) -> Vec<f32> {
    let mut block = vec![0.0; BLOCK_FRAMES * channels];
    let mut out = Vec::with_capacity(BLOCK_FRAMES * blocks);
    for _ in 0..blocks {
        engine.process(&mut block, channels);
        out.extend(block.iter().step_by(channels));
    }
    out
}

fn statuses(handle: &mut EngineHandle) -> Vec<BlockStatus> {
    std::iter::from_fn(|| handle.pop_status())
        .filter_map(|status| match status {
            Status::Block(block) => Some(block),
            _ => None,
        })
        .collect()
}

fn max_step(samples: &[f32]) -> f32 {
    samples
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

fn constant_project(values: &[f32]) -> sounder_model::Project {
    use std::sync::Arc;

    use sounder_core::buffer::AudioBuffer;
    use sounder_model::{ClipModel, ClipSource};

    let mut project = sounder_model::Project::new();
    for &value in values {
        let buffer = AudioBuffer::new(48_000, vec![vec![value; 48_000], vec![-value; 48_000]]);
        let params = ClipParams {
            fade_in: 0,
            fade_out: 0,
            ..ClipParams::full(48_000, 0.0, SAMPLE_RATE)
        };
        let clip = ClipModel {
            source: ClipSource::Memory(Arc::new(buffer)),
            sample_rate: 48_000,
            params,
        };
        project.add_audio_track("t", None, clip);
    }
    project
}

fn silent_settings() -> EngineSettings {
    EngineSettings {
        metronome: false,
        ..EngineSettings::default()
    }
}

/// Run the engine on a stereo output. Give the left and right samples of the last frame.
fn last_stereo_frame(engine: &mut Engine, blocks: usize) -> (f32, f32) {
    let mut block = vec![0.0; BLOCK_FRAMES * 2];
    for _ in 0..blocks {
        engine.process(&mut block, 2);
    }
    (block[block.len() - 2], block[block.len() - 1])
}

/// A project with one armed MIDI track with the synth (track 1) and one scene.
fn synth_project() -> sounder_model::Project {
    use sounder_model::{InstrumentKind, InstrumentModel};

    let mut project = sounder_model::Project::new();
    let track = project.add_midi_track(
        "synth",
        Some(InstrumentModel {
            kind: InstrumentKind::Synth,
            params: sounder_dsp::param::defaults(&sounder_dsp::synth::PARAMS),
            samples: Vec::new(),
            plugin: None,
            rack: None,
            pad_chains: Vec::new(),
            zones: Vec::new(),
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            compare: None,
        }),
    );
    project.track_mut(track).unwrap().armed = true;
    project.add_scene("one");
    project
}

fn note_on(time: u64, pitch: u8) -> TimedMidi {
    TimedMidi {
        time,
        message: crate::midi::MidiMessage::NoteOn {
            channel: 0,
            pitch,
            velocity: 100,
        },
        port: 0,
    }
}

/// Process one block of 480 frames (10 ms at 48 kHz) that ends at `now`. Give the left side.
fn block_at(engine: &mut Engine, now: u64) -> Vec<f32> {
    let mut block = vec![0.0; 480 * 2];
    engine.process_at(&mut block, 2, now);
    block.iter().step_by(2).copied().collect()
}

const MS: u64 = 1_000_000;

/// Read the statuses: the recorded events with their tracks, and the
/// last count of held notes of each track.
fn recorded(
    handle: &mut EngineHandle,
    held: &mut std::collections::HashMap<TrackId, u32>,
) -> Vec<(TrackId, RecordedEvent)> {
    let mut events = Vec::new();
    while let Some(status) = handle.pop_status() {
        match status {
            Status::Recorded(track, event) => events.push((track, event)),
            Status::Instrument(track, status) => {
                held.insert(track, status.held.count_ones());
            }
            _ => {}
        }
    }
    events
}
