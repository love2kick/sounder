use std::f32::consts::TAU;

use super::*;
use crate::analysis::{has_subnormal, magnitude, rms};
use crate::param::defaults;

mod oversampling;
mod shaping;

const RATE: f32 = 48_000.0;
const DELAY: usize = LATENCY as usize;

/// Give the default values with `changes`.
fn values(changes: &[(usize, f32)]) -> Vec<f32> {
    let mut values = defaults(&PARAMS);
    for (index, value) in changes {
        values[*index] = *value;
    }
    values
}

/// Give the changes that set `bands` bands of the type `kind`.
fn all(bands: usize, kind: Kind) -> Vec<(usize, f32)> {
    let mut changes = vec![(COUNT, bands as f32 - 1.0)];
    changes.extend(BAND.map(|band| (band.kind, kind.value())));
    changes
}

fn device(changes: &[(usize, f32)]) -> Distortion {
    Distortion::new(RATE, &values(changes))
}

/// Give noise from a fixed seed.
fn noise(frames: usize) -> Vec<(f32, f32)> {
    let mut seed = 1_u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / 8_388_608.0 - 1.0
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

fn run(device: &mut Distortion, input: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut frames = input.to_vec();
    device.process_frames(&mut frames);
    frames
}

fn left(frames: &[(f32, f32)]) -> Vec<f32> {
    frames.iter().map(|frame| frame.0).collect()
}

/// Give the gain in dB of a sine through a device after it settles.
fn gain_db(device: &mut Distortion, hz: f32) -> f32 {
    let out = left(&run(device, &sine(hz, 0.5, 48_000)));
    20.0 * (rms(&out[24_000..]) / (0.5 * std::f32::consts::FRAC_1_SQRT_2)).log10()
}

#[test]
fn the_parameters_have_their_places() {
    assert_eq!(PARAMS.len(), 84);
    let names: Vec<&str> = PARAMS[..7].iter().map(|info| info.name).collect();
    let main = [
        "Input", "Output", "Mix", "Bands", "Split 1", "Split 2", "Split 3",
    ];
    assert_eq!(names, main);
    assert!(PARAMS[..7].iter().all(|info| info.group == "Main"));
    let words = [
        "state",
        "type",
        "drive",
        "shape",
        "bias",
        "filter",
        "cutoff",
        "resonance",
        "level",
        "pan",
        "mix",
        "gate",
        "gate amount",
        "gate release",
        "dynamics",
        "feedback",
        "feedback freq",
        "feedback spread",
        "width",
    ];
    for (n, band) in BAND.iter().enumerate() {
        assert_eq!(band.state, 7 + 11 * n);
        assert_eq!(band.mix, 17 + 11 * n);
        // The parameters of version 34 are after all others.
        assert_eq!(band.gate, 51 + 8 * n);
        assert_eq!(band.width, 58 + 8 * n);
        for (index, word) in band.all().into_iter().zip(words) {
            assert_eq!(PARAMS[index].name, format!("Band {} {word}", n + 1));
            assert_eq!(PARAMS[index].group, format!("Band {}", n + 1));
            assert_eq!(band_of(index), Some(n));
        }
    }
    assert_eq!(band_of(SPLIT + 2), None);
    assert_eq!(band_of(SOLO), None);
    let start = values(&[]);
    assert_eq!(bands_of_value(start[COUNT]), 2);
    assert_eq!(Kind::from_value(start[BAND[0].kind]), Kind::Clean);
    assert_eq!(Kind::from_value(start[BAND[1].kind]), Kind::Soft);
}

#[test]
fn one_clean_band_gives_the_input_later_bit_for_bit() {
    let input = noise(5_000);
    let out = run(&mut device(&all(1, Kind::Clean)), &input);
    assert_eq!(out[DELAY..], input[..input.len() - DELAY]);
    assert!(out[..DELAY].iter().all(|frame| *frame == (0.0, 0.0)));
    // The drive, the shape and the bias of a clean band do nothing.
    let mut changes = all(1, Kind::Clean);
    changes.extend([(BAND[0].drive, 40.0), (BAND[0].bias, 1.0)]);
    assert_eq!(run(&mut device(&changes), &input), out);
}

/// The clean low band of a new device stays clean next to a driven band.
#[test]
fn a_clean_low_band_has_no_harmonics() {
    let out = left(&run(
        &mut device(&[(BAND[1].drive, 40.0)]),
        &sine(50.0, 0.5, 48_000),
    ));
    let clean = magnitude(&out[24_000..], 50.0, RATE);
    let mut low = device(&[(BAND[1].state, STATE_MUTE)]);
    let alone = left(&run(&mut low, &sine(50.0, 0.5, 48_000)));
    let first = magnitude(&alone[24_000..], 50.0, RATE);
    for hz in [100.0, 150.0, 200.0, 250.0] {
        let part = magnitude(&alone[24_000..], hz, RATE);
        assert!(part < first * 1e-5, "{hz} Hz: {part}");
    }
    assert!((clean / first - 1.0).abs() < 0.2, "{clean} {first}");
}

/// The dry path has the phase of the bands: no frequency gets lower at any mix.
#[test]
fn clean_bands_are_flat_at_each_mix() {
    for bands in 1..=BANDS {
        for mix in [0.0, 0.5, 1.0] {
            let mut changes = all(bands, Kind::Clean);
            changes.push((MIX, mix));
            // The mix of a band and a bypass have the same delay.
            changes.extend([(BAND[1].mix, 0.5), (BAND[2].state, STATE_BYPASS)]);
            for hz in [20.0, 60.0, 150.0, 1_200.0, 5_000.0, 16_000.0] {
                let db = gain_db(&mut device(&changes), hz);
                assert!(db.abs() < 0.2, "{bands} bands, mix {mix}, {hz} Hz: {db}");
            }
        }
    }
}

/// With a drive that does not clip, the mix with the dry signal keeps the
/// low end and the splits.
#[test]
fn a_mix_with_driven_bands_does_not_get_thin() {
    for mix in [0.3, 0.5, 0.8] {
        let mut changes = all(4, Kind::Soft);
        changes.push((MIX, mix));
        changes.extend(BAND.map(|band| (band.drive, -12.0)));
        for hz in [40.0, 60.0, 150.0, 1_200.0, 5_000.0, 12_000.0] {
            let db = gain_db(&mut device(&changes), hz);
            assert!(db.abs() < 0.5, "mix {mix}, {hz} Hz: {db}");
        }
    }
}

#[test]
fn drive_keeps_the_level_of_each_type() {
    for kind in Kind::ALL {
        for drive in [0.0, 12.0, 24.0, 36.0, 48.0] {
            let mut changes = all(1, kind);
            changes.push((BAND[0].drive, drive));
            let input = sine(200.0, 0.251, 24_000);
            let out = left(&run(&mut device(&changes), &input));
            let db = 20.0 * (rms(&out[12_000..]) / rms(&left(&input[12_000..]))).log10();
            assert!(db.abs() < 1.5, "{kind:?} at {drive} dB: {db}");
        }
    }
}

#[test]
fn each_type_keeps_silence_and_has_no_dc() {
    for kind in Kind::ALL {
        for bias in [-1.0, 1.0] {
            let mut changes = all(2, kind);
            changes.extend(BAND.map(|band| (band.bias, bias)));
            changes.extend(BAND.map(|band| (band.shape, 0.5)));
            let out = run(&mut device(&changes), &[(0.0, 0.0); 2_000]);
            assert!(out.iter().all(|frame| *frame == (0.0, 0.0)), "{kind:?}");
            let out = left(&run(&mut device(&changes), &sine(300.0, 0.5, 60_000)));
            assert!(out.iter().all(|y| y.is_finite()));
            // A whole number of periods.
            let mean = out[48_000..57_600].iter().sum::<f32>() / 9_600.0;
            assert!(mean.abs() < 1e-4, "{kind:?} {bias}: {mean}");
        }
    }
}

/// The parts of a driven 5 kHz sine that are no harmonics are low.
#[test]
fn oversampling_keeps_aliasing_low() {
    let alias = |kind: Kind| {
        let mut changes = all(1, kind);
        changes.push((BAND[0].drive, 24.0));
        let out = left(&run(&mut device(&changes), &sine(5_000.0, 0.251, 14_400)));
        let part = |hz| magnitude(&out[4_800..], hz, RATE);
        // The odd harmonics from the 13th fold to these frequencies at 96 kHz.
        let worst = [31_000.0, 21_000.0, 11_000.0, 1_000.0, 9_000.0, 19_000.0]
            .map(|hz: f32| hz.min(RATE - hz))
            .into_iter()
            .map(part)
            .fold(0.0, f32::max);
        20.0 * (worst / part(5_000.0)).log10()
    };
    let (soft, hard) = (alias(Kind::Soft), alias(Kind::Hard));
    println!("aliasing: Soft {soft:.1} dB, Hard {hard:.1} dB");
    assert!(soft < -50.0, "{soft}");
    assert!(hard < -25.0, "{hard}");
}

/// Give the largest change of the step from frame to frame over what a sine
/// of 100 Hz with a level of `amplitude` has.
fn largest_step(out: &[f32], amplitude: f32) -> f32 {
    let sine = amplitude * TAU * 100.0 / RATE;
    let step = |pair: &[f32]| (pair[1] - pair[0]).abs();
    out.windows(2).map(step).fold(0.0, f32::max) - sine
}

/// No change of a step parameter, of the number of bands or of the solo has a
/// click: a sine stays a line.
#[test]
fn a_change_while_the_song_plays_has_no_click() {
    let [low, mid, ..] = BAND;
    let changes: &[(&str, usize, &[f32])] = &[
        ("type", low.kind, &[0.0, 1.0, 5.0, 9.0, 0.0]),
        ("filter", low.filter, &[1.0, 2.0, 3.0, 0.0]),
        ("bands", COUNT, &[2.0, 0.0, 3.0, 1.0]),
        ("state", low.state, &[1.0, 2.0, 1.0, 0.0, 2.0, 0.0]),
        ("solo", SOLO, &[1.0, 2.0, 0.0]),
        ("drive", low.drive, &[6.0, 0.0]),
        ("split", SPLIT, &[60.0, 2_000.0, 100.0]),
        ("cutoff", mid.cutoff, &[60.0, 5_000.0]),
        ("mix", MIX, &[0.0, 1.0]),
        ("oversampling", OVERSAMPLING, &[1.0, 0.0, 1.0]),
    ];
    let mut start = all(2, Kind::Soft);
    start.extend(BAND.map(|band| (band.drive, 0.0)));
    start.extend([(mid.filter, 1.0), (mid.cutoff, 3_000.0)]);
    let input = sine(100.0, 0.25, 48_000);
    for (name, index, steps) in changes {
        // Quick changes also hit a fade that still runs.
        for gap in [150, 2_000] {
            let mut device = device(&start);
            let mut out = run(&mut device, &input[..9_600]);
            let rest = input[9_600..].chunks(gap);
            for (n, part) in rest.enumerate() {
                if let Some(value) = steps.get(n) {
                    device.set_param(*index, *value);
                }
                out.extend(run(&mut device, part));
            }
            let step = largest_step(&left(&out)[4_800..], 0.25);
            assert!(step < 0.02, "{name} each {gap} frames: {step}");
        }
    }
}

/// A band that automation or a preset drives into another one does not get
/// louder on the way than its two ends.
#[test]
fn a_jump_of_the_drive_keeps_the_level() {
    for kind in [Kind::Soft, Kind::Fold, Kind::Crush] {
        let mut changes = all(1, kind);
        changes.push((BAND[0].drive, 0.0));
        let mut device = device(&changes);
        let input = sine(1_000.0, 0.25, 4_800);
        run(&mut device, &input);
        device.set_param(BAND[0].drive, 48.0);
        let out = left(&run(&mut device, &input));
        let peak = out.iter().fold(0.0_f32, |peak, y| peak.max(y.abs()));
        assert!(peak < 0.6, "{kind:?}: {peak}");
    }
}

#[test]
fn a_solo_and_a_mute_leave_the_right_bands() {
    let tones = |device: &mut Distortion| {
        let low = sine(60.0, 0.2, 24_000);
        let high = sine(6_000.0, 0.2, 24_000);
        let input: Vec<_> = (low.iter().zip(&high))
            .map(|(a, b)| (a.0 + b.0, a.1 + b.1))
            .collect();
        let out = left(&run(device, &input));
        [60.0, 6_000.0].map(|hz| magnitude(&out[12_000..], hz, RATE))
    };
    let mut half = device(&[(COUNT, 1.0), (SPLIT, 600.0), (MIX, 0.5)]);
    let both = tones(&mut half);
    assert!(both.iter().all(|level| *level > 0.15), "{both:?}");
    // The solo also takes the other bands from the dry signal.
    half.set_param(SOLO, 1.0);
    let [low, high] = tones(&mut half);
    assert!(low > 0.15 && high < 1e-3, "{low} {high}");
    half.set_param(SOLO, 2.0);
    let [low, high] = tones(&mut half);
    assert!(low < 1e-3 && high > 0.15, "{low} {high}");
    // New values of the project end the solo.
    half.set_params(&values(&[(COUNT, 1.0), (SPLIT, 600.0), (MIX, 0.5)]));
    let [low, high] = tones(&mut half);
    assert!(low > 0.15 && high > 0.15, "{low} {high}");
    half.set_params(&values(&[(SPLIT, 600.0), (BAND[0].state, STATE_MUTE)]));
    let [low, high] = tones(&mut half);
    assert!(low < 1e-3 && high > 0.15, "{low} {high}");
}

#[test]
fn the_size_of_the_parts_does_not_change_the_samples() {
    let mut start = all(4, Kind::Tube);
    start.extend([(MIX, 0.7), (BAND[1].filter, 2.0), (BAND[2].pan, 0.4)]);
    start.push((BAND[3].kind, Kind::Slew.value()));
    let moves = [
        (BAND[0].drive, 30.0),
        (BAND[1].kind, Kind::Fold.value()),
        (COUNT, 1.0),
        (SPLIT, 700.0),
        (BAND[1].shape, 0.8),
        (OUTPUT, -6.0),
    ];
    let input = noise(12_000);
    let run_parts = |size: usize| {
        let mut device = device(&start);
        let mut out = Vec::new();
        for (n, block) in input.chunks(1_000).enumerate() {
            if let Some((index, value)) = n.checked_sub(2).and_then(|n| moves.get(n)) {
                device.set_param(*index, *value);
            }
            for part in block.chunks(size) {
                out.extend(run(&mut device, part));
            }
        }
        out
    };
    let whole = run_parts(1_000);
    for size in [1, 7, 32] {
        assert_eq!(run_parts(size), whole, "{size}");
    }
    let mut frames = device(&start);
    let mut blocks = device(&start);
    let (mut l, mut r): (Vec<f32>, Vec<f32>) = input.iter().copied().unzip();
    blocks.process_block(&mut l, &mut r);
    for (n, frame) in input.iter().enumerate() {
        assert_eq!(frames.process(frame.0, frame.1), (l[n], r[n]), "{n}");
    }
}

/// A mono input runs one channel. The samples are the ones of the path for
/// two channels, also with a pan.
#[test]
fn a_mono_input_gives_the_samples_of_the_two_channel_path() {
    let mut start = all(3, Kind::Tube);
    start.extend([(MIX, 0.6), (BAND[1].pan, -0.5), (BAND[2].filter, 1.0)]);
    let (mut mono, mut stereo) = (device(&start), device(&start));
    stereo.mono = false;
    let input: Vec<_> = noise(6_000).iter().map(|x| (x.0, x.0)).collect();
    let out = run(&mut mono, &input);
    assert!(mono.mono && out[3_000].0 != out[3_000].1);
    assert_eq!(out, run(&mut stereo, &input));
    // The first stereo input: the right channel goes on from the left state.
    let input = noise(1_000);
    assert_eq!(run(&mut mono, &input), run(&mut stereo, &input));
    assert!(!mono.mono);
}

#[test]
fn silence_after_a_sound_ends_and_lets_the_device_skip() {
    sounder_core::denormal::flush_denormals();
    let mut changes = all(4, Kind::Hard);
    changes.push((BAND[0].filter, 1.0));
    let mut device = device(&changes);
    run(&mut device, &sine(60.0, 0.5, 9_600));
    assert!(!device.skip_silence(256));
    let tail = left(&run(&mut device, &[(0.0, 0.0); 96_000]));
    assert!(!has_subnormal(&tail));
    assert!(device.skip_silence(256));
    device.set_param(BAND[0].level, -6.0);
    assert!(!device.skip_silence(256), "a ramp runs");
    run(&mut device, &[(0.0, 0.0); 2_000]);
    assert!(device.skip_silence(256));
    device.set_param(BAND[0].kind, Kind::Fuzz.value());
    assert!(!device.skip_silence(256), "a fade runs");
    run(&mut device, &[(0.0, 0.0); 2_000]);
    assert!(device.skip_silence(256));
    device.reset();
    let out = run(&mut device, &[(0.0, 0.0); 100]);
    assert!(out.iter().all(|frame| *frame == (0.0, 0.0)));
}

/// The values of automation: splits that cross and steps in each part.
#[test]
fn automation_of_all_values_stays_finite() {
    let mut device = device(&all(4, Kind::Soft));
    let input = noise(32);
    let mut seed = 7_u32;
    for _ in 0..4_000 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let index = (seed >> 8) as usize % (PARAM_COUNT + 2);
        let part = (seed >> 16) as f32 / 65_536.0;
        let value = PARAMS
            .get(index)
            .map_or(part * 5.0, |info| info.from_normalized(part));
        device.set_param(index, value);
        for frame in run(&mut device, &input) {
            assert!(frame.0.is_finite() && frame.1.abs() < 1_000.0, "{index}");
        }
    }
    device.set_param(PARAM_COUNT + 9, 1.0);
}

/// The curve of the window is the level of the band in the device.
#[test]
fn the_response_is_the_gain_of_the_device() {
    for filter in [0.0, 1.0, 2.0, 3.0] {
        let mut changes = all(3, Kind::Clean);
        changes.extend([
            (BAND[1].filter, filter),
            (BAND[1].cutoff, 700.0),
            (BAND[1].resonance, 3.0),
            (BAND[1].level, -6.0),
        ]);
        let curve = Response::new(&values(&changes), RATE);
        for hz in [100.0, 700.0, 2_000.0] {
            let mut device = device(&changes);
            device.set_param(SOLO, 2.0);
            let (gain, expected) = (gain_db(&mut device, hz), curve.band_db(1, hz));
            assert!((gain - expected).abs() < 0.1, "{hz}: {gain} {expected}");
        }
        assert_eq!(curve.bands(), 3);
        assert_eq!(curve.splits(), [150.0, 1_200.0]);
        assert_eq!(curve.range(0), (20.0, 150.0));
        assert_eq!(curve.range(1), (150.0, 1_200.0));
        assert_eq!(curve.range(2), (1_200.0, 20_000.0));
    }
}

/// The transfer curve of the window is what the device does with a slow signal.
#[test]
fn the_transfer_curve_is_the_curve_of_the_device() {
    for kind in Kind::ALL {
        let mut changes = all(1, kind);
        changes.extend([(BAND[0].drive, 15.0), (BAND[0].shape, 0.2)]);
        let transfer = Response::new(&values(&changes), RATE).transfer(0);
        let gain = transfer.curve.compensation(transfer.drive);
        let input = sine(150.0, 0.5, 9_600);
        let out = left(&run(&mut device(&changes), &input));
        for n in (4_800..9_600).step_by(37) {
            let expected = transfer.at(input[n - DELAY].0) * gain;
            // The DC blocker, the filter of the oversampler at a corner, and the slew.
            assert!(
                (out[n] - expected).abs() < 0.12,
                "{kind:?} {n}: {} {expected}",
                out[n]
            );
        }
    }
}

#[test]
fn the_watched_band_gives_its_level_after_the_drive() {
    let mut device = device(&all(1, Kind::Soft));
    assert!(device.display_value().is_nan());
    device.set_param(WATCH, 1.0);
    run(&mut device, &sine(200.0, 0.1, 4_800));
    // -20 dB and a drive of 12 dB.
    let level = device.display_value();
    assert!((level + 8.0).abs() < 0.3, "{level}");
    run(&mut device, &[(0.0, 0.0); 28_800]);
    assert!(device.display_value() < level - 15.0);
    device.set_param(WATCH, 0.0);
    assert!(device.display_value().is_nan());
}
