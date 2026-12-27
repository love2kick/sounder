//! Tests of the clipper.

use super::*;
use crate::analysis::{has_subnormal, peak};
use crate::loudness::LoudnessMeter;
use crate::param::defaults;

const RATE: f32 = 48_000.0;

fn clipper(changes: &[(usize, f32)]) -> Clipper {
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    Clipper::new(RATE, &params)
}

fn sine(hz: f32, amplitude: f32, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|n| amplitude * (std::f32::consts::TAU * hz * n as f32 / RATE).sin())
        .collect()
}

fn run(device: &mut Clipper, input: &[f32]) -> Vec<f32> {
    input.iter().map(|x| device.process(*x, *x).0).collect()
}

/// A signal with hard steps, noise and a loud sine: the worst case for the ceiling.
fn harsh(frames: usize) -> Vec<f32> {
    let mut seed = 7_u32;
    (0..frames)
        .map(|n| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let noise = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
            let square = if (n / 37) % 2 == 0 { 1.5 } else { -1.5 };
            noise + square
        })
        .collect()
}

#[test]
fn no_sample_goes_over_the_ceiling() {
    for over in [0.0, 1.0] {
        for knee in [0.0, 0.5, 1.0] {
            for mix in [0.0, 0.5, 1.0] {
                let changes = [
                    (GAIN, 12.0),
                    (CEILING, -3.0),
                    (KNEE, knee),
                    (OVERSAMPLING, over),
                    (MIX, mix),
                ];
                let mut device = clipper(&changes);
                let out = run(&mut device, &harsh(20_000));
                let ceiling = db_to_gain(-3.0);
                assert!(peak(&out) <= ceiling, "{changes:?}: {}", peak(&out));
                assert!(peak(&out) > ceiling * 0.9, "{changes:?}");
            }
        }
    }
}

#[test]
fn the_curve_is_a_line_then_bends_to_the_ceiling() {
    let mut params = defaults(&PARAMS);
    params[CEILING] = -6.0;
    params[KNEE] = 0.0;
    let ceiling = db_to_gain(-6.0);
    // Hard: a line to the ceiling, then flat.
    assert!((transfer(&params, 0.4) - 0.4).abs() < 1e-6);
    assert!((transfer(&params, 0.9) - ceiling).abs() < 1e-6);
    assert!((transfer(&params, -3.0) + ceiling).abs() < 1e-6);
    // Soft: no step in the curve, always rising, never over the ceiling.
    for knee in [0.2, 0.6, 1.0] {
        params[KNEE] = knee;
        let curve: Vec<f32> = (0..=400)
            .map(|n| transfer(&params, n as f32 * 0.01))
            .collect();
        assert!(
            curve
                .windows(2)
                .all(|w| w[1] > w[0] - 1e-5 && w[1] - w[0] < 0.0101)
        );
        assert!(curve.iter().all(|y| *y <= ceiling));
        // The bend starts at the knee.
        let below = ceiling * (1.0 - knee) * 0.99;
        assert!((transfer(&params, below) - below).abs() < 1e-6);
        assert!(transfer(&params, ceiling) < ceiling * 0.999);
    }
    // The device gives the same level as the curve for a slow signal.
    params[GAIN] = 6.0;
    let mut device = Clipper::new(RATE, &params);
    let out = run(&mut device, &vec![0.3; 2_000]);
    assert!((out[1_999] - transfer(&params, 0.3)).abs() < 1e-4);
}

#[test]
fn dry_and_wet_have_the_same_latency() {
    for over in [0.0, 1.0] {
        // Below the knee the wet path is the input: the mix must not comb.
        let mut wet = clipper(&[(KNEE, 0.0), (OVERSAMPLING, over)]);
        let mut half = clipper(&[(KNEE, 0.0), (OVERSAMPLING, over), (MIX, 0.5)]);
        let mut dry = clipper(&[(OVERSAMPLING, over), (MIX, 0.0)]);
        let delay = dry.latency() as usize;
        assert_eq!(delay, if over > 0.0 { 22 } else { 15 });
        let input = sine(3_000.0, 0.5, 4_000);
        let (wet, half, dry) = (
            run(&mut wet, &input),
            run(&mut half, &input),
            run(&mut dry, &input),
        );
        assert_eq!(dry[delay..], input[..input.len() - delay]);
        for n in 200..4_000 {
            assert!(
                (wet[n] - input[n - delay]).abs() < 2e-3,
                "{over} {n} {}",
                wet[n] - input[n - delay]
            );
            assert!((half[n] - input[n - delay]).abs() < 2e-3, "{over} {n}");
        }
    }
}

/// Give the aliasing below 16 kHz against the harmonics in dB, for a
/// clipped sine of 2999 Hz.
fn aliasing(out: &[f32]) -> f64 {
    use rustfft::num_complex::Complex;
    let mut bins: Vec<Complex<f64>> = out[4_800..]
        .iter()
        .map(|x| Complex::new(f64::from(*x), 0.0))
        .collect();
    // One second: bin n is n Hz, and the fundamental is a prime number.
    assert_eq!(bins.len(), 48_000);
    rustfft::FftPlanner::new()
        .plan_fft_forward(bins.len())
        .process(&mut bins);
    let (mut harmonics, mut rest) = (0.0, 0.0);
    for (hz, bin) in bins.iter().enumerate().take(16_000).skip(1) {
        if hz % 2_999 == 0 {
            harmonics += bin.norm_sqr();
        } else {
            rest += bin.norm_sqr();
        }
    }
    10.0 * f64::log10(rest / harmonics)
}

#[test]
fn oversampling_gives_less_aliasing() {
    let input: Vec<f32> = (0..52_800_u64)
        .map(|n| {
            let turns = (n * 2_999 % 48_000) as f64 / 48_000.0;
            (0.9 * (std::f64::consts::TAU * turns).sin()) as f32
        })
        .collect();
    let gain = db_to_gain(12.0);
    let ceiling = db_to_gain(-0.3);
    let naive: Vec<f32> = input
        .iter()
        .map(|x| (x * gain).clamp(-ceiling, ceiling))
        .collect();
    let of = |over| {
        aliasing(&run(
            &mut clipper(&[(GAIN, 12.0), (OVERSAMPLING, over)]),
            &input,
        ))
    };
    let (none, two, four) = (aliasing(&naive), of(0.0), of(1.0));
    println!("aliasing: none {none:.1}, 2x {two:.1}, 4x {four:.1} dB");
    assert!(two < none - 6.0, "{none} {two}");
    assert!(four < two - 0.5, "{two} {four}");
}

#[test]
fn the_true_peak_can_be_over_the_ceiling() {
    let mut device = clipper(&[(GAIN, 12.0), (CEILING, -1.0), (KNEE, 0.0)]);
    let out = run(&mut device, &harsh(48_000));
    let loudness = LoudnessMeter::measure(&out, &out, RATE);
    println!(
        "true peak {:.2} dBTP at a ceiling of -1 dB",
        loudness.true_peak
    );
    assert!(loudness.true_peak > -1.0);
}

#[test]
fn meters_show_the_clip_and_the_input_level() {
    let mut device = clipper(&[(GAIN, 6.0), (CEILING, 0.0), (KNEE, 0.0)]);
    run(&mut device, &sine(100.0, 0.25, 4_800));
    assert_eq!(device.gain_reduction(), 0.0);
    run(&mut device, &sine(100.0, 1.0, 4_800));
    assert!(
        (device.gain_reduction() + 6.0).abs() < 0.7,
        "{}",
        device.gain_reduction()
    );
    assert!(
        device.display_value().abs() < 0.7,
        "{}",
        device.display_value()
    );
    run(&mut device, &vec![0.0; 48_000]);
    assert_eq!(device.gain_reduction(), 0.0);
}

#[test]
fn mono_and_stereo_paths_are_the_same_and_decay_to_silence() {
    let input = harsh(4_000);
    let mut mono = clipper(&[(GAIN, 6.0), (OVERSAMPLING, 1.0)]);
    let mut stereo = clipper(&[(GAIN, 6.0), (OVERSAMPLING, 1.0)]);
    for (n, x) in input.iter().enumerate() {
        let a = mono.process(*x, *x);
        // The right side differs from frame 2000 on.
        let b = stereo.process(*x, if n < 2_000 { *x } else { -*x });
        assert_eq!(a.0, b.0);
        if n < 2_000 {
            assert_eq!(a.1, b.1);
        }
    }
    let tail = run(&mut mono, &vec![0.0; 2_000]);
    assert!(peak(&tail[100..]) == 0.0);
    assert!(!has_subnormal(&tail));
}

/// The point has the sound before the clip and the output, also with a mix, and
/// the picture changes no sample.
#[test]
fn the_trace_has_the_peaks_that_the_clip_cuts() {
    for (knee, mix, over) in [(0.0, 1.0, 0.0), (0.5, 0.5, 1.0), (1.0, 0.0, 0.0)] {
        let changes = [
            (GAIN, 12.0),
            (CEILING, -3.0),
            (KNEE, knee),
            (OVERSAMPLING, over),
            (MIX, mix),
        ];
        let mut params = defaults(&PARAMS);
        for (index, value) in changes {
            params[index] = value;
        }
        let (mut plain, mut traced) = (clipper(&changes), clipper(&changes));
        traced.set_traced(true);
        assert!(plain.take_trace(1.0).is_none());
        for amplitude in [0.02, 0.5, 0.9] {
            let input = sine(100.0, amplitude, 9_600);
            let quiet = vec![0.0; 100];
            for part in [&input[..], &quiet] {
                assert_eq!(run(&mut plain, part), run(&mut traced, part));
                if part.len() > 100 {
                    let point = traced.take_trace(1.0).unwrap();
                    let before = level_db(uncut(&params, amplitude));
                    let after = level_db(transfer(&params, amplitude));
                    assert!((point.level - before).abs() < 0.05, "{changes:?} {point:?}");
                    assert!((point.output - after).abs() < 0.05, "{changes:?} {point:?}");
                    let gone = (after - before).min(0.0);
                    assert!(
                        (point.reduction - gone).abs() < 0.1,
                        "{changes:?} {point:?}"
                    );
                }
            }
            traced.take_trace(1.0);
        }
        traced.set_traced(false);
        assert!(traced.take_trace(1.0).is_none());
    }
}
