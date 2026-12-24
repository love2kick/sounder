//! Tests of the delay: its sound, its pictures and its changes.

use super::*;
use crate::analysis::has_subnormal;
use crate::effects::testing::{clicks, noise, sine, step};
use crate::param::defaults;

mod changes;
mod golden;
mod pictures;
mod sound;

const RATE: f32 = 48_000.0;

/// Give the values of a wet delay without filters: Sync off and one repeat.
fn wet(changes: &[(usize, f32)]) -> Vec<f32> {
    let mut values = defaults(&PARAMS);
    let open = [
        (SYNC, 0.0),
        (FEEDBACK, 0.0),
        (LOW_CUT, 20.0),
        (HIGH_CUT, 20_000.0),
        (MIX, 1.0),
    ];
    for (index, value) in open.iter().chain(changes) {
        values[*index] = *value;
    }
    values
}

/// Run a delay over a sound and `seconds` of silence after it.
fn render(values: &[f32], sound: &[(f32, f32)], seconds: f32) -> Vec<(f32, f32)> {
    let mut frames = sound.to_vec();
    frames.resize(sound.len() + (seconds * RATE) as usize, (0.0, 0.0));
    Echo::new(RATE, values).process_frames(&mut frames);
    frames
}

/// Give the loudest sample of both sides.
fn peak(frames: &[(f32, f32)]) -> f32 {
    (frames.iter()).fold(0.0, |peak, frame| {
        peak.max(frame.0.abs()).max(frame.1.abs())
    })
}

fn db(gain: f32) -> f32 {
    20.0 * gain.max(1e-12).log10()
}

/// Give the frame of the loudest sample of a side.
fn loudest(frames: &[(f32, f32)], side: usize) -> usize {
    let level = |frame: &(f32, f32)| {
        if side == 0 {
            frame.0.abs()
        } else {
            frame.1.abs()
        }
    };
    (0..frames.len())
        .max_by(|a, b| level(&frames[*a]).total_cmp(&level(&frames[*b])))
        .unwrap_or(0)
}

fn echo(changes: &[(usize, f32)]) -> Echo {
    let mut values = defaults(&PARAMS);
    for (index, value) in changes {
        values[*index] = *value;
    }
    Echo::new(RATE, &values)
}

/// Give the frames where the left output is more than 0.05 after one impulse.
fn echo_frames(echo: &mut Echo, frames: usize) -> Vec<usize> {
    (0..frames)
        .filter(|&n| {
            let input = if n == 0 { 1.0 } else { 0.0 };
            let (left, right) = echo.process(input, input);
            n > 0 && left.abs().max(right.abs()) > 0.05
        })
        .collect()
}

#[test]
fn free_time_gives_echo_at_time() {
    let mut e = echo(&[
        (SYNC, 0.0),
        (TIME, 0.1),
        (MIX, 1.0),
        (LOW_CUT, 20.0),
        (HIGH_CUT, 20_000.0),
    ]);
    let frames = echo_frames(&mut e, 6_000);
    assert!(frames.iter().any(|&n| n.abs_diff(4_800) <= 2), "{frames:?}");
}

#[test]
fn the_kept_filter_coefficients_follow_the_cuts() {
    let mut kept = echo(&[(SYNC, 0.0), (TIME, 0.01), (MIX, 1.0)]);
    let mut fresh = kept.clone();
    for n in 0..6_000 {
        if n == 2_000 {
            for e in [&mut kept, &mut fresh] {
                e.set_param(LOW_CUT, 900.0);
                e.set_param(HIGH_CUT, 2_000.0);
            }
        }
        // The reference makes the coefficients for each frame.
        fresh.cuts = (f32::NAN, f32::NAN);
        let x = if n % 480 == 0 { 1.0 } else { 0.0 };
        assert_eq!(kept.process(x, x), fresh.process(x, x), "{n}");
    }
}

#[test]
fn sync_follows_tempo() {
    let mut e = echo(&[
        (SYNC, 4.0),
        (MIX, 1.0),
        (LOW_CUT, 20.0),
        (HIGH_CUT, 20_000.0),
    ]);
    e.set_tempo(120.0);
    // A quarter note at 120 BPM is 0.5 s: 24000 frames.
    assert!((e.target_times()[0] - 24_000.0).abs() < 1.0);
    e.set_tempo(60.0);
    assert!((e.target_times()[0] - 48_000.0).abs() < 1.0);
}

#[test]
fn feedback_repeats_and_dies_out() {
    let mut e = echo(&[
        (SYNC, 0.0),
        (TIME, 0.01),
        (FEEDBACK, 0.5),
        (MIX, 1.0),
        (LOW_CUT, 20.0),
        (HIGH_CUT, 20_000.0),
    ]);
    let frames = echo_frames(&mut e, 48_000);
    assert!(frames.len() >= 3);
    assert!(frames.last().copied().unwrap_or(0) < 48_000 / 2);
}

#[test]
fn dry_signal_passes_at_zero_mix() {
    let mut e = echo(&[(MIX, 0.0)]);
    assert_eq!(e.process(0.5, -0.5), (0.5, -0.5));
}
