use std::f32::consts::TAU;

use super::*;

#[test]
fn true_peak_windows_find_the_loud_part() {
    let rate = 48_000.0_f32;
    // A quiet sine, then a sine at a quarter of the rate with its samples
    // at +-0.5 and its true peak at 0.707, then silence.
    let mut left = vec![0.0_f32; 40_000];
    for (i, x) in left[..10_000].iter_mut().enumerate() {
        *x = 0.1 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / rate).sin();
    }
    for (i, x) in left[12_000..18_000].iter_mut().enumerate() {
        *x = 0.707 * (std::f32::consts::PI / 2.0 * i as f32 + std::f32::consts::PI / 4.0).sin();
    }
    let peaks = true_peak_windows(&left, &left, 10_000);
    assert_eq!(peaks.len(), 4);
    assert!((peaks[0] - 0.1).abs() < 0.01, "{peaks:?}");
    assert!((peaks[1] - 0.707).abs() < 0.02, "{peaks:?}");
    assert!(peaks[2] < 1e-6 && peaks[3] < 1e-6, "{peaks:?}");
}
use crate::analysis::integrated_loudness;

const RATE: f32 = 48_000.0;

fn sine(frequency: f32, db: f32, seconds: f32, phase: f32) -> Vec<f32> {
    let amplitude = 10f32.powf(db / 20.0);
    (0..(RATE * seconds) as usize)
        .map(|i| amplitude * (TAU * frequency * i as f32 / RATE + phase).sin())
        .collect()
}

#[test]
fn a_stereo_sine_at_minus_23_dbfs_is_minus_23_lufs() {
    // EBU Tech 3341, test 1 and 2: 1 kHz in both channels.
    for db in [-23.0, -33.0, -20.0] {
        let signal = sine(1_000.0, db, 20.0, 0.0);
        let values = LoudnessMeter::measure(&signal, &signal, RATE);
        assert!((values.integrated - db).abs() < 0.1, "{db}: {values:?}");
        assert!((values.momentary - db).abs() < 0.1, "{db}: {values:?}");
        assert!((values.short_term - db).abs() < 0.1, "{db}: {values:?}");
        assert!(values.range < 0.2, "{values:?}");
    }
}

#[test]
fn the_relative_gate_drops_the_quiet_part() {
    // EBU Tech 3341, test 3: -36, -23 and -36 dBFS for 10, 60 and 10 s give -23 LUFS.
    let signal: Vec<f32> = [(-36.0, 10.0), (-23.0, 60.0), (-36.0, 10.0)]
        .into_iter()
        .flat_map(|(db, seconds)| sine(1_000.0, db, seconds, 0.0))
        .collect();
    let values = LoudnessMeter::measure(&signal, &signal, RATE);
    assert!((values.integrated + 23.0).abs() < 0.1, "{values:?}");
}

#[test]
fn the_meter_gives_the_offline_integrated_loudness() {
    // A signal with steps of level: the histogram matches the exact gate.
    let signal: Vec<f32> = [(-12.0, 3.0), (-30.0, 4.0), (-18.0, 5.0), (-50.0, 2.0)]
        .into_iter()
        .flat_map(|(db, seconds)| sine(440.0, db, seconds, 0.0))
        .collect();
    let right: Vec<f32> = signal.iter().map(|x| 0.5 * x).collect();
    let exact = integrated_loudness(&[&signal, &right], RATE) as f32;
    let values = LoudnessMeter::measure(&signal, &right, RATE);
    assert!(
        (values.integrated - exact).abs() < 0.1,
        "{exact} {values:?}"
    );
}

#[test]
fn the_loudness_range_of_two_levels() {
    // EBU Tech 3342, test 1: -20 and -30 dBFS for 20 s each give an LRA of 10 LU.
    let signal: Vec<f32> = [(-20.0, 20.0), (-30.0, 20.0)]
        .into_iter()
        .flat_map(|(db, seconds)| sine(1_000.0, db, seconds, 0.0))
        .collect();
    let values = LoudnessMeter::measure(&signal, &signal, RATE);
    assert!((values.range - 10.0).abs() < 1.0, "{values:?}");
}

#[test]
fn the_true_peak_finds_the_peak_between_the_samples() {
    // A sine at a quarter of the sample rate, 45 degrees off: each sample is at
    // 0.707 of the peak, so the sample peak is 3 dB low.
    let signal = sine(12_000.0, -6.0, 1.0, std::f32::consts::FRAC_PI_4);
    let sample_peak = gain_to_db(signal.iter().fold(0.0, |p: f32, x| p.max(x.abs())));
    let values = LoudnessMeter::measure(&signal, &signal, RATE);
    assert!((sample_peak + 9.0).abs() < 0.1, "{sample_peak}");
    assert!((values.true_peak + 6.0).abs() < 0.5, "{values:?}");
    // A low sine: the true peak is the sample peak.
    let low = sine(997.0, -1.0, 1.0, 0.0);
    let values = LoudnessMeter::measure(&low, &low, RATE);
    assert!((values.true_peak + 1.0).abs() < 0.1, "{values:?}");
}

/// Give noise with loud and quiet parts: the true peak goes up at some places only.
fn hits(frames: usize) -> Vec<(f32, f32)> {
    let mut noise = crate::effects::testing::Noise(3);
    let mut frame = |n: usize| {
        let level = 0.9 * (-((n % 24_000) as f32) / 3_000.0).exp();
        let grow = 0.3 + n as f32 / frames as f32;
        (noise.next() * level * grow, noise.next() * level)
    };
    (0..frames).map(&mut frame).collect()
}

/// The meter does not calculate the values between the samples where they cannot be the
/// highest ones: the result is the same bit for bit.
#[test]
fn a_block_finds_the_true_peak_of_all_frames() {
    let sound = hits(200_000);
    let (mut by_frame, mut by_block) = (LoudnessMeter::new(RATE), LoudnessMeter::new(RATE));
    let mut rest = &sound[..];
    for size in [32, 96, 240, 441, 1, 7, 256].into_iter().cycle() {
        let (now, later) = rest.split_at(size.min(rest.len()));
        now.iter().for_each(|f| by_frame.process(f.0, f.1));
        by_block.process_block(now);
        assert_eq!(by_frame.loudness(), by_block.loudness());
        rest = later;
        if rest.is_empty() {
            break;
        }
    }
    assert!(by_block.loudness().true_peak > -3.0);
}

/// The time of a block of 256 frames. It is ignored: the time depends on the computer. Run
/// it in a release build.
#[test]
#[ignore = "timing"]
fn block_times() {
    let sound = hits(20_000 * 256);
    type Run<'a> = &'a dyn Fn(&mut LoudnessMeter, &[(f32, f32)]);
    let print = |name: &str, run: Run<'_>| {
        let mut meter = LoudnessMeter::new(RATE);
        let mut times: Vec<f64> = (sound.chunks(256))
            .map(|block| {
                let start = std::time::Instant::now();
                run(&mut meter, std::hint::black_box(block));
                start.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        times.sort_by(f64::total_cmp);
        let [a, b, c] = [0.5, 0.99, 0.999].map(|p| times[(p * times.len() as f64) as usize]);
        println!("{name}: {a:.2} / {b:.2} / {c:.2} us");
    };
    print("each value, as before version 52", &|meter, block| {
        meter.add_energy(block);
        let mut peak = meter.true_peak;
        for frame in block {
            for (channel, sample) in [frame.0, frame.1].into_iter().enumerate() {
                peak = peak.max(meter.peaks[channel].process(sample, &meter.phases));
            }
        }
        meter.true_peak = peak;
        meter.frames += block.len();
        if meter.frames >= meter.step_frames {
            meter.end_step();
        }
    });
    print("now", &|meter, block| meter.process_block(block));
}

#[test]
fn a_block_gives_the_values_of_frame_by_frame() {
    let left = sine(1_000.0, -20.0, 1.3, 0.0);
    let right = sine(3_000.0, -14.0, 1.3, 0.2);
    let mut by_frame = LoudnessMeter::new(RATE);
    let mut by_block = LoudnessMeter::new(RATE);
    let frames: Vec<(f32, f32)> = left.iter().copied().zip(right.iter().copied()).collect();
    for (l, r) in &frames {
        by_frame.process(*l, *r);
    }
    // Blocks of an odd length cross the 100 ms steps.
    for part in frames.chunks(333) {
        by_block.process_block(part);
    }
    assert_eq!(by_block.loudness(), by_frame.loudness());
}

#[test]
fn silence_and_reset_give_no_values() {
    let silence = vec![0.0; 48_000 * 4];
    let mut meter = LoudnessMeter::new(RATE);
    for x in &silence {
        meter.process(*x, *x);
    }
    let silent = |steps| Loudness {
        steps,
        ..Loudness::default()
    };
    assert_eq!(meter.loudness(), silent(40));
    let signal = sine(1_000.0, -23.0, 4.0, 0.0);
    for x in &signal {
        meter.process(*x, *x);
    }
    assert!(meter.loudness().integrated.is_finite());
    meter.reset();
    assert_eq!(meter.loudness(), Loudness::default());
}

#[test]
fn the_meter_works_at_44100_hz() {
    let rate = 44_100.0;
    let signal: Vec<f32> = (0..(rate as usize * 10))
        .map(|i| 10f32.powf(-23.0 / 20.0) * (TAU * 1_000.0 * i as f32 / rate).sin())
        .collect();
    let values = LoudnessMeter::measure(&signal, &signal, rate);
    assert!((values.integrated + 23.0).abs() < 0.1, "{values:?}");
}
