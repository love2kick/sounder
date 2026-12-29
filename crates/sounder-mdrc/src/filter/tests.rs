use std::f64::consts::{PI, TAU};

use super::*;
use crate::tables::Version;

const RATE: f64 = 246_312.15;

fn filter(version: Version, hz: f64, damping: f64, output: usize) -> Filter {
    let mut outputs = [0.0; 3];
    outputs[output] = 1.0;
    let tuning = Tuning {
        speed: (PI * hz / RATE).tan(),
        damping,
        outputs,
        offset: 0.0,
    };
    Filter::new(Model::of(version), tuning)
}

/// Run the filter over all samples.
fn run(filter: &mut Filter, samples: &mut [f64]) {
    for part in samples.chunks_mut(CHUNK) {
        let mut chunk = [0.0; CHUNK];
        chunk[..part.len()].copy_from_slice(part);
        filter.run(&mut chunk, part.len());
        part.copy_from_slice(&chunk[..part.len()]);
    }
}

/// Give the level of the first partial for a sine with this peak, relative to it.
fn gain(mut filter: Filter, hz: f64, peak: f64) -> f64 {
    let turn = |at: usize| TAU * hz / RATE * at as f64;
    // 60 ms, then whole periods for at least 30 ms.
    let start = (0.06 * RATE) as usize;
    let count = (RATE / hz * (0.03 * hz).ceil()).round() as usize;
    let mut samples: Vec<f64> = (0..start + count).map(|at| peak * turn(at).sin()).collect();
    run(&mut filter, &mut samples);
    let (mut sine, mut cosine) = (0.0, 0.0);
    for (at, sample) in samples.iter().enumerate().skip(start) {
        sine += sample * turn(at).sin();
        cosine += sample * turn(at).cos();
    }
    2.0 * sine.hypot(cosine) / count as f64 / peak
}

/// Give the gain of the formula: low, band or high output of a loop with two integrators.
fn formula(hz: f64, cutoff: f64, damping: f64, output: usize) -> f64 {
    let ratio = hz / cutoff;
    let below = (1.0 - ratio * ratio).hypot(damping * ratio);
    [1.0, ratio, ratio * ratio][output] / below
}

fn db(gain: f64) -> f64 {
    20.0 * gain.log10()
}

/// The dampings of the resonance 0, 5, 10 and 15.
fn dampings(version: Version) -> [f64; 4] {
    let [open, closed] = Model::of(version).damping;
    [0.0, 5.0, 10.0, 15.0].map(|resonance| open + (closed - open) * resonance / 15.0)
}

#[test]
fn the_filter_follows_the_formula() {
    // A quiet signal: the 6581 is then nearly straight too.
    for (version, peak) in [(Version::Mos8580, 1.0), (Version::Mos6581, 0.01)] {
        for cutoff in [
            100.0, 200.0, 400.0, 800.0, 1_600.0, 3_200.0, 6_400.0, 9_000.0, 12_000.0,
        ] {
            for damping in dampings(version) {
                for output in 0..3 {
                    for hz in [50.0, 150.0, 500.0, 1_500.0, 5_000.0, 15_000.0] {
                        let expected = formula(hz, cutoff, damping, output);
                        if expected < 1e-3 {
                            continue;
                        }
                        let found = gain(filter(version, cutoff, damping, output), hz, peak);
                        let error = db(found / expected);
                        assert!(
                            error.abs() < 1.0,
                            "{version:?} {cutoff} Hz, damping {damping}, output {output}, \
                             {hz} Hz: {error} dB"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn the_slopes_are_12_and_6_db_for_each_octave() {
    let level = |output, hz| {
        db(gain(
            filter(Version::Mos8580, 1_000.0, 1.0, output),
            hz,
            1.0,
        ))
    };
    for (output, low, high) in [(0, 0.0, -12.0), (1, 6.0, -6.0), (2, 12.0, 0.0)] {
        let below = level(output, 100.0) - level(output, 50.0);
        let above = level(output, 16_000.0) - level(output, 8_000.0);
        assert!((below - low).abs() < 0.3, "{output}: {below}");
        assert!((above - high).abs() < 0.4, "{output}: {above}");
    }
}

/// Give the frequency and the level in dB of the highest band output.
fn peak(version: Version, cutoff: f64, damping: f64, level: f64) -> (f64, f64) {
    let places = (0..60).map(|at| cutoff * 0.4 * 1.03_f64.powi(at));
    places
        .map(|hz| (hz, db(gain(filter(version, cutoff, damping, 1), hz, level))))
        .fold(
            (0.0, f64::MIN),
            |best, now| {
                if now.1 > best.1 { now } else { best }
            },
        )
}

#[test]
fn the_peak_of_the_6581_moves_with_the_level() {
    let damping = Model::of(Version::Mos6581).damping[1];
    let old = [0.05, 1.0, 3.0].map(|level| peak(Version::Mos6581, 1_000.0, damping, level));
    println!("6581 peaks for 0.05, 1, 3: {old:.1?}");
    assert!((old[0].0 / 1_000.0 - 1.0).abs() < 0.03);
    assert!((old[2].0 / old[0].0 - 1.0).abs() > 0.08);
    // A loud signal gets a lower peak.
    assert!(old[2].1 < old[0].1 - 1.0);
    let new = [0.05, 3.0].map(|level| peak(Version::Mos8580, 1_000.0, damping, level));
    assert!((new[0].0 / new[1].0 - 1.0).abs() < 0.01);
    assert!((new[0].1 - new[1].1).abs() < 0.05);
}

/// Give the partials 2 and 3 of the low output for a sine, in dB relative to the first.
fn distortion(version: Version, level: f64, offset: f64) -> [f64; 2] {
    let mut filter = filter(version, 2_000.0, 1.0, 0);
    filter.tuning.offset = offset;
    let hz = 500.0;
    let period = RATE / hz;
    let start = (0.05 * RATE) as usize;
    let count = (period * 10.0).round() as usize;
    let mut samples: Vec<f64> = (0..start + count)
        .map(|at| level * (TAU * at as f64 / period).sin())
        .collect();
    run(&mut filter, &mut samples);
    let [first, second, third] = [1.0, 2.0, 3.0].map(|partial| {
        let turns = samples.iter().enumerate().skip(start);
        let (sine, cosine) = turns.fold((0.0, 0.0), |(sine, cosine), (at, sample)| {
            let turn = TAU * partial * at as f64 / period;
            (sine + sample * turn.sin(), cosine + sample * turn.cos())
        });
        sine.hypot(cosine)
    });
    [db(second / first), db(third / first)]
}

#[test]
fn only_the_6581_distorts() {
    let offset = 3.0 * Model::of(Version::Mos6581).voice_offset;
    for level in [0.1, 1.0, 3.0] {
        println!(
            "6581 at {level}: partials 2 and 3 {:.1?}",
            distortion(Version::Mos6581, level, offset)
        );
    }
    let [second, _] = distortion(Version::Mos6581, 1.0, offset);
    assert!((-45.0..-15.0).contains(&second), "{second}");
    let [second, third] = distortion(Version::Mos8580, 3.0, 0.0);
    assert!(second < -80.0 && third < -80.0, "{second} {third}");
}

#[test]
fn the_filter_is_stable_at_each_setting() {
    // The numbers of a small generator: full level, jumps of the input and of all settings.
    let mut state = 7_u32;
    let mut next = |count: u32| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 16) % count
    };
    for version in Version::ALL {
        let mut filter = filter(version, 1_000.0, 1.0, 0);
        filter.tuning.outputs = [1.0; 3];
        let mut highest = 0.0_f64;
        let mut input = 0.0;
        for _ in 0..60_000 {
            let cutoff = [30.0, 210.0, 1_000.0, 6_000.0, 12_000.0, 20_000.0][next(6) as usize];
            filter.tuning.speed = (PI * cutoff / RATE).tan();
            filter.tuning.damping = dampings(version)[next(4) as usize];
            filter.tuning.offset = f64::from(next(4)) * 0.5;
            let mut samples: [f64; CHUNK] = std::array::from_fn(|_| {
                if next(40) == 0 {
                    input = [-3.0, 0.0, 3.0][next(3) as usize];
                }
                input
            });
            filter.run(&mut samples, CHUNK);
            highest = samples.iter().fold(highest, |high, x| high.max(x.abs()));
            assert!(highest.is_finite());
        }
        println!("{version:?}: highest output {highest:.1}");
        assert!((3.0..60.0).contains(&highest));
        // The slowest setting comes to rest too.
        filter.tuning.speed = (PI * 30.0 / RATE).tan();
        run(&mut filter, &mut vec![0.0; 2 * RATE as usize]);
        filter.settle();
        assert!(filter.is_resting());
    }
}

#[test]
fn a_cutoff_change_makes_no_step_in_a_constant_signal() {
    for version in Version::ALL {
        let mut filter = filter(version, 500.0, 0.5, 0);
        filter.tuning.offset = 1.5;
        let mut samples = vec![2.0; RATE as usize / 4];
        run(&mut filter, &mut samples);
        for cutoff in [12_000.0, 210.0, 3_000.0] {
            filter.tuning.speed = (PI * cutoff / RATE).tan();
            let mut samples = [2.0; 5_000];
            run(&mut filter, &mut samples);
            assert!(samples.iter().all(|x| (x - 2.0).abs() < 1e-6), "{cutoff}");
        }
    }
}

#[test]
fn a_ringing_filter_does_not_rest() {
    let mut filter = filter(Version::Mos8580, 1_000.0, 0.25, 0);
    assert!(filter.is_resting());
    run(&mut filter, &mut [1.0; 100]);
    filter.settle();
    assert!(!filter.is_resting());
}
