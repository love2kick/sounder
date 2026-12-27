//! Tests of the oversampling 4x.

use super::*;

/// The parameters of the band in most tests.
const B: BandParams = BAND[0];

/// Give `changes` with the oversampling 4x.
fn fourfold(changes: &[(usize, f32)]) -> Vec<(usize, f32)> {
    let mut changes = changes.to_vec();
    changes.push((OVERSAMPLING, 1.0));
    changes
}

/// Run `input` in blocks of 100 frames. Set the oversampling to the values of
/// `steps`, one after each `gap` blocks.
fn switched(
    changes: &[(usize, f32)],
    input: &[(f32, f32)],
    steps: &[f32],
    gap: usize,
) -> Vec<(f32, f32)> {
    let mut device = device(changes);
    let mut out = Vec::new();
    for (n, block) in input.chunks(100).enumerate() {
        if n % gap == 0
            && let Some(step) = (n / gap).checked_sub(1).and_then(|n| steps.get(n))
        {
            device.set_param(OVERSAMPLING, *step);
        }
        out.extend(run(&mut device, block));
    }
    out
}

/// Give the largest difference of two outputs.
fn difference(a: &[(f32, f32)], b: &[(f32, f32)]) -> f32 {
    let pairs = a.iter().zip(b);
    pairs.fold(0.0, |most, (a, b)| {
        most.max((a.0 - b.0).abs()).max((a.1 - b.1).abs())
    })
}

#[test]
fn the_oversampling_is_the_last_parameter_and_2x_is_the_default() {
    assert_eq!(OVERSAMPLING, 83);
    let info = &PARAMS[OVERSAMPLING];
    assert_eq!((info.name, info.steps), ("Oversampling", &["2x", "4x"][..]));
    assert_eq!((info.default, info.group), (0.0, "Main"));
    assert_eq!(band_of(OVERSAMPLING), None);
}

/// Give the level of all that is no harmonic of a sine near `hz`, against the harmonics.
fn aliasing(changes: &[(usize, f32)], hz: f32) -> f32 {
    const FRAMES: usize = 4_800;
    // A whole number of periods, and no factor in common with the frames.
    let periods = (hz / 10.0) as usize;
    let input: Vec<(f32, f32)> = (0..3 * FRAMES)
        .map(|n| (n * periods % FRAMES) as f32 / FRAMES as f32)
        .map(|phase| 0.5 * (TAU * phase).sin())
        .map(|x| (x, x))
        .collect();
    let out = left(&run(&mut device(changes), &input));
    let out = &out[2 * FRAMES..];
    let power = |place: usize| magnitude(out, 10.0 * place as f32, RATE).powi(2);
    let (mut wanted, mut wrong) = (0.0, 0.0);
    for place in 1..2_000 {
        if place % periods == 0 {
            wanted += power(place);
        } else {
            wrong += power(place);
        }
    }
    10.0 * (wrong / wanted).log10()
}

/// 4x takes away aliasing of each type for a high tone with a lot of drive.
/// The limits are a little under the measured values.
#[test]
fn four_times_the_rate_has_less_aliasing_for_each_type() {
    for (kind, less) in [
        (Kind::Soft, 18.0),
        (Kind::Tube, 18.0),
        (Kind::Hard, 20.0),
        (Kind::Fuzz, 13.0),
        (Kind::Fold, 30.0),
        (Kind::Rectify, 18.0),
        (Kind::Crush, 20.0),
        (Kind::Cross, 18.0),
        (Kind::Slew, 5.0),
    ] {
        let mut changes = all(1, kind);
        changes.push((B.drive, 24.0));
        let (two, four) = (
            aliasing(&changes, 7_990.0),
            aliasing(&fourfold(&changes), 7_990.0),
        );
        println!("{kind:?}: {two:.1} dB, {four:.1} dB");
        assert!(two - four > less, "{kind:?}: {two} {four}");
    }
}

/// A change while a sound plays is no click, no gap and no jump in time: the
/// output stays the one of a device that never changes.
#[test]
fn a_change_of_the_oversampling_keeps_the_sound() {
    let input = sine(300.0, 0.25, 24_000);
    for kind in Kind::ALL {
        let mut changes = all(2, kind);
        changes.extend([(MIX, 0.7), (B.shape, 0.1), (B.feedback, 0.3)]);
        let still = run(&mut device(&changes), &input);
        // Each 200 frames is before the end of the way of 64 frames in lines of 32.
        for gap in [1, 2, 40] {
            let moved = switched(&changes, &input, &[1.0, 0.0, 1.0, 0.0, 1.0], gap);
            let most = difference(&still, &moved);
            assert!(most < 0.01, "{kind:?} each {gap} blocks: {most}");
        }
    }
}

/// The way back ends at the samples of 2x. A clean band has the same samples all the time.
#[test]
fn the_way_back_ends_at_the_samples_of_2x() {
    let mut changes = all(4, Kind::Hard);
    changes.push((MIX, 0.6));
    let input = noise(9_600);
    let still = run(&mut device(&changes), &input);
    let moved = switched(&changes, &input, &[1.0, 0.0], 20);
    assert_ne!(still[2_200..4_000], moved[2_200..4_000]);
    // The DC blocker keeps a rest that falls slowly.
    assert!(difference(&still[4_300..], &moved[4_300..]) < 1e-3);
    let clean = all(4, Kind::Clean);
    let still = run(&mut device(&clean), &input);
    assert_eq!(switched(&clean, &input, &[1.0, 0.0, 1.0], 20), still);
}

/// The way to 4x ends at the samples of a device that starts with 4x.
#[test]
fn the_way_to_4x_ends_at_its_samples() {
    let changes = all(4, Kind::Fuzz);
    let input = noise(9_600);
    let start = run(&mut device(&fourfold(&changes)), &input);
    let moved = switched(&changes, &input, &[1.0], 20);
    assert!(difference(&start[2_200..], &moved[2_200..]) < 1e-3);
}

/// The delay is the same: a clean band, the dry part of the mix and the bands stay in phase.
#[test]
fn four_times_the_rate_has_the_same_delay() {
    let mut changes = fourfold(&all(4, Kind::Soft));
    changes.push((MIX, 0.5));
    changes.extend(BAND.map(|band| (band.drive, -12.0)));
    changes.push((BAND[1].kind, Kind::Clean.value()));
    let mut four = device(&changes);
    assert_eq!(four.latency(), LATENCY);
    for hz in [40.0, 150.0, 1_200.0, 5_000.0, 12_000.0] {
        let db = gain_db(&mut four, hz);
        assert!(db.abs() < 0.5, "{hz} Hz: {db}");
    }
}

/// All functions, values that move and a switch in the middle: the size of the
/// blocks does not change the samples, and a mono input gives the ones of two channels.
#[test]
fn the_size_of_the_blocks_does_not_change_the_samples_at_4x() {
    let mut start = fourfold(&all(4, Kind::Tube));
    start.extend([(MIX, 0.7), (BAND[1].filter, 2.0), (BAND[1].gate, -30.0)]);
    start.extend([(BAND[2].feedback, 0.6), (BAND[2].feedback_freq, 1_024.0)]);
    start.push((BAND[3].kind, Kind::Slew.value()));
    let moves = [
        (OVERSAMPLING, 0.0),
        (B.drive, 30.0),
        (OVERSAMPLING, 1.0),
        (BAND[1].kind, Kind::Fold.value()),
        (COUNT, 1.0),
        (OVERSAMPLING, 0.0),
        (COUNT, 3.0),
    ];
    let mono: Vec<_> = noise(12_000).iter().map(|x| (x.0, x.0)).collect();
    let run_parts = |input: &[(f32, f32)], size: usize, two_channels: bool| {
        let mut device = device(&start);
        device.mono = !two_channels;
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
    let input = noise(12_000);
    let whole = run_parts(&input, 1_000, false);
    for size in [1, 32, 96, 240, 441] {
        assert_eq!(run_parts(&input, size, false), whole, "{size}");
    }
    assert_eq!(run_parts(&mono, 96, false), run_parts(&mono, 96, true));
}

/// The device sleeps after a sound, also with samples of 4x in its history.
#[test]
fn a_device_at_4x_skips_silence() {
    sounder_core::denormal::flush_denormals();
    let mut device = device(&fourfold(&all(2, Kind::Hard)));
    run(&mut device, &sine(5_000.0, 0.5, 4_800));
    assert!(!device.skip_silence(256));
    run(&mut device, &[(0.0, 0.0); 96_000]);
    assert!(device.skip_silence(256));
    device.set_param(OVERSAMPLING, 0.0);
    assert!(!device.skip_silence(256), "the way back runs");
    run(&mut device, &[(0.0, 0.0); 200]);
    assert!(device.skip_silence(256));
}
