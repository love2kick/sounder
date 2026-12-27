use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;
use sounder_core::stream::StreamCache;
use sounder_core::time::{TempoMap, TimeSignature};

use super::*;
use crate::transport::{LoopRange, Transport};

/// At 48 kHz and 120 BPM, one tick is exactly 25 samples.
const SAMPLE_RATE: f32 = 48_000.0;

fn transport() -> Transport {
    Transport::new(
        TempoMap::new(f64::from(SAMPLE_RATE), 120.0),
        TimeSignature::default(),
        LoopRange::new(0.0, 3840.0).unwrap(),
        false,
    )
}

fn frame_of(transport: &Transport) -> TransportFrame {
    TransportFrame {
        playing: transport.is_playing(),
        position: transport.position(),
        generation: transport.generation(),
        samples_per_tick: transport.samples_per_tick(),
        loop_start: transport.active_loop_start(),
        read_ahead: 0.0,
        tempo_generation: transport.tempo_generation(),
    }
}

/// Run the player and the transport for `samples` samples. Give the left channel.
fn run(player: &mut ClipPlayer, transport: &mut Transport, samples: usize) -> Vec<f32> {
    (0..samples)
        .map(|_| {
            let out = player.next_frame(&frame_of(transport));
            transport.step();
            out.0
        })
        .collect()
}

fn memory(samples: Vec<f32>) -> ClipSource {
    ClipSource::Memory(Arc::new(AudioBuffer::new(48_000, vec![samples])))
}

fn no_fades(params: ClipParams) -> ClipParams {
    ClipParams {
        fade_in: 0,
        fade_out: 0,
        seam_fade: 0,
        ..params
    }
}

fn max_step(samples: &[f32]) -> f32 {
    samples
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

#[test]
fn plays_content_at_clip_position() {
    let params = no_fades(ClipParams::full(10_000, 960.0, SAMPLE_RATE));
    let mut player = ClipPlayer::new(memory(vec![0.5; 10_000]), params, SAMPLE_RATE);
    let mut t = transport();
    t.play();
    let out = run(&mut player, &mut t, 40_000);
    // The clip starts at tick 960: sample 24000.
    assert_eq!(out[23_999], 0.0);
    assert_eq!(out[24_000], 0.5);
    assert_eq!(out[33_999], 0.5);
    assert_eq!(out[34_000], 0.0);
}

#[test]
fn a_jump_into_a_clip_after_a_tempo_change_uses_the_tempo_map() {
    // A ramp: the content value is its frame number.
    let content: Vec<f32> = (0..200_000).map(|i| i as f32).collect();
    let params = no_fades(ClipParams::full(200_000, 0.0, SAMPLE_RATE));
    let mut player = ClipPlayer::new(memory(content), params, SAMPLE_RATE);
    // 120 BPM up to tick 960 (24000 samples), then 60 BPM (50 samples a tick).
    let map = sounder_core::time::TempoTimeline::new(
        f64::from(SAMPLE_RATE),
        120.0,
        TimeSignature::default(),
        &[(960.0, 60.0)],
        &[],
    );
    player.set_tempo_timeline(Some(Arc::new(map.clone())));
    let mut t = transport();
    t.set_changes(map.changes());
    t.locate(1_920.0);
    t.play();
    let out = run(&mut player, &mut t, 2_000);
    // Tick 1920: 24000 samples to tick 960, then 960 ticks of 50 samples.
    assert_eq!(out[1_999], 72_000.0 + 1_999.0);
}

/// A player of a ramp from tick 0: the content value is its frame number.
fn ramp_player() -> ClipPlayer {
    let content: Vec<f32> = (0..400_000).map(|i| i as f32).collect();
    let params = no_fades(ClipParams::full(400_000, 0.0, SAMPLE_RATE));
    ClipPlayer::new(memory(content), params, SAMPLE_RATE)
}

#[test]
fn tempo_change_does_not_move_a_clip_without_warp() {
    let mut player = ramp_player();
    let mut t = transport();
    t.play();
    run(&mut player, &mut t, 96_000);
    t.set_tempo(140.0);
    assert_eq!(run(&mut player, &mut t, 2), [96_000.0, 96_001.0]);
}

/// The most frames that a grain of the stretch reads away from the grid at `speed`.
fn stretch_bound(speed: f64) -> f32 {
    (HOP as f64 * (speed - 1.0).abs()) as f32 + SEARCH as f32 + 1.0
}

#[test]
fn warped_clip_follows_the_tempo_before_the_render() {
    // The render is for 120 BPM: 25 frames for each tick.
    let mut player = ramp_player();
    player.set_render_tempo(Some(120.0), false);
    let mut t = transport();
    t.play();
    run(&mut player, &mut t, 24_000);
    t.set_tempo(140.0);
    let out = run(&mut player, &mut t, 12_000);
    // At 140 BPM a tick is 21.43 samples: the grid moves 7/6 frames for
    // each sample, and the grains read near the grid.
    let speed = 140.0 / 120.0;
    let grid = 24_000.0 + 12_000.0 * speed;
    assert!((player.current.frame as f64 - grid).abs() < 1.0);
    for (n, value) in out.iter().enumerate() {
        let grid = 24_000.0 + n as f32 * speed as f32;
        assert!(
            (value - grid).abs() < stretch_bound(speed),
            "sample {n}: {value}, grid {grid}"
        );
    }
}

#[test]
fn warped_clip_in_the_repitch_mode_reads_faster() {
    let mut player = ramp_player();
    player.set_render_tempo(Some(120.0), true);
    let mut t = transport();
    t.play();
    run(&mut player, &mut t, 24_000);
    t.set_tempo(140.0);
    let out = run(&mut player, &mut t, 1_200);
    // At 140 BPM a tick is 21.43 samples: the player reads 7/6 frames for each sample.
    assert!(max_step(&out) < 1.2, "{}", max_step(&out));
    let expected = 24_000.0 + 1_199.0 * 140.0 / 120.0;
    assert!((out[1_199] - expected).abs() < 1.0, "{}", out[1_199]);
}

#[test]
fn nudge_does_not_move_a_warped_clip() {
    let mut player = ramp_player();
    player.set_render_tempo(Some(120.0), false);
    let mut t = transport();
    t.play();
    run(&mut player, &mut t, 48_000);
    // The nudge plays 3 % faster for a moment, then the set tempo comes back.
    t.set_tempo(120.0 * 1.03);
    let out = run(&mut player, &mut t, 4_800);
    assert!(player.current.stretch.is_some());
    let bound = stretch_bound(1.03);
    assert!(
        out.iter()
            .all(|v| (v - out[0]).abs() < 4_800.0 * 1.03 + bound)
    );
    t.set_tempo(120.0);
    // Two hops later the voice reads directly on the grid again.
    let out = run(&mut player, &mut t, 2 * HOP + 100);
    assert!(player.current.stretch.is_none());
    // The clip is on the grid: its frame is the tick position at 25 frames a tick.
    let position = t.position() - 1.0 / 25.0;
    assert!((out.last().unwrap() - (position * 25.0) as f32).abs() < 1.0);
}

/// A player of a 440 Hz sine of 4 s from `source` with a render for 120 BPM.
fn sine_player(source: ClipSource) -> ClipPlayer {
    let params = no_fades(ClipParams {
        looped: true,
        loop_length: 7_680.0,
        ..ClipParams::full(192_000, 0.0, SAMPLE_RATE)
    });
    let mut player = ClipPlayer::new(source, params, SAMPLE_RATE);
    player.set_render_tempo(Some(120.0), false);
    player
}

fn sine_samples() -> Vec<f32> {
    (0..192_000)
        .map(|n| (std::f32::consts::TAU * 440.0 * n as f32 / SAMPLE_RATE).sin() * 0.5)
        .collect()
}

/// Give the frequency in Hz from the rising zero crossings.
fn frequency(samples: &[f32]) -> f64 {
    let rising: Vec<usize> = (1..samples.len())
        .filter(|&i| samples[i - 1] < 0.0 && samples[i] >= 0.0)
        .collect();
    let (first, last) = (rising[0], rising[rising.len() - 1]);
    (rising.len() - 1) as f64 * f64::from(SAMPLE_RATE) / (last - first) as f64
}

#[test]
fn a_streamed_warped_clip_keeps_its_pitch() {
    // D51: a clip that streams from disk gets no render: it stretches all the time.
    let cache = Arc::new(StreamCache::new(1, 192_000, 64));
    let sine = sine_samples();
    for (chunk, part) in sine.chunks(STREAM_CHUNK_FRAMES).enumerate() {
        let mut data = part.to_vec();
        data.resize(STREAM_CHUNK_FRAMES, 0.0);
        cache.write_chunk(chunk % 64, chunk as u64, &data);
    }
    let mut player = sine_player(ClipSource::Stream(cache));
    let mut t = transport();
    t.set_tempo(140.0);
    t.play();
    let out = run(&mut player, &mut t, 48_000);
    let hz = frequency(&out[4_800..]);
    assert!((hz - 440.0).abs() < 4.4, "{hz} Hz");
}

#[test]
fn a_new_render_crossfades_from_the_old_render() {
    let sine = sine_samples();
    let mut old = sine_player(memory(sine.clone()));
    let mut t = transport();
    t.set_tempo(140.0);
    t.play();
    let mut out = run(&mut old, &mut t, 20_000);
    // The render for 140 BPM: the same sine, other data.
    let mut new = sine_player(memory(sine));
    new.set_render_tempo(Some(140.0), false);
    new.take_state_from(&old);
    out.extend(run(&mut new, &mut t, 4_000));
    // A 440 Hz sine of amplitude 0.5 moves at most 0.029 for each sample.
    let step = max_step(&out[4_800..]);
    assert!(step < 0.06, "a step of {step} at the swap");
}

#[test]
fn a_second_swap_during_the_crossfade_keeps_the_old_render() {
    // Play a render swap and give the 1000 samples 5 ms after it, with a
    // second graph swap at that time (another clip got its render) or not.
    let play = |second_swap: bool| {
        let sine = sine_samples();
        let mut old = sine_player(memory(sine.clone()));
        let mut t = transport();
        t.set_tempo(140.0);
        t.play();
        run(&mut old, &mut t, 20_000);
        let render = memory(sine);
        let mut new = sine_player(render.clone());
        new.set_render_tempo(Some(140.0), false);
        new.take_state_from(&old);
        run(&mut new, &mut t, 240);
        if second_swap {
            // The same data: the player continues with the fade of the old render.
            let mut again = sine_player(render);
            again.set_render_tempo(Some(140.0), false);
            again.take_state_from(&new);
            new = again;
        }
        run(&mut new, &mut t, 1_000)
    };
    let (kept, swapped) = (play(false), play(true));
    let difference = kept
        .iter()
        .zip(&swapped)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(
        difference < 1e-6,
        "the second swap changed the output by {difference}"
    );
}

#[test]
fn a_looped_clip_ends_on_the_tempo_map() {
    let params = no_fades(ClipParams {
        looped: true,
        loop_length: 1_920.0,
        ..ClipParams::full(10_000, 0.0, SAMPLE_RATE)
    });
    let mut player = ClipPlayer::new(memory(vec![0.5; 10_000]), params, SAMPLE_RATE);
    // 120 BPM up to tick 960 (24000 samples), then 60 BPM: 48000 samples more.
    let map = sounder_core::time::TempoTimeline::new(
        f64::from(SAMPLE_RATE),
        120.0,
        TimeSignature::default(),
        &[(960.0, 60.0)],
        &[],
    );
    player.set_tempo_timeline(Some(Arc::new(map.clone())));
    let mut t = transport();
    t.set_changes(map.changes());
    t.play();
    let out = run(&mut player, &mut t, 80_000);
    assert_eq!(out[71_999], 0.5);
    assert_eq!(out[72_000], 0.0);
}

#[test]
fn clip_fades_start_and_end_at_zero() {
    // The clip starts at tick 20 (sample 500): the declick ramp of the play start ends before.
    let params = ClipParams {
        fade_in: 100,
        fade_out: 100,
        ..ClipParams::full(1_000, 20.0, SAMPLE_RATE)
    };
    let mut player = ClipPlayer::new(memory(vec![1.0; 1_000]), params, SAMPLE_RATE);
    let mut t = transport();
    t.play();
    let out = run(&mut player, &mut t, 2_000);
    let clip = &out[500..1_500];
    assert_eq!(clip[0], 0.0);
    assert!((clip[50] - 0.5).abs() < 1e-6);
    assert_eq!(clip[500], 1.0);
    assert_eq!(clip[999], 0.0);
}

#[test]
fn looped_clip_repeats_content() {
    let content: Vec<f32> = (0..100).map(|n| n as f32 / 100.0).collect();
    let params = no_fades(ClipParams {
        looped: true,
        loop_length: 40.0, // 1000 samples
        ..ClipParams::full(100, 0.0, SAMPLE_RATE)
    });
    let mut player = ClipPlayer::new(memory(content.clone()), params, SAMPLE_RATE);
    let mut t = transport();
    t.play();
    let out = run(&mut player, &mut t, 1_200);
    // Skip the declick ramp at the start of play.
    for n in 300..1_000 {
        assert_eq!(out[n], content[n % 100], "sample {n}");
    }
    assert!(out[1_000..].iter().all(|&s| s == 0.0));
}

#[test]
fn reverse_plays_content_backwards() {
    let content: Vec<f32> = (0..100).map(|n| n as f32 / 100.0).collect();
    let params = no_fades(ClipParams {
        source_start: 10,
        source_end: 90,
        reverse: true,
        ..ClipParams::full(100, 20.0, SAMPLE_RATE)
    });
    let mut player = ClipPlayer::new(memory(content), params, SAMPLE_RATE);
    let mut t = transport();
    t.play();
    let out = run(&mut player, &mut t, 700);
    // The clip starts at sample 500 with the last content frame (89).
    assert_eq!(out[500], 0.89);
    assert_eq!(out[579], 0.10);
    assert_eq!(out[580], 0.0);
}

#[test]
fn loop_seam_crossfades_into_pre_roll() {
    // A ramp: the jump at the seam from 0.99 back to 0.20 is large without a crossfade.
    let content: Vec<f32> = (0..100).map(|n| n as f32 / 100.0).collect();
    let params = ClipParams {
        source_start: 20,
        looped: true,
        loop_length: 40.0,
        seam_fade: 10,
        ..no_fades(ClipParams::full(100, 0.0, SAMPLE_RATE))
    };
    let mut player = ClipPlayer::new(memory(content.clone()), params, SAMPLE_RATE);
    let mut t = transport();
    t.play();
    let out = run(&mut player, &mut t, 1_000);
    // At the seam the pre-roll (frames 10 to 19) joins the content start (frame 20).
    assert!(
        max_step(&out[300..900]) < 0.1,
        "{}",
        max_step(&out[300..900])
    );
    assert_eq!(out[400], content[20]);

    // Without pre-roll the seam plays as it is.
    let params = ClipParams {
        source_start: 0,
        ..params
    };
    let mut player = ClipPlayer::new(memory(content.clone()), params, SAMPLE_RATE);
    let mut t = transport();
    t.play();
    let out = run(&mut player, &mut t, 1_000);
    assert_eq!(out[399], content[99]);
    assert_eq!(out[400], content[0]);
}

#[test]
fn looped_clip_starts_at_loop_offset() {
    let content: Vec<f32> = (0..100).map(|n| n as f32 / 100.0).collect();
    let params = no_fades(ClipParams {
        looped: true,
        loop_length: 40.0,
        loop_offset: 30,
        ..ClipParams::full(100, 0.0, SAMPLE_RATE)
    });
    let mut player = ClipPlayer::new(memory(content.clone()), params, SAMPLE_RATE);
    let mut t = transport();
    t.play();
    let out = run(&mut player, &mut t, 1_000);
    for n in 300..1_000 {
        assert_eq!(out[n], content[(n + 30) % 100], "sample {n}");
    }
}

#[test]
fn stop_fades_out_without_click() {
    let sine: Vec<f32> = (0..48_000).map(|n| (n as f32 * 0.05).sin()).collect();
    let params = ClipParams::full(48_000, 0.0, SAMPLE_RATE);
    let mut player = ClipPlayer::new(memory(sine), params, SAMPLE_RATE);
    let mut t = transport();
    t.play();
    let mut out = run(&mut player, &mut t, 10_000);
    t.stop();
    out.extend(run(&mut player, &mut t, 1_000));
    // The sine moves at most 0.05 for each sample.
    assert!(max_step(&out) < 0.06);
    assert!(out[10_500..].iter().all(|&s| s == 0.0));
}

#[test]
fn locate_crossfades_to_new_position() {
    let sine: Vec<f32> = (0..96_000).map(|n| (n as f32 * 0.01).sin()).collect();
    let params = ClipParams::full(96_000, 0.0, SAMPLE_RATE);
    let mut player = ClipPlayer::new(memory(sine.clone()), params, SAMPLE_RATE);
    let mut t = transport();
    t.play();
    let mut out = run(&mut player, &mut t, 10_000);
    t.locate(1_000.0); // sample 25000
    out.extend(run(&mut player, &mut t, 2_000));
    assert!(max_step(&out) < 0.02);
    // After the crossfade, the output is the content at the new position.
    assert_eq!(out[11_000], sine[26_000]);
}

#[test]
fn new_anchor_at_same_position_has_no_crossfade() {
    let params = no_fades(ClipParams::full(48_000, 0.0, SAMPLE_RATE));
    let mut player = ClipPlayer::new(memory(vec![0.5; 48_000]), params, SAMPLE_RATE);
    let mut t = transport();
    t.play();
    run(&mut player, &mut t, 1_000);
    t.set_loop_enabled(true); // a new anchor at the same position
    let out = run(&mut player, &mut t, 100);
    assert!(out.iter().all(|&s| s == 0.5));
}

#[test]
fn stream_source_is_silent_until_chunk_is_loaded() {
    let cache = Arc::new(StreamCache::new(1, 1_000, 2));
    let source = ClipSource::Stream(Arc::clone(&cache));
    let params = no_fades(ClipParams::full(1_000, 0.0, SAMPLE_RATE));
    let mut player = ClipPlayer::new(source, params, SAMPLE_RATE);
    assert_eq!(cache.hint(StreamHint::Start), Some(0));

    let mut t = transport();
    t.play();
    let out = run(&mut player, &mut t, 500);
    assert!(out.iter().all(|&s| s == 0.0));
    assert!(cache.misses() > 0);
    assert_eq!(cache.hint(StreamHint::Play), Some(0));

    cache.write_chunk(0, 0, &[0.25; 1_000]);
    let out = run(&mut player, &mut t, 100);
    assert!(out.iter().all(|&s| s == 0.25));
}

#[test]
fn loop_hint_points_to_loop_start_in_clip() {
    let cache = Arc::new(StreamCache::new(1, 48_000 * 10, 2));
    let source = ClipSource::Stream(Arc::clone(&cache));
    let params = ClipParams::full(48_000 * 10, 0.0, SAMPLE_RATE);
    let mut player = ClipPlayer::new(source, params, SAMPLE_RATE);

    let mut t = transport();
    t.set_loop_range(LoopRange::new(3_840.0 * 4.0, 3_840.0 * 5.0).unwrap()); // 8 s
    t.set_loop_enabled(true);
    t.play();
    run(&mut player, &mut t, 1);
    assert_eq!(
        cache.hint(StreamHint::Loop),
        Some(48_000 * 8 / STREAM_CHUNK_FRAMES as u64)
    );
}

#[test]
fn source_range_is_clamped() {
    let params = ClipParams {
        source_start: 50,
        source_end: 5_000,
        ..ClipParams::full(100, 0.0, SAMPLE_RATE)
    };
    let player = ClipPlayer::new(memory(vec![0.0; 100]), params, SAMPLE_RATE);
    assert_eq!(player.params().source_end, 100);
    assert_eq!(player.params().source_start, 50);
}
