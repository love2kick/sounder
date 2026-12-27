//! The tails after a stop, the sleep of the tracks and the workers.

use sounder_model::ChannelTarget;

use super::*;

/// Run `blocks` blocks of 480 frames from the time `from` (ms). Give the peak of the left side.
fn peak_of_blocks(engine: &mut Engine, from: u64, blocks: u64) -> f32 {
    (0..blocks).fold(0.0f32, |peak, n| {
        let block = block_at(engine, (from + n * 10) * MS);
        block.iter().fold(peak, |p, s| p.max(s.abs()))
    })
}

#[test]
fn a_reverb_tail_rings_out_after_the_stop() {
    use std::sync::Arc;

    use sounder_core::buffer::AudioBuffer;
    use sounder_model::{ClipModel, ClipSource};

    let sine: Vec<f32> = (0..48_000)
        .map(|n| 0.5 * (n as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin())
        .collect();
    let clip = ClipModel {
        source: ClipSource::Memory(Arc::new(AudioBuffer::new(48_000, vec![sine.clone(), sine]))),
        sample_rate: 48_000,
        params: ClipParams::full(48_000, 0.0, SAMPLE_RATE),
    };
    let mut project = sounder_model::Project::new();
    project.add_audio_track("t", None, clip);
    let params = sounder_dsp::param::defaults(&sounder_dsp::effects::reverb::PARAMS);
    project
        .add_device(
            ChannelTarget::Track(TrackId(1)),
            sounder_model::DeviceKind::Reverb,
            params,
        )
        .unwrap();
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_limiter_enabled(false);
    engine.set_graph(crate::graph::compile(&project, 48_000));
    handle.send(Command::Play).unwrap();
    peak_of_blocks(&mut engine, 0, 50);
    handle.send(Command::Stop).unwrap();
    // The clip stops, the reverb of the track goes on.
    assert!(peak_of_blocks(&mut engine, 500, 10) > 1e-3);
    assert!(peak_of_blocks(&mut engine, 600, 30) > 1e-5);
}

/// A return with a delay of one bar and a short click: after the stop all
/// repeats play, with 2 s of silence between them. Then the return sleeps.
#[test]
fn the_repeats_of_a_delay_play_to_their_end_after_the_stop() {
    use sounder_dsp::effects::echo;
    use sounder_model::SendModel;

    let mut project = synth_project();
    let ret = project.add_return("Delay");
    let track = project.track_mut(TrackId(1)).unwrap();
    track.sends = vec![SendModel {
        target: ret,
        level: 1.0,
        pre_fader: false,
    }];
    let mut params = sounder_dsp::param::defaults(&echo::PARAMS);
    params[echo::SYNC] = 7.0;
    params[echo::FEEDBACK] = 0.5;
    params[echo::MIX] = 1.0;
    project
        .add_device(
            ChannelTarget::Return(ret),
            sounder_model::DeviceKind::Delay,
            params,
        )
        .unwrap();
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_limiter_enabled(false);
    engine.set_graph(crate::graph::compile(&project, 48_000));
    handle.send(Command::Play).unwrap();
    let note = |velocity| Command::TrackNote(TrackId(1), 60, velocity);
    handle.send(note(120)).unwrap();
    let dry = peak_of_blocks(&mut engine, 0, 5);
    handle.send(note(0)).unwrap();
    handle.send(Command::Stop).unwrap();
    // One block has 10 ms. The bar has 2 s at 120 BPM.
    let mut last = dry;
    peak_of_blocks(&mut engine, 50, 145);
    for repeat in 1..6 {
        let peak = peak_of_blocks(&mut engine, repeat * 2_000 - 500, 200);
        assert!(peak > 0.2 * last, "repeat {repeat}: {peak} after {last}");
        last = peak;
    }
}

#[test]
fn a_light_project_plays_on_the_audio_thread_only() {
    // D86: the workers spin while the audio thread works. A project that
    // needs a small part of the block gets no gain from them, only cost.
    // Tracks without an instrument cost little also in a debug build.
    let mut project = sounder_model::Project::new();
    for name in ["one", "two", "three"] {
        project.add_midi_track(name, None);
    }
    let pool = Arc::new(crate::WorkerPool::new(2).unwrap());
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    engine.set_worker_pool(Some(Arc::clone(&pool)));
    // The marks of a light project: the block time of a debug build on a
    // busy test machine is not a stable load, so the test sets the marks.
    engine.pool_marks = (f32::INFINITY, f32::INFINITY);
    handle.send(Command::Play).unwrap();
    peak_of_blocks(&mut engine, 0, 100);
    assert_eq!(pool.take_jobs(), 0);
    // Over the high mark the tracks use the workers.
    engine.pool_marks = (-1.0, -2.0);
    peak_of_blocks(&mut engine, 1_000, 10);
    assert!(pool.take_jobs() > 0);
}

#[test]
fn a_heavy_project_uses_the_workers() {
    let mut engine = Engine::new(SAMPLE_RATE, &silent_settings()).0;
    // The load of a block over the high mark turns the pool on, and a
    // load under the low mark turns it off again.
    assert!(!engine.pool_on);
    engine.choose_pool(0.6);
    assert!(engine.pool_on);
    engine.choose_pool(0.4);
    assert!(engine.pool_on);
    engine.choose_pool(0.2);
    assert!(!engine.pool_on);
}

#[test]
fn a_track_with_a_drive_sleeps_after_its_tail() {
    // D86: the filters of a drive decay to a tiny constant (about -230 dB),
    // not to an exact zero, so the track never slept after a stop.
    let mut project = synth_project();
    let params = sounder_dsp::param::defaults(&sounder_dsp::effects::overdrive::PARAMS);
    project
        .add_device(
            ChannelTarget::Track(TrackId(1)),
            sounder_model::DeviceKind::Overdrive,
            params,
        )
        .unwrap();
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_limiter_enabled(false);
    engine.set_graph(crate::graph::compile(&project, 48_000));
    handle
        .send(Command::TrackNote(TrackId(1), 48, 120))
        .unwrap();
    assert!(peak_of_blocks(&mut engine, 0, 50) > 1e-3);
    handle.send(Command::TrackNote(TrackId(1), 48, 0)).unwrap();
    peak_of_blocks(&mut engine, 500, 1_000);
    // Ten seconds later the track sleeps: its output is an exact zero.
    assert_eq!(peak_of_blocks(&mut engine, 10_500, 50), 0.0);
}

#[test]
fn a_pad_click_plays_after_the_tracks_slept() {
    let mut project = synth_project();
    project.track_mut(TrackId(1)).unwrap().armed = false;
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    // Four seconds of a stopped transport: the silent tracks sleep.
    assert_eq!(peak_of_blocks(&mut engine, 0, 400), 0.0);
    handle.send(Command::PadNote(TrackId(1), 60, 100)).unwrap();
    assert!(peak_of_blocks(&mut engine, 4_000, 10) > 0.001);
    // The same for a note of the piano roll.
    handle.send(Command::TrackNote(TrackId(1), 60, 0)).unwrap();
    peak_of_blocks(&mut engine, 4_100, 400);
    handle
        .send(Command::TrackNote(TrackId(1), 64, 100))
        .unwrap();
    assert!(peak_of_blocks(&mut engine, 8_100, 10) > 0.001);
}

#[test]
fn the_preview_and_the_count_in_play_after_a_long_stop() {
    use std::sync::Arc;

    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
    engine.set_graph(crate::graph::compile(&constant_project(&[0.5]), 48_000));
    assert_eq!(peak_of_blocks(&mut engine, 0, 400), 0.0);
    let preview = Arc::new(sounder_core::buffer::AudioBuffer::new(
        SAMPLE_RATE as u32,
        vec![vec![0.5; 4_800]; 2],
    ));
    handle.send(Command::Preview(Some((preview, 0.7)))).unwrap();
    assert!(peak_of_blocks(&mut engine, 4_000, 5) > 0.1);
    handle.send(Command::Preview(None)).unwrap();
    peak_of_blocks(&mut engine, 4_050, 400);
    // The count-in clicks while the transport still stops.
    handle.send(Command::CountIn(1)).unwrap();
    assert!(peak_of_blocks(&mut engine, 8_050, 5) > 0.01);
}

#[test]
fn the_engine_flushes_denormals_on_its_thread() {
    let flushed = std::thread::spawn(|| {
        let (mut engine, _handle) = Engine::new(SAMPLE_RATE, &silent_settings());
        last_stereo_frame(&mut engine, 1);
        sounder_core::denormal::denormals_flushed()
    })
    .join()
    .unwrap();
    if cfg!(any(target_arch = "x86_64", target_arch = "aarch64")) {
        assert!(flushed);
    }
}
