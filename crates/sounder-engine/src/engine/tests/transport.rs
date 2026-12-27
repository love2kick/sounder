//! The start, the stop, the metronome, the test tone and the commands of the engine.

use sounder_core::buffer::AudioBuffer;

use super::*;

/// Give settings with the tone on and the metronome off.
fn tone(frequency: f32, volume: f32) -> EngineSettings {
    EngineSettings {
        tone: ToneParams { frequency, volume },
        metronome: false,
        ..EngineSettings::default()
    }
}

/// Give settings with the tone off and the metronome on.
fn metronome_only() -> EngineSettings {
    EngineSettings::default()
}

fn rising_zero_crossings(samples: &[f32]) -> usize {
    samples
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count()
}

/// Give the start samples of the sound bursts: the first non-zero sample after silence.
fn burst_starts(samples: &[f32]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut silent_for = usize::MAX;
    for (n, &s) in samples.iter().enumerate() {
        if s == 0.0 {
            silent_for = silent_for.saturating_add(1);
        } else {
            // A sine crosses 0 in a click, so require a long silence before a new burst.
            if silent_for > 100 {
                starts.push(n);
            }
            silent_for = 0;
        }
    }
    starts
}

/// Give the peak of channels `channels` of an interleaved block.
fn channel_peak(block: &[f32], channels: usize, channel: usize) -> f32 {
    block
        .iter()
        .skip(channel)
        .step_by(channels)
        .fold(0.0_f32, |peak, s| peak.max(s.abs()))
}

#[test]
fn the_cue_output_takes_the_preview_on_channels_3_and_4() {
    let quiet = EngineSettings {
        metronome: false,
        ..EngineSettings::default()
    };
    let preview = Arc::new(AudioBuffer::new(
        SAMPLE_RATE as u32,
        vec![vec![0.5; BLOCK_FRAMES * 8]; 2],
    ));
    // Cue on with a 4-channel device: the preview is on 3 and 4 only.
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &quiet);
    handle.send(Command::SetCue(Some(0.5))).unwrap();
    handle
        .send(Command::Preview(Some((Arc::clone(&preview), 0.7))))
        .unwrap();
    let mut block = vec![0.0; BLOCK_FRAMES * 4];
    engine.process(&mut block, 4);
    engine.process(&mut block, 4);
    assert_eq!(channel_peak(&block, 4, 0), 0.0);
    assert_eq!(channel_peak(&block, 4, 1), 0.0);
    // The preview gain is 0.7, the cue gain 0.5.
    assert!((channel_peak(&block, 4, 2) - 0.175).abs() < 1e-3);
    assert!((channel_peak(&block, 4, 3) - 0.175).abs() < 1e-3);

    // Cue on with a stereo device: the preview stays in the master.
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &quiet);
    handle.send(Command::SetCue(Some(0.5))).unwrap();
    handle
        .send(Command::Preview(Some((Arc::clone(&preview), 0.7))))
        .unwrap();
    let mut block = vec![0.0; BLOCK_FRAMES * 2];
    engine.process(&mut block, 2);
    engine.process(&mut block, 2);
    assert!(channel_peak(&block, 2, 0) > 0.3);

    // Cue off with a 4-channel device: the preview is in the master, 3 and 4 are silent.
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &quiet);
    handle.send(Command::Preview(Some((preview, 0.7)))).unwrap();
    let mut block = vec![0.0; BLOCK_FRAMES * 4];
    engine.process(&mut block, 4);
    engine.process(&mut block, 4);
    assert!(channel_peak(&block, 4, 0) > 0.3);
    assert_eq!(channel_peak(&block, 4, 2), 0.0);
}

#[test]
fn writes_same_signal_to_all_channels() {
    let (mut engine, _handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 0.25));
    let mut block = vec![0.0; BLOCK_FRAMES * 2];
    engine.process(&mut block, 2);
    for [left, right] in block.as_chunks::<2>().0 {
        assert_eq!(left, right);
    }
}

#[test]
fn tone_is_off_by_default() {
    let settings = EngineSettings {
        metronome: false,
        ..EngineSettings::default()
    };
    let (mut engine, _handle) = Engine::new(SAMPLE_RATE, &settings);
    assert!(render(&mut engine, 1, 4).iter().all(|&s| s == 0.0));
}

#[test]
fn starts_with_fade_in() {
    let (mut engine, _handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 0.25));
    let samples = render(&mut engine, 1, 1);
    assert_eq!(samples[0], 0.0);
    assert!(max_step(&samples) < 0.02);
}

#[test]
fn sends_status_for_each_block() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 0.5));
    render(&mut engine, 1, 10);

    let statuses = statuses(&mut handle);
    assert_eq!(statuses.len(), 10);
    let last = statuses[statuses.len() - 1];
    assert!((last.peak - 0.5).abs() < 0.01, "last peak: {}", last.peak);
    assert!(!last.playing);
    assert_eq!(last.position, 0.0);
}

#[test]
fn frequency_command_changes_pitch() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 0.25));
    handle.send(Command::SetFrequency(1_000.0)).unwrap();
    render(&mut engine, 1, 10); // let the ramp end
    let one_second = render(&mut engine, 1, SAMPLE_RATE as usize / BLOCK_FRAMES);
    let cycles = rising_zero_crossings(&one_second);
    // The rendered length is a bit shorter than one second.
    assert!((990..=1_001).contains(&cycles), "cycles: {cycles}");
}

#[test]
fn volume_change_has_no_click() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 1.0));
    render(&mut engine, 1, 10);
    handle.send(Command::SetVolume(0.0)).unwrap();
    let samples = render(&mut engine, 1, 10);
    // A full-scale 440 Hz sine moves at most 2 * pi * 440 / 48000 = 0.058 for each sample.
    assert!(max_step(&samples) < 0.06);
    assert_eq!(samples[samples.len() - 1], 0.0);
}

#[test]
fn clamps_command_values() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &tone(440.0, 0.25));
    handle.send(Command::SetFrequency(1.0e9)).unwrap();
    handle.send(Command::SetVolume(7.0)).unwrap();
    engine.process(&mut [0.0; 4], 1);
    assert_eq!(engine.frequency.target(), MAX_FREQUENCY);
    assert_eq!(engine.volume.target(), 1.0);
}

#[test]
fn frequency_stays_below_nyquist() {
    let (mut engine, mut handle) = Engine::new(22_050.0, &tone(440.0, 0.25));
    handle.send(Command::SetFrequency(MAX_FREQUENCY)).unwrap();
    engine.process(&mut [0.0; 4], 1);
    assert!(engine.frequency.target() < 22_050.0 / 2.0);
}

#[test]
fn full_command_queue_gives_command_back() {
    let (_engine, mut handle) = Engine::new(SAMPLE_RATE, &EngineSettings::default());
    for _ in 0..COMMAND_QUEUE_CAPACITY {
        handle.send(Command::SetVolume(0.1)).unwrap();
    }
    assert!(matches!(
        handle.send(Command::SetVolume(0.2)),
        Err(Command::SetVolume(v)) if v == 0.2
    ));
}

#[test]
fn stopped_transport_is_silent() {
    let (mut engine, _handle) = Engine::new(SAMPLE_RATE, &metronome_only());
    assert!(render(&mut engine, 1, 200).iter().all(|&s| s == 0.0));
}

#[test]
fn metronome_clicks_on_each_beat() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &metronome_only());
    handle.send(Command::Play).unwrap();
    // 120 BPM: one beat each 24000 samples. 400 blocks are 102400 samples: 5 beats.
    // A click starts with sin(0) = 0, so the first non-zero sample is one after the beat.
    let samples = render(&mut engine, 1, 400);
    assert_eq!(burst_starts(&samples), [1, 24_001, 48_001, 72_001, 96_001]);
}

#[test]
fn count_in_clicks_then_starts_play_on_the_bar() {
    let mut settings = metronome_only();
    settings.metronome = false;
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
    handle.send(Command::CountIn(1)).unwrap();
    // One bar of 4/4 at 120 BPM is 96000 samples: 4 clicks, then play.
    let samples = render(&mut engine, 1, 400);
    assert_eq!(burst_starts(&samples), [1, 24_001, 48_001, 72_001]);
    let mut playing_at = None;
    while let Some(status) = handle.pop_status() {
        if let Status::Block(block) = status
            && block.playing
            && playing_at.is_none()
        {
            playing_at = Some(block.position);
        }
    }
    assert!(
        playing_at.is_some(),
        "the transport plays after the count-in"
    );
}

#[test]
fn first_beat_of_bar_is_louder() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &metronome_only());
    handle.send(Command::Play).unwrap();
    let samples = render(&mut engine, 1, 200);
    let peak = |range: &[f32]| range.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    assert!(peak(&samples[..2_000]) > peak(&samples[24_000..26_000]) * 1.3);
}

#[test]
fn metronome_off_is_silent() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &metronome_only());
    handle.send(Command::SetMetronome(false)).unwrap();
    handle.send(Command::Play).unwrap();
    assert!(render(&mut engine, 1, 200).iter().all(|&s| s == 0.0));
}

#[test]
fn status_reports_play_position() {
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &metronome_only());
    handle.send(Command::SetTempo(60.0)).unwrap();
    handle.send(Command::Play).unwrap();
    render(&mut engine, 1, 375); // 96000 samples: two seconds, two quarter notes at 60 BPM
    let last = statuses(&mut handle).pop().unwrap();
    assert!(last.playing);
    assert!(
        (last.position - 1_920.0).abs() < 1e-6,
        "position: {}",
        last.position
    );
}

#[test]
fn new_engine_continues_from_settings() {
    let settings = EngineSettings {
        position: 960.0 * 3.0,
        playing: true,
        ..metronome_only()
    };
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &settings);
    render(&mut engine, 1, 1);
    let last = statuses(&mut handle).pop().unwrap();
    assert!(last.playing);
    assert!(last.position > 960.0 * 3.0);
}

#[test]
fn a_stopped_engine_wakes_the_window_only_for_news() {
    let mut project = synth_project();
    project.track_mut(TrackId(1)).unwrap().armed = false;
    let (mut engine, mut handle) = Engine::new(SAMPLE_RATE, &silent_settings());
    engine.set_graph(crate::graph::compile(&project, 48_000));
    let wake = Wake::new();
    engine.set_wake(wake.clone());
    fn run(engine: &mut Engine, handle: &mut EngineHandle, from: u64, blocks: u64) {
        for n in from..from + blocks {
            block_at(engine, n * 10 * MS);
            while handle.pop_status().is_some() {}
        }
    }
    // The first blocks report the session state of the new graph: news.
    run(&mut engine, &mut handle, 1, 5);
    let start = wake.count();
    // Two seconds of silence while the transport stops: no wake.
    run(&mut engine, &mut handle, 6, 200);
    assert_eq!(
        wake.count(),
        start,
        "a silent stopped engine woke the window"
    );
    // A pad note makes sound: the meters and the instrument wake the window.
    handle.send(Command::PadNote(TrackId(1), 60, 100)).unwrap();
    run(&mut engine, &mut handle, 206, 20);
    let after_note = wake.count();
    assert!(after_note > start, "a note did not wake the window");
    // A play start wakes it once. While the transport plays, the window
    // draws at its own rate: no more wakes for the meters.
    handle.send(Command::PadNote(TrackId(1), 60, 0)).unwrap();
    handle.send(Command::Play).unwrap();
    run(&mut engine, &mut handle, 226, 5);
    let after_play = wake.count();
    assert!(
        after_play > after_note,
        "the play start did not wake the window"
    );
    run(&mut engine, &mut handle, 231, 100);
    assert_eq!(wake.count(), after_play, "the meters woke a playing window");
}
