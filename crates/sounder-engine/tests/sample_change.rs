//! A new sample of a drum pad or of the Sampler while the song plays (phase 192): the
//! pattern, the other pads and the transport go on, no click, no allocation on the audio
//! thread, and the old samples leave the memory.

#![allow(clippy::unwrap_used, reason = "the helpers of the tests can panic")]

use std::sync::{Arc, Weak};

#[cfg(debug_assertions)]
use assert_no_alloc::AllocDisabler;
use assert_no_alloc::assert_no_alloc;
use sounder_core::buffer::AudioBuffer;
use sounder_dsp::drums::{self, FIRST_NOTE, SUSTAIN, VOICE, Voice, pad_param};
use sounder_dsp::param::defaults;
use sounder_engine::{Command, Engine, EngineHandle, EngineSettings, InstrumentKind, compile};
use sounder_model::{
    InstrumentModel, MidiArrangementClip, MidiClip, Note, Project, SamplerSample, TimelineContent,
};

/// Each block of these tests runs without an allocation (in debug builds).
#[cfg(debug_assertions)]
#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

/// Give a sine of `seconds` with `step` radians for each frame.
fn tone(step: f32, seconds: f32) -> Arc<AudioBuffer> {
    let frames = (seconds * RATE as f32) as usize;
    let wave = (0..frames).map(|n| (n as f32 * step).sin() * 0.3);
    Arc::new(AudioBuffer::new(RATE, vec![wave.collect()]))
}

/// Give a song with one instrument and a clip with the notes (beat, pitch).
fn song(instrument: InstrumentModel, notes: &[(f64, u8)]) -> Project {
    let mut project = Project::new();
    let track = project.add_midi_track("track", Some(instrument));
    let notes = notes.iter();
    let notes = notes.map(|&(beat, pitch)| Note::new(beat * 960.0, 240.0, pitch, 127));
    let content = TimelineContent::Midi(MidiArrangementClip {
        clip: Arc::new(MidiClip::new(notes.collect(), 3_840.0, true)),
        start: 0.0,
        length: 3_840.0 * 8.0,
        offset: 0.0,
    });
    project.add_clip(track, "clip", None, content).unwrap();
    project
}

fn instrument(
    kind: InstrumentKind,
    params: Vec<f32>,
    samples: Vec<Option<Arc<AudioBuffer>>>,
) -> InstrumentModel {
    InstrumentModel {
        kind,
        params,
        samples: samples
            .into_iter()
            .map(|s| s.map(|s| SamplerSample::new(s, None)))
            .collect(),
        plugin: None,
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

/// Give a drum song: pad 1 plays `first` on each beat, pad 2 plays `second` on beat 1.
fn drum_song(first: Option<Arc<AudioBuffer>>, second: &Arc<AudioBuffer>) -> Project {
    let mut params = defaults(drums::params());
    for pad in 0..2 {
        params[pad_param(pad, VOICE)] = Voice::Sample.value();
        params[pad_param(pad, SUSTAIN)] = 1.0;
    }
    let mut samples = vec![None; drums::PADS];
    samples[0] = first;
    samples[1] = Some(Arc::clone(second));
    let notes = [
        (0.0, FIRST_NOTE + 1),
        (0.0, FIRST_NOTE),
        (1.0, FIRST_NOTE),
        (2.0, FIRST_NOTE),
        (3.0, FIRST_NOTE),
    ];
    song(instrument(InstrumentKind::Drums, params, samples), &notes)
}

/// Start an engine that plays `project`.
fn play(project: &Project) -> (Engine, EngineHandle) {
    let settings = EngineSettings {
        metronome: false,
        ..EngineSettings::default()
    };
    let (mut engine, mut handle) = Engine::new(RATE as f32, &settings);
    engine.set_limiter_enabled(false);
    engine.set_graph(compile(project, RATE));
    handle.send(Command::Play).unwrap();
    (engine, handle)
}

/// Run `blocks` blocks and add the left side to `out`.
fn run(engine: &mut Engine, blocks: usize, out: &mut Vec<f32>) {
    let mut block = [0.0; BLOCK * 2];
    for _ in 0..blocks {
        assert_no_alloc(|| engine.process(&mut block, 2));
        out.extend(block.iter().step_by(2));
    }
}

/// The largest step between two frames.
fn step(wave: &[f32]) -> f32 {
    let steps = wave.windows(2).map(|w| (w[1] - w[0]).abs());
    steps.fold(0.0, f32::max)
}

#[test]
fn a_new_pad_sample_does_not_stop_the_other_pads_or_the_pattern() {
    let second = tone(0.01, 4.0);
    let (old, new) = (tone(0.03, 0.4), tone(0.05, 0.4));
    let (mut engine, mut handle) = play(&drum_song(Some(old), &second));
    let (mut alone, _alone_handle) = play(&drum_song(None, &second));
    let (mut mix, mut rest) = (Vec::new(), Vec::new());
    // The change comes in the middle of the first hit of pad 1.
    run(&mut engine, 30, &mut mix);
    let graph = compile(&drum_song(Some(Arc::clone(&new)), &second), RATE);
    handle.send(Command::SwapGraph(graph)).unwrap();
    run(&mut engine, 270, &mut mix);
    run(&mut alone, 300, &mut rest);
    // Without the other pad, only pad 1 is left.
    let pad: Vec<f32> = mix.iter().zip(&rest).map(|(a, b)| a - b).collect();
    let change = 30 * BLOCK;
    assert!(step(&pad[change - 100..change + 2_000]) < 0.03, "a click");
    let peak = |wave: &[f32]| wave.iter().fold(0.0_f32, |p, x| p.max(x.abs()));
    assert!(
        peak(&pad[change + 1_000..23_000]) < 1e-3,
        "the old hit plays on"
    );
    // Beat 2 at 120 BPM is frame 24 000: the new sample starts there.
    let start = pad[change + 1_000..].iter().position(|x| x.abs() > 2e-3);
    let start = start.unwrap() + change + 1_000;
    assert!(
        (24_000..24_010).contains(&start),
        "the hit starts at {start}"
    );
    let crossings = |wave: &[f32]| {
        wave.windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count()
    };
    // 0.05 radians for each frame are 7.96 cycles in 1000 frames.
    assert!((78..=81).contains(&crossings(&pad[24_000..34_000])));
}

/// A walk over 100 samples: only the sample that plays and the one before it stay.
#[test]
fn a_walk_over_many_samples_frees_the_old_ones() {
    let second = tone(0.01, 4.0);
    let (mut engine, mut handle) = play(&drum_song(None, &second));
    let mut buffers: Vec<Weak<AudioBuffer>> = Vec::new();
    let mut out = Vec::new();
    for n in 0..100 {
        let sample = tone(0.02 + n as f32 * 1e-4, 0.2);
        buffers.push(Arc::downgrade(&sample));
        let graph = compile(&drum_song(Some(sample), &second), RATE);
        handle.send(Command::SwapGraph(graph)).unwrap();
        run(&mut engine, 3, &mut out);
        while let Some(graph) = handle.pop_returned() {
            drop(graph);
        }
        let live = buffers.iter().filter(|b| b.strong_count() > 0).count();
        assert!(live <= 2, "{live} samples in memory after {n}");
    }
}

#[test]
fn a_new_sample_of_the_sampler_fades_the_note_out() {
    let params = defaults(&sounder_dsp::sampler::PARAMS);
    let sampler = |sample| {
        let model = instrument(InstrumentKind::Sampler, params.clone(), vec![Some(sample)]);
        song(model, &[(0.0, 60), (2.0, 60)])
    };
    let (mut engine, mut handle) = play(&sampler(tone(0.03, 2.0)));
    let mut out = Vec::new();
    run(&mut engine, 20, &mut out);
    let graph = compile(&sampler(tone(0.05, 2.0)), RATE);
    handle.send(Command::SwapGraph(graph)).unwrap();
    run(&mut engine, 200, &mut out);
    let change = 20 * BLOCK;
    assert!(step(&out[change - 100..change + 2_000]) < 0.03, "a click");
    assert!(out[change + 1_000..47_000].iter().all(|x| x.abs() < 1e-3));
    assert!(
        out[48_100..50_000].iter().any(|x| x.abs() > 0.1),
        "the next note"
    );
}
