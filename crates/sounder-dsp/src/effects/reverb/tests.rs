//! Tests of the reverb: its sound, its pictures and its changes.

use std::f32::consts::TAU;

use super::*;
use crate::analysis::{has_subnormal, magnitude, peak};
use crate::param::defaults;
use measure::*;

mod golden;
mod measure;
mod moves;

/// The types with a tank.
const TANKS: [Kind; 4] = [Kind::Room, Kind::Hall, Kind::Plate, Kind::Ambience];

/// The values of a reverb with only the tail.
fn tail(kind: Kind, changes: &[(usize, f32)]) -> Vec<f32> {
    let mut values = wet(kind, &[(BALANCE, 1.0)]);
    for (index, value) in changes {
        values[*index] = *value;
    }
    values
}

fn db(energy: f64) -> f64 {
    10.0 * energy.log10()
}

/// Give noise from a fixed seed.
fn noise(frames: usize, amplitude: f32) -> Vec<(f32, f32)> {
    let mut seed = 1_u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((seed >> 8) as f32 / 8_388_608.0 - 1.0) * amplitude
    };
    (0..frames).map(|_| (next(), next())).collect()
}

fn sine(hz: f32, amplitude: f32, frames: usize) -> Vec<(f32, f32)> {
    (0..frames)
        .map(|n| (f64::from(hz) * n as f64 / f64::from(RATE)).fract() as f32)
        .map(|phase| amplitude * (TAU * phase).sin())
        .map(|x| (x, x))
        .collect()
}

#[test]
fn the_parameters_have_their_places() {
    let names: Vec<&str> = PARAMS.iter().map(|info| info.name).collect();
    assert_eq!(
        names,
        [
            "Size",
            "Damping",
            "Width",
            "Pre-delay",
            "Mix",
            "Type",
            "Decay",
            "Balance",
            "Diffusion",
            "Modulation",
            "Freeze",
            "Low decay",
            "Low freq",
            "High freq",
            "Low cut",
            "High cut",
            "Ducking"
        ]
    );
    // Automation, MIDI mappings and presets of older projects use these.
    assert_eq!(PARAMS[..5], CLASSIC_PARAMS);
    assert_eq!(PARAMS[TYPE].default, Kind::Classic.value());
    let start = start_values();
    assert_eq!(Kind::from_value(start[TYPE]), Kind::Hall);
    for kind in Kind::ALL {
        assert_eq!(Kind::from_value(kind.value()), kind);
        assert_eq!(PARAMS[TYPE].format(kind.value()), kind.name());
    }
}

#[test]
fn no_two_lines_have_a_common_factor() {
    for rate in [22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0] {
        for kind in TANKS {
            for size in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let lines = Geometry::new(kind, size, 0.0, rate).lines;
                for (i, a) in lines.iter().enumerate() {
                    assert!(lines[..i].iter().all(|b| shape::gcd(*a, *b) == 1));
                    assert!(*a <= shape::longest_line(i, rate));
                }
            }
        }
    }
    // The sum of the lines is the density of the resonances for each Hz.
    for (kind, least) in TANKS.into_iter().zip([0.30, 0.70, 0.47, 0.15]) {
        let size = usual(kind)[0].1;
        let lines = Geometry::new(kind, size, 0.0, RATE).lines;
        let sum = lines.iter().sum::<usize>() as f32 / RATE;
        assert!(sum >= least, "{} {sum}", kind.name());
    }
}

/// The checks against a metal sound: the tail starts dense, and no line of
/// its spectrum rings alone. The old reverb needs 173 to 217 ms and has a
/// line of 27 dB at 8 kHz.
#[test]
fn a_tail_starts_dense_and_has_no_line_that_rings() {
    for (kind, limit) in TANKS.into_iter().zip([70.0, 160.0, 90.0, 40.0]) {
        for (modulation, line, mean) in [(0.25, 24.0, 21.0), (0.0, 27.0, 23.0)] {
            let mut values = wet(kind, &usual(kind));
            values[MODULATION] = modulation;
            let decay = values[DECAY];
            for side in impulse(RATE, &values, 1.5 + decay) {
                let dense = dense_after_ms(&side);
                assert!(dense <= limit, "{} {dense} ms", kind.name());
                let lines = lines_db(&side, 0.15 * decay);
                let name = kind.name();
                assert!(lines.iter().all(|x| *x < line), "{name} {lines:?}");
                assert!(lines.iter().sum::<f32>() / 7.0 < mean, "{name} {lines:?}");
            }
        }
    }
}

/// The settings of the factory presets have no line that rings.
#[test]
fn the_settings_of_the_presets_do_not_ring() {
    let settings: [(Kind, &[(usize, f32)]); 6] = [
        (
            Kind::Plate,
            &[
                (SIZE, 0.6),
                (DECAY, 1.4),
                (DAMPING, 0.3),
                (HIGH_FREQ, 7e3),
                (DIFFUSION, 0.9),
            ],
        ),
        (
            Kind::Plate,
            &[(SIZE, 0.5), (DECAY, 1.1), (DAMPING, 0.2), (DIFFUSION, 1.0)],
        ),
        (
            Kind::Hall,
            &[
                (SIZE, 1.0),
                (DECAY, 7.0),
                (DAMPING, 0.55),
                (HIGH_FREQ, 4_500.0),
                (LOW_DECAY, 1.2),
                (MODULATION, 0.6),
            ],
        ),
        (
            Kind::Hall,
            &[
                (SIZE, 0.85),
                (DECAY, 2.8),
                (DAMPING, 0.0),
                (LOW_DECAY, 1.5),
                (LOW_FREQ, 150.0),
                (MODULATION, 0.15),
            ],
        ),
        (
            Kind::Hall,
            &[(SIZE, 0.8), (DECAY, 4.0), (DAMPING, 0.4), (MODULATION, 0.4)],
        ),
        (
            Kind::Hall,
            &[
                (SIZE, 0.9),
                (DECAY, 20.0),
                (DAMPING, 0.25),
                (MODULATION, 0.8),
            ],
        ),
    ];
    for (kind, changes) in settings {
        let values = tail(kind, changes);
        let start = (0.15 * values[DECAY]).min(1.0);
        for side in impulse(RATE, &values, start + 1.5) {
            let lines = lines_db(&side, start);
            assert!(lines.iter().all(|x| *x < 24.0), "{changes:?} {lines:?}");
        }
    }
}

/// The curve of the window is the decay of the sound, also for `Classic`.
#[test]
fn the_picture_of_the_decay_is_the_decay_of_the_sound() {
    let check = |rate: f32, values: &[f32], bands: &[f32], limit: f32| {
        let picture = Response::new(values, rate);
        let seconds = picture
            .decay_seconds(500.0)
            .max(picture.decay_seconds(60.0));
        let [left, _] = impulse(rate, values, 1.5 * seconds + 0.3);
        for hz in bands {
            let sound = decay_time(&octave(&left, *hz, rate), rate);
            let shown = picture.decay_seconds(*hz);
            let error = (sound / shown - 1.0).abs();
            assert!(error < limit, "{rate} {values:?} {hz}: {sound} {shown}");
        }
    };
    for kind in TANKS {
        for (seconds, limit) in [(0.5, 0.15), (2.0, 0.1), (6.0, 0.1)] {
            let decay = (DECAY, seconds);
            check(RATE, &tail(kind, &[decay]), &OCTAVES[..6], limit);
            let still = tail(
                kind,
                &[decay, (MODULATION, 0.0), (LOW_DECAY, 1.6), (DAMPING, 0.6)],
            );
            check(RATE, &still, &OCTAVES, limit);
        }
    }
    for rate in [44_100.0, 96_000.0, 192_000.0] {
        check(rate, &tail(Kind::Hall, &[]), &OCTAVES[2..5], 0.1);
        check(rate, &tail(Kind::Ambience, &[]), &OCTAVES[2..5], 0.1);
    }
    check(RATE, &classic(&[]), &[500.0, 4_000.0], 0.1);
    check(
        RATE,
        &classic(&[(SIZE, 0.9), (DAMPING, 0.1)]),
        &[500.0, 4_000.0],
        0.1,
    );
}

/// The reflections and the start of the tail are where the picture shows them.
#[test]
fn the_picture_of_the_start_is_the_start_of_the_sound() {
    for kind in TANKS {
        let values = wet(kind, &[(BALANCE, -1.0), (PRE_DELAY, 0.02), (SIZE, 0.4)]);
        let picture = Response::new(&values, RATE);
        assert_eq!(picture.tail_start(), None);
        let sides = impulse(RATE, &values, 0.2);
        let early: Vec<Early> = picture.early().collect();
        assert_eq!(early.len(), 12);
        for (n, side) in sides.iter().enumerate() {
            let taps: Vec<(f32, f32)> = (side.iter().enumerate())
                .filter(|(_, x)| **x != 0.0)
                .map(|(at, x)| (at as f32 / RATE, 20.0 * x.log10()))
                .collect();
            let shown: Vec<&Early> = early.iter().filter(|e| e.right == (n == 1)).collect();
            assert_eq!(taps.len(), shown.len());
            for (tap, shown) in taps.iter().zip(shown) {
                assert!((tap.0 - shown.seconds).abs() <= 1.0 / RATE);
                assert!((tap.1 - shown.db).abs() < 0.1, "{tap:?} {shown:?}");
            }
        }
    }
    let mut runs: Vec<Vec<f32>> = Vec::new();
    for kind in TANKS {
        runs.push(tail(kind, &usual(kind)));
        runs.push(tail(
            kind,
            &[(PRE_DELAY, 0.05), (SIZE, 0.0), (DIFFUSION, 0.3)],
        ));
        runs.push(tail(kind, &[(DECAY, 0.3), (DIFFUSION, 1.0), (SIZE, 1.0)]));
    }
    runs.push(classic(&[]));
    runs.push(classic(&[(SIZE, 0.2), (PRE_DELAY, 0.1)]));
    for values in runs {
        let (seconds, shown) = Response::new(&values, RATE).tail_start().unwrap();
        let [left, _] = impulse(RATE, &values, 0.3);
        let first = left.iter().position(|x| x.abs() > 1e-6).unwrap();
        assert!((first as f32 / RATE - seconds).abs() < 0.001, "{values:?}");
        let level = db(energy(&left[first..first + 480])) as f32;
        assert!((level - shown).abs() < 3.0, "{values:?}: {level} {shown}");
    }
}

#[test]
fn the_level_stays_for_each_size_and_decay() {
    for kind in TANKS {
        let level = |size: f32, decay: f32| {
            let values = tail(
                kind,
                &[
                    (SIZE, size),
                    (DECAY, decay),
                    (DAMPING, 0.0),
                    (MODULATION, 0.0),
                ],
            );
            db(energy(&impulse(RATE, &values, 1.5 * decay + 0.4)[0]))
        };
        let usual = level(0.7, 2.0);
        for size in [0.0, 0.5, 1.0] {
            for decay in [0.3, 1.0, 3.0, 10.0] {
                let change = level(size, decay) - usual;
                assert!(
                    change.abs() < 2.0,
                    "{} {size} {decay}: {change}",
                    kind.name()
                );
            }
        }
    }
}

#[test]
fn the_sides_of_a_tail_are_different_and_safe_in_mono() {
    for kind in TANKS {
        let [left, right] = impulse(RATE, &tail(kind, &usual(kind)), 2.0);
        let both: f64 = left.iter().zip(&right).map(|(a, b)| f64::from(a * b)).sum();
        let alike = both / (energy(&left) * energy(&right)).sqrt();
        assert!(alike.abs() < 0.15, "{} {alike}", kind.name());
        let mono: Vec<f32> = left
            .iter()
            .zip(&right)
            .map(|(a, b)| (a + b) / 2.0)
            .collect();
        let change = db(energy(&mono)) - db((energy(&left) + energy(&right)) / 2.0);
        assert!((-4.0..-2.0).contains(&change), "{} {change}", kind.name());

        let [left, right] = impulse(RATE, &wet(kind, &[(WIDTH, 0.0)]), 0.5);
        let same = left.iter().zip(&right).all(|(a, b)| (a - b).abs() < 1e-6);
        assert!(same && peak(&left) > 0.01);

        // A sound on the left has its reflections on the left, and a tail on both sides.
        let left_only = |balance: f32| {
            let mut frames = vec![(0.0, 0.0); 24_000];
            frames[0].0 = 1.0;
            Reverb::new(RATE, &wet(kind, &[(BALANCE, balance)])).process_frames(&mut frames);
            sides(&frames).map(|side| energy(&side))
        };
        let [left, right] = left_only(-1.0);
        assert!(left > 0.1 && right == 0.0);
        let [left, right] = left_only(1.0);
        assert!((db(left) - db(right)).abs() < 3.0, "{left} {right}");
    }
}

/// The modulation bends the pitch by a few cents only.
#[test]
fn the_modulation_keeps_the_pitch() {
    let mut frames = sine(1_000.0, 0.5, 24_000);
    frames.resize(72_000, (0.0, 0.0));
    let values = tail(Kind::Hall, &[(MODULATION, 1.0), (DECAY, 4.0)]);
    Reverb::new(RATE, &values).process_frames(&mut frames);
    let [left, _] = sides(&frames);
    let level = |cents: f32| {
        magnitude(
            &left[26_400..],
            1_000.0 * 2.0_f32.powf(cents / 1_200.0),
            RATE,
        )
    };
    let best = (-60..=60)
        .map(|c| c as f32)
        .max_by(|a, b| level(*a).total_cmp(&level(*b)));
    assert!(best.unwrap().abs() <= 10.0, "{best:?}");
}

#[test]
fn the_ducking_makes_the_wet_sound_quiet_and_shows_it() {
    let run = |amount: f32, level: f32| {
        let mut device = Reverb::new(RATE, &wet(Kind::Hall, &[(DUCKING, amount)]));
        let mut frames = sine(1_000.0, level, 96_000);
        device.process_frames(&mut frames);
        let [left, _] = sides(&frames);
        (db(energy(&left[72_000..])), device.gain_reduction())
    };
    let loud = 10.0_f32.powf(-10.0 / 20.0);
    let (open, none) = run(0.0, loud);
    assert_eq!(none, 0.0);
    let (half, shown) = run(0.5, loud);
    assert!((open - half - 12.0).abs() < 0.2, "{}", open - half);
    assert!((shown + 12.0).abs() < 0.1, "{shown}");
    let (full, shown) = run(1.0, loud);
    assert!((open - full - 24.0).abs() < 0.2, "{}", open - full);
    assert!((shown + 24.0).abs() < 0.1, "{shown}");
    // Under -36 dB nothing changes.
    let quiet = 10.0_f32.powf(-37.0 / 20.0);
    assert_eq!(run(1.0, quiet), run(0.0, quiet));
}

/// The cuts work on the wet sound only, and the picture shows them.
#[test]
fn the_cuts_have_the_gain_of_the_picture() {
    let values = |changes: &[(usize, f32)]| tail(Kind::Room, changes);
    let open = octave_levels(&values(&[]));
    let cuts = values(&[(LOW_CUT, 500.0), (HIGH_CUT, 2_000.0)]);
    let cut = octave_levels(&cuts);
    let picture = Response::new(&cuts, RATE);
    assert_eq!(Response::new(&values(&[]), RATE).cut_db(100.0), 0.0);
    for (n, hz) in OCTAVES.into_iter().enumerate() {
        let (sound, shown) = (cut[n] - open[n], f64::from(picture.cut_db(hz)));
        assert!((sound - shown).abs() < 1.5, "{hz}: {sound} {shown}");
    }
}

fn octave_levels(values: &[f32]) -> [f64; 7] {
    let [left, _] = impulse(RATE, values, 2.0);
    OCTAVES.map(|hz| db(energy(&octave(&left, hz, RATE))))
}

/// The longest decay with the longest low decay does not grow, and its end is silence.
#[test]
fn the_longest_decay_is_stable() {
    for kind in TANKS {
        for size in [0.0, 1.0] {
            let long = [
                (SIZE, size),
                (DECAY, 30.0),
                (LOW_DECAY, 2.0),
                (LOW_FREQ, 1_000.0),
            ];
            let mut values = wet(kind, &long);
            values[DAMPING] = 0.0;
            let mut device = Reverb::new(RATE, &values);
            let mut frames = noise(480_000, 1.0);
            device.process_frames(&mut frames);
            let loudest = frames
                .iter()
                .fold(0.0_f32, |p, f| p.max(f.0.abs()).max(f.1.abs()));
            assert!(loudest < 4.0 * 2.0, "{} {size}: {loudest}", kind.name());
        }
        let mut device = Reverb::new(RATE, &wet(kind, &[(DECAY, 0.4)]));
        device.process_frames(&mut noise(4_800, 1.0));
        let mut rest = vec![(0.0, 0.0); 96_000];
        device.process_frames(&mut rest);
        let [left, right] = sides(&rest);
        assert!(!has_subnormal(&left) && !has_subnormal(&right));
        assert_eq!(rest[95_999], (0.0, 0.0));
        assert!(device.at_rest() && !device.has_echo());
    }
}

/// The size of the calls does not change a sample, also while values move.
#[test]
fn each_size_of_the_calls_gives_the_same_samples() {
    let run = |size: usize| {
        let mut device = Reverb::new(RATE, &wet(Kind::Hall, &[(DUCKING, 0.4), (DECAY, 0.3)]));
        let mut frames = noise(9_000, 0.5);
        frames.resize(70_000, (0.0, 0.0));
        frames.extend(noise(5_000, 0.5));
        let mut out = Vec::new();
        // The changes are at the same frame for each size.
        let changes = [
            (LOW_CUT, 200.0),
            (SIZE, 0.2),
            (TYPE, Kind::Plate.value()),
            (FREEZE, 1.0),
            (FREEZE, 0.0),
            (TYPE, Kind::Classic.value()),
            (TYPE, Kind::Room.value()),
            (MODULATION, 1.0),
        ];
        for (n, part) in frames.chunks_mut(1_120).enumerate() {
            if let Some((index, value)) = changes.get(n) {
                device.set_param(*index, *value);
            }
            for part in part.chunks_mut(size) {
                if size == 1 {
                    part[0] = device.process(part[0].0, part[0].1);
                } else {
                    device.process_frames(part);
                }
            }
            out.extend(part.iter().flat_map(|f| [f.0.to_bits(), f.1.to_bits()]));
        }
        assert!(out.contains(&0));
        out
    };
    let whole = run(1_120);
    for size in [1, 7, 32, 512] {
        assert!(run(size) == whole, "{size}");
    }
}

#[test]
fn a_short_list_of_values_is_an_old_reverb() {
    let device = Reverb::new(RATE, &defaults(&CLASSIC_PARAMS));
    assert_eq!(device.running, Kind::Classic);
    assert!(!device.at_rest() && !device.has_echo());
}
