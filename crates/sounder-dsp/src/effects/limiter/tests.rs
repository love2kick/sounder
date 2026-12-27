//! Tests of the limiter.

use super::*;
use crate::analysis::{has_subnormal, peak};
use crate::effects::testing::noise;
use crate::param::defaults;

const RATE: f32 = 48_000.0;

fn limiter(changes: &[(usize, f32)]) -> LimiterEffect {
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    LimiterEffect::new(RATE, &params)
}

fn sine(frames: usize, amplitude: f32) -> Vec<f32> {
    (0..frames)
        .map(|n| amplitude * (n as f32 * 0.05).sin())
        .collect()
}

#[test]
fn loud_signal_never_goes_above_the_ceiling() {
    let mut device = limiter(&[(GAIN, 12.0), (CEILING, -6.0)]);
    let ceiling = db_to_gain(-6.0);
    let out: Vec<f32> = sine(48_000, 0.9)
        .into_iter()
        .map(|x| device.process(x, -x).0)
        .collect();
    assert!(peak(&out) <= ceiling + 1e-6, "{}", peak(&out));
    assert!(peak(&out[24_000..]) > ceiling * 0.95);
    assert!(device.gain_reduction() < -6.0);
    assert!(!has_subnormal(&out));
}

#[test]
fn quiet_signal_passes_after_the_lookahead() {
    let mut device = limiter(&[]);
    let latency = device.latency() as usize;
    assert_eq!(latency, latency_frames());
    let input = sine(2_000, 0.5);
    let out: Vec<f32> = input.iter().map(|x| device.process(*x, *x).0).collect();
    for n in latency..2_000 {
        assert!((out[n] - input[n - latency]).abs() < 1e-6);
    }
}

fn latency_frames() -> usize {
    latency(&defaults(&PARAMS), RATE) as usize
}

#[test]
fn gain_falls_before_a_peak_arrives() {
    let mut device = limiter(&[(CEILING, -12.0)]);
    let latency = device.latency() as usize;
    let mut out = Vec::new();
    for n in 0..4_000 {
        let x = if n >= 1_000 { 1.0 } else { 0.1 };
        out.push(device.process(x, x).0);
    }
    // The step arrives at the output at 1000 + latency: no overshoot there.
    assert!(out[1_000 + latency] <= db_to_gain(-12.0) + 1e-6);
    assert!(
        out[1_000 + latency - 1] < 0.1,
        "the gain fell before the step"
    );
}

/// Give the true peak in dBTP of a stereo signal with the loudness meter.
fn true_peak_db(left: &[f32], right: &[f32]) -> f32 {
    crate::loudness::LoudnessMeter::measure(left, right, RATE).true_peak
}

/// Limit `input` (the same on both channels) with 12 dB of gain and a
/// ceiling of -3 dB. Give the output after the attack.
fn limit_hard(input: &[f32], true_peak: bool) -> Vec<f32> {
    let mode = if true_peak { 1.0 } else { 0.0 };
    let mut device = limiter(&[(GAIN, 12.0), (CEILING, -3.0), (TRUE_PEAK, mode)]);
    let out: Vec<f32> = input.iter().map(|x| device.process(*x, *x).0).collect();
    out[4_800..].to_vec()
}

/// A sine at a quarter of the sample rate with a phase of 45 degrees:
/// each sample is 3 dB under the peak between the samples.
fn quarter_rate_sine(frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|n| 0.5 * (std::f32::consts::FRAC_PI_2 * n as f32 + std::f32::consts::FRAC_PI_4).sin())
        .collect()
}

/// A square wave of 1 kHz: hard edges ring between the samples.
fn square(frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|n| if (n / 24) % 2 == 0 { 0.5 } else { -0.5 })
        .collect()
}

#[test]
fn the_sample_peak_mode_lets_the_true_peak_over_the_ceiling() {
    let out = limit_hard(&quarter_rate_sine(48_000), false);
    assert!(peak(&out) <= db_to_gain(-3.0) + 1e-6);
    assert!(
        true_peak_db(&out, &out) > -1.0,
        "{}",
        true_peak_db(&out, &out)
    );
}

#[test]
fn the_true_peak_mode_keeps_the_true_peak_under_the_ceiling() {
    for (name, input) in [
        ("sine at fs/4", quarter_rate_sine(48_000)),
        ("square", square(48_000)),
    ] {
        let out = limit_hard(&input, true);
        let tp = true_peak_db(&out, &out);
        assert!(tp <= -3.0 + 0.05, "{name}: {tp} dBTP");
        // The limiter still works hard: the output is near the ceiling.
        assert!(tp > -5.0, "{name}: {tp} dBTP");
    }
}

#[test]
fn the_true_peak_mode_adds_the_filter_delay_to_the_latency() {
    let device = limiter(&[(TRUE_PEAK, 1.0)]);
    assert_eq!(
        device.latency() as usize,
        latency_frames() + TRUE_PEAK_DELAY
    );
    let mut device = limiter(&[(TRUE_PEAK, 1.0)]);
    let latency = device.latency() as usize;
    let input = sine(2_000, 0.2);
    let out: Vec<f32> = input.iter().map(|x| device.process(*x, *x).0).collect();
    for n in latency..2_000 {
        assert!((out[n] - input[n - latency]).abs() < 1e-6);
    }
}

#[test]
fn lookahead_change_is_ignored_by_a_running_device() {
    let mut device = limiter(&[]);
    let before = device.latency();
    device.set_param(LOOKAHEAD, 0.01);
    assert_eq!(device.latency(), before);
    assert_eq!(latency(&[0.0, 0.0, 0.1, 0.01], RATE), 480);
}

/// A burst of noise in quiet noise, on both sides.
fn bursts(frames: usize) -> Vec<(f32, f32)> {
    let mut sound = noise(frames, 0.9);
    for (n, frame) in sound.iter_mut().enumerate() {
        let level = if n / 5_000 % 3 == 1 { 1.0 } else { 0.1 };
        *frame = (frame.0 * level, frame.1 * level);
    }
    sound
}

/// The picture and the loudness change no sample, and they start and end at any time.
#[test]
fn the_trace_does_not_change_the_sound() {
    for mode in [0.0, 1.0] {
        let changes = [(GAIN, 9.0), (CEILING, -2.0), (TRUE_PEAK, mode)];
        let (mut plain, mut traced) = (limiter(&changes), limiter(&changes));
        for (n, part) in bursts(60_000).chunks(256).enumerate() {
            if n % 40 == 5 {
                traced.set_traced(n % 80 == 5);
            }
            if n % 60 == 30 {
                for device in [&mut plain, &mut traced] {
                    device.set_param(CEILING, -(n as f32) / 20.0);
                }
            }
            if n == 90 {
                traced.reset_loudness();
            }
            let (mut a, mut b) = (part.to_vec(), part.to_vec());
            plain.process_frames(&mut a);
            traced.process_frames(&mut b);
            assert!(a == b, "part {n}, true peak {mode}");
            assert!(plain.take_trace(0.1).is_none());
        }
    }
}

/// The point has the sound before the cut and the output at the same frame,
/// also with a long lookahead.
#[test]
fn the_trace_has_the_level_before_and_after_the_cut() {
    for lookahead in [0.0005, 0.01] {
        let mut device = limiter(&[(GAIN, 6.0), (CEILING, -4.0), (LOOKAHEAD, lookahead)]);
        device.set_traced(true);
        // One peak of -6 dB, and 6 dB of gain: 4 dB are over the ceiling.
        let mut frames = vec![(0.0, 0.0); 4_800];
        frames[100] = (db_to_gain(-6.0), -0.1);
        device.process_frames(&mut frames);
        let point = device.take_trace(0.1).unwrap();
        assert_eq!(point.seconds, 0.1);
        assert!(point.level.abs() < 0.01, "{point:?}");
        assert!((point.output + 4.0).abs() < 0.01, "{point:?}");
        assert!((point.reduction + 4.0).abs() < 0.02, "{point:?}");
        // The next time is silent.
        device.process_frames(&mut frames[4_000..]);
        let next = device.take_trace(0.1).unwrap();
        assert_eq!(
            (next.level, next.output, next.reduction),
            (-120.0, -120.0, 0.0)
        );
    }
}

/// The loudness is the one of the output from the start of the trace. Without a
/// panel there is none.
#[test]
fn the_loudness_is_the_one_of_the_output_while_a_panel_shows_it() {
    let mut device = limiter(&[(GAIN, 6.0), (CEILING, -6.0)]);
    device.process_frames(&mut noise(48_000, 1.0));
    assert_eq!(device.loudness(), None);
    let check = |device: &mut LimiterEffect| {
        let mut frames = noise(4 * 48_000, 0.3);
        for part in frames.chunks_mut(300) {
            device.process_frames(part);
        }
        let (left, right): (Vec<_>, Vec<_>) = frames.into_iter().unzip();
        let wanted = LoudnessMeter::measure(&left, &right, RATE);
        assert!(wanted.short_term.is_finite());
        assert_eq!(device.loudness(), Some(wanted));
    };
    device.set_traced(true);
    assert_eq!(device.loudness(), Some(Loudness::default()));
    check(&mut device);
    device.reset_loudness();
    check(&mut device);
    device.set_traced(false);
    assert_eq!(device.loudness(), None);
    // A panel that comes again starts again.
    device.set_traced(true);
    check(&mut device);
}
