use super::*;
use crate::analysis::{has_subnormal, magnitude, rms};
use crate::effects::testing::Noise;
use crate::param::defaults;

const RATE: f32 = 48_000.0;

fn sine(hz: f32, n: usize) -> f32 {
    0.5 * (std::f64::consts::TAU * f64::from(hz) * n as f64 / f64::from(RATE)).sin() as f32
}

fn with(changes: &[(usize, f32)]) -> Vocoder {
    let mut params = defaults(&PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    Vocoder::new(RATE, &params)
}

/// Run `frames` frames with a modulator and a mono carrier. Give both sides.
fn run(
    device: &mut Vocoder,
    frames: usize,
    modulator: impl Fn(usize) -> f32,
    carrier: impl Fn(usize) -> f32,
) -> [Vec<f32>; 2] {
    let mut out = [Vec::with_capacity(frames), Vec::with_capacity(frames)];
    for n in 0..frames {
        let (x, side) = (modulator(n), carrier(n));
        device.set_sidechain(side, side);
        let (left, right) = device.process(x, x);
        out[0].push(left);
        out[1].push(right);
    }
    out
}

/// A sound with all frequencies: a pulse at 50 Hz.
fn buzz(n: usize) -> f32 {
    if n.is_multiple_of(960) { 1.0 } else { 0.0 }
}

#[test]
fn silent_modulator_gives_silence() {
    let mut device = Vocoder::new(RATE, &defaults(&PARAMS));
    for n in 0..4_800 {
        device.set_sidechain(sine(300.0, n), sine(300.0, n));
        assert_eq!(device.process(0.0, 0.0), (0.0, 0.0));
    }
}

#[test]
fn carrier_passes_where_the_modulator_has_energy() {
    // The modulator at the center of band 9 of 16 (1166 Hz), the carrier
    // with that frequency and 6 kHz: only the first passes.
    let center = band_hz(100.0, 10_000.0, 16, 8);
    let mut device = Vocoder::new(RATE, &defaults(&PARAMS));
    let carrier = |n| sine(center, n) + sine(6_000.0, n);
    let [out, _] = run(&mut device, 48_000, |n| sine(center, n), carrier);
    let passed = magnitude(&out[9_600..], center, RATE);
    let blocked = magnitude(&out[9_600..], 6_000.0, RATE);
    assert!(passed > 10.0 * blocked, "{passed} {blocked}");
    assert!(!has_subnormal(&out));
}

#[test]
fn pitch_carrier_follows_the_pitch_of_the_modulator() {
    for hz in [110.0, 220.0, 330.0] {
        let mut device = with(&[(CARRIER, 2.0)]);
        let [out, _] = run(&mut device, 24_000, |n| sine(hz, n), |_| 0.0);
        let found = device.pitch.hz;
        assert!((found - hz).abs() < hz * 0.02, "{hz}: {found}");
        // The output has the fundamental of the modulator.
        assert!(magnitude(&out[12_000..], hz, RATE) > 0.01, "{hz}");
    }
}

#[test]
fn noise_carrier_needs_no_sidechain() {
    let mut device = with(&[(CARRIER, 1.0)]);
    let [out, _] = run(&mut device, 9_600, |n| sine(500.0, n), |_| 0.0);
    assert!(rms(&out[4_800..]) > 0.01);
}

/// The modulator at 1 kHz opens the carrier an octave higher with a shift of 12 semitones.
#[test]
fn the_formant_shift_moves_the_bands_of_the_carrier() {
    let center = band_hz(100.0, 10_000.0, 16, 7);
    for shift in [-12.0, 0.0, 12.0] {
        let mut device = with(&[(FORMANT, shift), (WIDTH, 0.0)]);
        let places = [0.5, 1.0, 2.0].map(|factor| center * factor);
        let carrier = |n| places.iter().map(|hz| sine(*hz, n)).sum();
        let [out, _] = run(&mut device, 48_000, |n| sine(center, n), carrier);
        let levels = places.map(|hz| magnitude(&out[9_600..], hz, RATE));
        let loudest = (0..3).max_by(|a, b| levels[*a].total_cmp(&levels[*b]));
        let wanted = (shift / 12.0 + 1.0) as usize;
        assert_eq!(loudest, Some(wanted), "{shift}: {levels:?}");
    }
}

/// A band has the gain of its points, and the lowest gain is silence.
#[test]
fn a_band_gain_changes_its_band_only() {
    let (low, high) = (
        band_hz(100.0, 10_000.0, 32, 8),
        band_hz(100.0, 10_000.0, 32, 24),
    );
    let level = |changes: &[(usize, f32)]| {
        let mut device = with(&[&[(BANDS, 3.0), (WIDTH, 0.0)], changes].concat());
        let both = |n| sine(low, n) + sine(high, n);
        let [out, _] = run(&mut device, 24_000, both, both);
        [low, high].map(|hz| 20.0 * magnitude(&out[9_600..], hz, RATE).log10())
    };
    let plain = level(&[]);
    let around =
        |db: f32| -> Vec<(usize, f32)> { (20..29).map(|n| (FIRST_GAIN + n, db)).collect() };
    for (db, wanted) in [(-12.0, -12.0), (12.0, 12.0)] {
        let changed = level(&around(db));
        assert!((changed[0] - plain[0]).abs() < 0.1, "{changed:?} {plain:?}");
        let by = changed[1] - plain[1];
        assert!((by - wanted).abs() < 0.7, "{by} dB");
    }
    // All bands at the lowest gain: silence.
    let silent: Vec<_> = (0..GAIN_POINTS)
        .map(|n| (FIRST_GAIN + n, SILENT_DB))
        .collect();
    let mut device = with(&silent);
    let [out, _] = run(&mut device, 4_800, buzz, buzz);
    assert!(out.iter().all(|x| *x == 0.0));
}

/// The points keep their places, so a curve has the same form with each number of bands.
#[test]
fn a_curve_keeps_its_form_with_another_number_of_bands() {
    for count in [8, 16, 24, 32] {
        let ranges: Vec<_> = (0..count).map(|band| points_of_band(band, count)).collect();
        // Each point belongs to one band.
        assert_eq!((ranges[0].start, ranges[count - 1].end), (0, GAIN_POINTS));
        assert!(ranges.windows(2).all(|pair| pair[0].end == pair[1].start));
        assert!(ranges.iter().all(|range| !range.is_empty()));
        // A slope from -31 dB to 0 dB.
        let slope = std::array::from_fn(|n| n as f32 - 31.0);
        let gains = band_gains_db(&slope, count);
        for (band, gain) in gains[..count].iter().enumerate() {
            let wanted = band as f32 / (count - 1) as f32 * 31.0 - 31.0;
            assert!(
                (gain - wanted).abs() <= 1.0,
                "{count} {band}: {gain} {wanted}"
            );
        }
        // A band that a person sets has exactly this value.
        let mut points = slope;
        points_of_band(3, count).for_each(|n| points[n] = -7.5);
        assert_eq!(band_gains_db(&points, count)[3], -7.5);
        assert_eq!(band_gains_db(&[0.0; GAIN_POINTS], count), [0.0; MAX_BANDS]);
    }
}

#[test]
fn the_spread_moves_each_second_band_to_the_other_side() {
    let centers = [6, 7].map(|band| band_hz(100.0, 10_000.0, 16, band));
    let mut device = with(&[(SPREAD, 1.0), (WIDTH, 0.0)]);
    let both = |n| sine(centers[0], n) + sine(centers[1], n);
    let sides = run(&mut device, 48_000, both, both);
    let level = |side: usize, tone: usize| magnitude(&sides[side][9_600..], centers[tone], RATE);
    assert!(level(0, 0) > 5.0 * level(1, 0));
    assert!(level(1, 1) > 5.0 * level(0, 1));
}

/// Noise at the input is a consonant: noise or the voice comes to the output. A vowel is not.
#[test]
fn the_consonants_bring_the_high_sound_of_the_voice() {
    // The carrier has no high sound.
    let carrier = |n| sine(200.0, n);
    let hiss: Vec<f32> = {
        let mut noise = Noise(3);
        let mut last = 0.0;
        let high = |x: f32| x - std::mem::replace(&mut last, x);
        (0..24_000).map(|_| noise.next() * 0.2).map(high).collect()
    };
    let vowel = |n: usize| {
        (1..12)
            .map(|k| sine(200.0 * k as f32, n) / (k * k) as f32)
            .sum()
    };
    // The sound over 3 kHz.
    let high = |out: &[f32]| {
        let mut filter = crate::filter::Svf::new();
        let c = crate::filter::SvfCoefficients::new(3_000.0, 1.4, RATE);
        let high = out.iter().map(|x| filter.process_with(*x, &c).high);
        rms(&high.collect::<Vec<_>>()[4_800..])
    };
    for kind in [0.0, 1.0] {
        let values = [(CONSONANTS, 1.0), (CONSONANT_TYPE, kind)];
        let [off, _] = run(&mut with(&[]), 24_000, |n| hiss[n], carrier);
        let [on, _] = run(&mut with(&values), 24_000, |n| hiss[n], carrier);
        assert!(
            high(&on) > 20.0 * high(&off),
            "{} {}",
            high(&on),
            high(&off)
        );
        let [off, _] = run(&mut with(&[]), 24_000, vowel, carrier);
        let [on, _] = run(&mut with(&values), 24_000, vowel, carrier);
        assert!(
            high(&on) < 1.5 * high(&off) + 1e-4,
            "{} {}",
            high(&on),
            high(&off)
        );
    }
    // A closed gate has no consonants.
    let shut = [(CONSONANTS, 1.0), (CONSONANT_TYPE, 1.0), (GATE, 0.0)];
    let [out, _] = run(&mut with(&shut), 24_000, |n| hiss[n], carrier);
    assert_eq!(high(&out), 0.0);
}

#[test]
fn the_gate_keeps_quiet_sound_out() {
    for (level, is_open) in [(0.02, false), (0.5, true)] {
        let mut device = with(&[(GATE, -20.0)]);
        let modulator = |n| level * 2.0 * sine(500.0, n);
        let [out, _] = run(&mut device, 24_000, modulator, buzz);
        assert_eq!(rms(&out[12_000..]) > 1e-3, is_open, "{level}");
        if !is_open {
            assert!(out.iter().all(|x| *x == 0.0));
        }
    }
}

/// The bands stay when the voice ends, until the freeze goes off.
#[test]
fn a_freeze_holds_the_bands() {
    let mut device = with(&[]);
    run(&mut device, 24_000, |n| sine(500.0, n), buzz);
    device.set_param(FREEZE, 1.0);
    let voice = run(&mut device, 9_600, |n| sine(500.0, n), buzz);
    assert!(device.has_echo());
    let held = run(&mut device, 96_000, |_| 0.0, buzz);
    let [a, b] = [&voice[0], &held[0]].map(|out| rms(&out[out.len() - 4_800..]));
    assert!((a / b - 1.0).abs() < 0.05, "{a} {b}");
    device.set_param(FREEZE, 0.0);
    assert!(!device.has_echo());
    let [after, _] = run(&mut device, 48_000, |_| 0.0, buzz);
    assert!(rms(&after[43_200..]) < 1e-4);
}

/// A project that starts with the freeze on holds the first sound, not silence.
#[test]
fn a_freeze_at_the_start_waits_for_a_sound() {
    let mut device = with(&[(FREEZE, 1.0)]);
    run(&mut device, 9_600, |_| 0.0, buzz);
    assert!(!device.freeze.is_held());
    run(&mut device, 24_000, |n| sine(500.0, n), buzz);
    assert!(device.freeze.is_held());
    let [held, _] = run(&mut device, 9_600, |_| 0.0, buzz);
    assert!(rms(&held[4_800..]) > 1e-3);
}

/// A change can make a held tone louder or quieter, but no step of the output is larger than the
/// ones of a tone with the level around it.
#[test]
fn no_change_makes_a_click() {
    const HZ: f32 = 300.0;
    let period = (RATE / HZ) as usize;
    for (index, value) in [
        (BANDS, 3.0),
        (BANDS, 0.0),
        (CARRIER, 1.0),
        (LOW, 400.0),
        (HIGH, 3_000.0),
        (FORMANT, 7.0),
        (WIDTH, 0.0),
        (SPREAD, 1.0),
        (FIRST_GAIN + 8, SILENT_DB),
        (FREEZE, 1.0),
        (GATE, -1.0),
    ] {
        let mut device = with(&[]);
        run(&mut device, 48_000, |n| sine(HZ, n), |n| sine(HZ, n));
        device.set_param(index, value);
        // The noise itself has large steps: only the end of the old sound counts.
        let frames = if index == CARRIER { 480 } else { 9_600 };
        let later = |n| sine(HZ, 48_000 + n);
        let [out, _] = run(&mut device, frames, later, later);
        for (n, pair) in out.windows(2).enumerate() {
            let around = &out[n.saturating_sub(period)..(n + period).min(frames)];
            let level = around.iter().fold(0.0_f32, |top, x| top.max(x.abs()));
            let largest = level * std::f32::consts::TAU * HZ / RATE;
            let step = (pair[1] - pair[0]).abs();
            assert!(step < 1.5 * largest + 1e-5, "{index} {n}: {step} {largest}");
        }
    }
}

/// The filters have their exact values after a movement: the same samples as a new device.
#[test]
fn the_filters_are_exact_after_a_movement() {
    let end = [(LOW, 230.0), (HIGH, 7_000.0), (FORMANT, 3.0), (WIDTH, 0.8)];
    let mut moved = with(&[(BANDS, 3.0), (WIDTH, 0.1)]);
    for (index, value) in end {
        moved.set_param(index, value);
    }
    run(&mut moved, 2_000, |_| 0.0, |_| 0.0);
    let fresh = with(&[&end[..], &[(BANDS, 3.0)]].concat());
    let (mut moved, mut fresh) = (moved, fresh);
    let a = run(&mut moved, 9_600, buzz, |n| buzz(n + 77));
    let b = run(&mut fresh, 9_600, buzz, |n| buzz(n + 77));
    assert_eq!(a, b);
}

/// The points for the window have the levels of the sound, and do not change it.
#[test]
fn the_trace_shows_the_bands() {
    let center = band_hz(100.0, 10_000.0, 16, 8);
    let (mut device, mut quiet) = (with(&[]), with(&[]));
    device.set_traced(true);
    let tone = |n| sine(center, n);
    let traced = run(&mut device, 24_000, tone, tone);
    assert_eq!(traced, run(&mut quiet, 24_000, tone, tone));
    assert_eq!(quiet.take_trace(0.005), None);
    let point = device.take_trace(0.005).unwrap();
    assert!((point.level + 6.0).abs() < 0.1 && (point.output + 6.0).abs() < 0.1);
    let SoundParts::Bank(bank) = point.parts else {
        panic!("{:?}", point.parts);
    };
    let level = |band: usize| bank.modulator[band].db();
    assert!((level(8) + 7.0).abs() < 1.5, "{}", level(8));
    assert!(level(2) < -30.0 && level(20) == -120.0);
    let output = bank.output[8].db();
    assert!((output - level(8) + 6.0).abs() < 2.0, "{output}");
}

/// The device gives the same samples for each size of the blocks.
#[test]
fn the_size_of_a_block_does_not_change_the_sound() {
    let values = [
        (FORMANT, 4.0),
        (CONSONANTS, 0.7),
        (SPREAD, 0.5),
        (GATE, -50.0),
    ];
    let play = |sizes: &[usize]| {
        let mut device = with(&values);
        let (mut out, mut noise, mut n) = (Vec::new(), Noise(9), 0);
        for size in sizes.iter().cycle() {
            let mut block: Vec<_> = (0..*size).map(|_| (noise.next(), 0.0)).collect();
            device.process_frames(&mut block);
            let _ = device.take_trace(0.001);
            out.extend(block);
            n += size;
            if n > 20_000 {
                out.truncate(20_000);
                return out;
            }
        }
        out
    };
    let whole = play(&[256]);
    for sizes in [&[32][..], &[96], &[240], &[441], &[1, 7, 512]] {
        assert!(play(sizes) == whole, "{sizes:?}");
    }
}
