use std::f32::consts::PI;

use super::*;

const RATE: f32 = 48_000.0;

fn frame(kind: InsertKind, amount: f32, hz: f32, feedback: f32) -> InsertFrame {
    InsertFrame::new(
        &InsertValues {
            kind,
            amount,
            hz,
            plain_hz: hz,
            feedback,
            mix: 1.0,
        },
        RATE,
    )
}

/// Run one second of a sine at `hz` with the amplitude `level` through an insert.
fn run(f: &InsertFrame, hz: f32, level: f32) -> Vec<f32> {
    let mut side = InsertSide::default();
    let mut line = vec![0.0; line_length(RATE)];
    (0..RATE as usize)
        .map(|n| {
            let x = level * (2.0 * PI * hz * n as f32 / RATE).sin();
            let y = side.process(x, &mut line, f);
            assert!(y.is_finite());
            y
        })
        .collect()
}

/// Give the level of the part of `signal` at `hz` (one DFT bin over the second half).
fn level_at(signal: &[f32], hz: f32) -> f32 {
    let half = &signal[signal.len() / 2..];
    let (mut re, mut im) = (0.0_f64, 0.0_f64);
    for (n, x) in half.iter().enumerate() {
        let a = 2.0 * std::f64::consts::PI * f64::from(hz) * n as f64 / f64::from(RATE);
        re += f64::from(*x) * a.cos();
        im += f64::from(*x) * a.sin();
    }
    (2.0 * (re * re + im * im).sqrt() / half.len() as f64) as f32
}

fn peak(signal: &[f32]) -> f32 {
    signal.iter().fold(0.0_f32, |p, x| p.max(x.abs()))
}

#[test]
fn off_and_mix_zero_pass_the_signal() {
    let input = run(&frame(InsertKind::Off, 0.5, 440.0, 0.0), 440.0, 0.5);
    assert!((peak(&input) - 0.5).abs() < 1e-3);
    let mut dry = frame(InsertKind::Fold, 1.0, 440.0, 0.0);
    dry.mix = 0.0;
    assert!(!dry.is_on());
    assert_eq!(run(&dry, 440.0, 0.5), input);
}

#[test]
fn drives_clip_and_the_tube_is_asymmetric() {
    let soft = run(&frame(InsertKind::Soft, 1.0, 0.0, 0.0), 100.0, 0.5);
    assert!(peak(&soft) > 0.95 && peak(&soft) <= 1.01);
    assert!(
        level_at(&soft, 300.0) > 0.1,
        "a soft clip makes odd harmonics"
    );
    let hard = run(&frame(InsertKind::Hard, 0.5, 0.0, 0.0), 100.0, 0.9);
    assert!(peak(&hard) <= 1.0);
    let tube = run(&frame(InsertKind::Tube, 0.8, 0.0, 0.0), 100.0, 0.5);
    let high = tube.iter().fold(f32::MIN, |a, b| a.max(*b));
    let low = tube.iter().fold(f32::MAX, |a, b| a.min(*b));
    assert!((high + low).abs() > 0.05, "{high} {low}");
    assert!(level_at(&tube, 200.0) > 0.05, "a tube makes even harmonics");
}

#[test]
fn the_fold_bounces_at_one() {
    assert!((fold(0.5) - 0.5).abs() < 1e-6);
    assert!((fold(1.5) - 0.5).abs() < 1e-6);
    assert!((fold(-1.5) + 0.5).abs() < 1e-6);
    assert!((fold(3.0) + 1.0).abs() < 1e-6);
    let folded = run(&frame(InsertKind::Fold, 1.0, 0.0, 0.0), 100.0, 1.0);
    assert!(peak(&folded) <= 1.0);
    assert!(level_at(&folded, 700.0) > 0.05);
}

#[test]
fn the_crusher_takes_bits_and_holds_samples() {
    let crushed = run(&frame(InsertKind::Crush, 1.0, RATE, 0.0), 100.0, 0.9);
    let mut values: Vec<i32> = crushed.iter().map(|x| (x * 1_000.0) as i32).collect();
    values.sort_unstable();
    values.dedup();
    assert!(values.len() <= 3, "{values:?}");
    let held = run(&frame(InsertKind::Crush, 0.0, 1_000.0, 0.0), 100.0, 0.9);
    let changes = held.windows(2).filter(|w| w[0] != w[1]).count();
    // A new value at most 1000 times a second: near the peaks it can stay.
    assert!((700..=1_000).contains(&changes), "{changes}");
}

#[test]
fn the_comb_rings_at_its_frequency_and_the_delay_echoes() {
    let comb = frame(InsertKind::Comb, 0.0, 200.0, 0.9);
    let on = peak(&run(&comb, 400.0, 0.1)[24_000..]);
    let off = peak(&run(&comb, 300.0, 0.1)[24_000..]);
    assert!(on > 3.0 * off, "{on} {off}");
    let delay = frame(InsertKind::Delay, 0.0, 100.0, 0.0);
    let mut side = InsertSide::default();
    let mut line = vec![0.0; line_length(RATE)];
    let out: Vec<f32> = (0..1_000)
        .map(|n| side.process(if n == 0 { 1.0 } else { 0.0 }, &mut line, &delay))
        .collect();
    let echo = out.iter().position(|x| x.abs() > 0.5).unwrap();
    assert_eq!(echo, 480);
}

#[test]
fn the_shifter_moves_the_frequency_up_and_down() {
    let up = run(&frame(InsertKind::Shift, 1.0, 100.0, 0.0), 1_000.0, 0.5);
    assert!(level_at(&up, 1_100.0) > 0.4, "{}", level_at(&up, 1_100.0));
    assert!(level_at(&up, 900.0) < 0.02, "{}", level_at(&up, 900.0));
    assert!(level_at(&up, 1_000.0) < 0.02);
    let down = run(&frame(InsertKind::Shift, 0.0, 100.0, 0.0), 1_000.0, 0.5);
    assert!(level_at(&down, 900.0) > 0.4);
    assert!(level_at(&down, 1_100.0) < 0.02);
}

#[test]
fn the_ring_makes_side_bands() {
    let ring = run(&frame(InsertKind::Ring, 1.0, 100.0, 0.0), 1_000.0, 0.5);
    assert!(level_at(&ring, 900.0) > 0.2);
    assert!(level_at(&ring, 1_100.0) > 0.2);
    assert!(level_at(&ring, 1_000.0) < 0.01);
}

#[test]
fn the_formant_insert_changes_with_the_vowel() {
    let a = run(&frame(InsertKind::Formant, 0.0, 261.63, 0.5), 800.0, 0.5);
    let i = run(&frame(InsertKind::Formant, 0.5, 261.63, 0.5), 800.0, 0.5);
    assert!(peak(&a) > 1.5 * peak(&i), "{} {}", peak(&a), peak(&i));
}

#[test]
fn types_read_from_steps() {
    for (step, name) in INSERT_TYPES.iter().enumerate() {
        let kind = InsertKind::from_step(step as f32);
        assert_eq!(kind == InsertKind::Off, *name == "Off");
        assert_eq!(kind.uses_line(), matches!(*name, "Comb" | "Delay"));
    }
}
