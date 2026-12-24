//! The numbers of the window against the sound.

use super::*;
use crate::analysis::magnitude;

/// The settings of the comparison. The times are more than 0.2 s.
fn settings() -> Vec<Vec<f32>> {
    let base = [
        (TIME, 0.251_234),
        (FEEDBACK, 0.6),
        (LOW_CUT, 150.0),
        (HIGH_CUT, 5_000.0),
    ];
    let with = |changes: &[(usize, f32)]| wet(&[&base[..], changes].concat());
    vec![
        with(&[]),
        with(&[(RIGHT_TIME, 1.5), (MIX, 0.4)]),
        with(&[(RIGHT_TIME, 1.5), (PING_PONG, 1.0)]),
        with(&[(RIGHT_TIME, 0.75), (WIDTH, 0.3)]),
        with(&[(DRIVE, 0.5)]),
        with(&[(DRIVE, 1.0), (CHARACTER, 1.0), (PING_PONG, 1.0)]),
        with(&[(DIFFUSION, 0.3)]),
    ]
}

/// Give a side of a sound.
fn side_of(frames: &[(f32, f32)], side: usize) -> Vec<f32> {
    (frames.iter())
        .map(|frame| if side == 0 { frame.0 } else { frame.1 })
        .collect()
}

/// Tell if no other repeat is near the time of `repeat`.
fn is_alone(repeats: &[Repeat], repeat: &Repeat, seconds: f32) -> bool {
    (repeats.iter())
        .all(|other| other == repeat || (other.seconds - repeat.seconds).abs() > seconds)
}

#[test]
fn the_repeats_of_the_picture_are_the_repeats_of_the_sound() {
    for values in settings() {
        let picture = Response::new(&values, 120.0, RATE);
        let repeats = picture.repeats();
        assert!(repeats.len() > 5, "{values:?}");
        assert!(
            repeats
                .windows(2)
                .all(|pair| pair[0].seconds <= pair[1].seconds)
        );
        // A click gives the times. It is quiet: the curve does not bend it.
        let click = render(&values, &[(0.001, 0.001)], 3.0);
        // A sine in the middle of the band gives the levels.
        let hz = picture.middle_hz();
        let mut burst = sine(hz, 0.25, 4_800);
        for (n, frame) in burst.iter_mut().enumerate() {
            let level = (n.min(4_799 - n) as f32 / 480.0).min(1.0);
            *frame = (frame.0 * level, frame.1 * level);
        }
        let tone = render(&values, &burst, 3.0);
        for repeat in repeats.iter().take(8) {
            if !is_alone(&repeats, repeat, 0.11) || repeat.seconds > 2.5 {
                continue;
            }
            let at = (repeat.seconds * RATE) as usize;
            let side = if repeat.gains[0] >= repeat.gains[1] {
                0
            } else {
                1
            };
            if repeat.spread == 0.0 {
                let near = &click[at - 40..at + 40];
                let far =
                    (loudest(near, side) as f32 - 40.0 - (repeat.seconds * RATE).fract()).abs();
                // The high cut moves the peak a little.
                assert!(
                    far <= 1.0 + repeat.number as f32,
                    "{repeat:?}: {far} frames"
                );
            }
            for side in 0..2 {
                let wanted = db(repeat.gains[side]);
                // A wide cloud is not all in the measured time.
                if wanted < -60.0 || repeat.spread > 0.012 {
                    continue;
                }
                let part = side_of(&tone[at + 960..at + 3_840], side);
                let got = db(magnitude(&part, hz, RATE) / 0.25);
                // The curve turns a part of the sine into overtones. A square wave has
                // a sine that is 2.1 dB louder than its peak.
                let limit = if values[CHARACTER] > 0.0 {
                    2.2
                } else if values[DRIVE] > 0.0 || repeat.spread > 0.0 {
                    1.5
                } else {
                    0.5
                };
                assert!(
                    (got - wanted).abs() < limit,
                    "{repeat:?} {side}: {got} {wanted}"
                );
            }
        }
    }
}

/// The edges of the band are 3 dB down in the sound of a click.
#[test]
fn the_band_of_a_repeat_is_the_one_of_the_sound() {
    for changes in [vec![], vec![(PING_PONG, 1.0), (RIGHT_TIME, 1.5)]] {
        let mut values = wet(&[
            (TIME, 0.251_234),
            (FEEDBACK, 0.95),
            (LOW_CUT, 150.0),
            (HIGH_CUT, 5_000.0),
        ]);
        for (index, value) in changes {
            values[index] = value;
        }
        let picture = Response::new(&values, 120.0, RATE);
        let sound = render(&values, &[(1.0, 1.0)], 3.0);
        for repeat in picture.repeats().iter().take(6) {
            let at = (repeat.seconds * RATE) as usize;
            let side = if repeat.gains[0] >= repeat.gains[1] {
                0
            } else {
                1
            };
            let part = side_of(&sound[at - 100..at + 4_700], side);
            let middle = magnitude(&part, picture.middle_hz(), RATE);
            for hz in [repeat.band.0, repeat.band.1] {
                if hz <= 20.0 || hz >= 20_000.0 {
                    continue;
                }
                let got = db(magnitude(&part, hz, RATE) / middle);
                assert!((got + 3.01).abs() < 0.3, "{repeat:?} {hz} Hz: {got} dB");
            }
        }
        let first = picture.repeats()[0].band;
        assert!(first.0 == 20.0 && first.1 > 9_000.0, "{first:?}");
    }
}

/// The curve of the filter is the change from one repeat to the next one.
#[test]
fn the_curve_of_the_loop_is_the_filter_of_the_sound() {
    for modulation in [0.0, 0.5] {
        let values = wet(&[
            (TIME, 0.25),
            (FEEDBACK, 0.5),
            (LOW_CUT, 200.0),
            (HIGH_CUT, 4_000.0),
            (MODULATION, modulation),
        ]);
        let picture = Response::new(&values, 120.0, RATE);
        for hz in [60.0, 200.0, 1_000.0, 4_000.0, 8_000.0] {
            let sound = render(&values, &sine(hz, 0.5, 9_600), 1.5);
            let level = |n: usize| {
                let part = &sound[n * 12_000 + 2_400..n * 12_000 + 7_200];
                let sum: f64 = part.iter().map(|f| f64::from(f.0).powi(2)).sum();
                10.0 * sum.log10() as f32
            };
            let got = level(3) - level(1) + 12.04;
            let wanted = picture.loop_db(hz, 2);
            assert!(
                (got - wanted).abs() < 0.5,
                "{hz} {modulation}: {got} {wanted}"
            );
        }
    }
}

#[test]
fn the_picture_knows_the_windows_and_the_frozen_loop() {
    let values = wet(&[
        (TIME, 0.4),
        (RIGHT_TIME, 1.5),
        (REVERSE, 1.0),
        (FEEDBACK, 0.5),
    ]);
    let picture = Response::new(&values, 120.0, RATE);
    assert_eq!(picture.windows(), [0.4, 0.6]);
    assert_eq!(picture.held(), [0.4, 0.6]);
    // A sound in the first window comes out in the second one.
    let sound = render(&values, &sine(500.0, 0.25, 19_200), 1.0);
    let repeats = picture.repeats();
    let first = repeats[0];
    assert_eq!(first.seconds, 0.4);
    let part = &sound[19_700..38_000];
    assert!((db(peak(part) / 0.25) - db(first.gains[0])).abs() < 0.5);

    let both = Response::new(
        &wet(&[(TIME, 0.4), (RIGHT_TIME, 1.5), (PING_PONG, 1.0)]),
        120.0,
        RATE,
    );
    assert_eq!(both.held(), [1.0, 1.0]);
    assert!(
        both.has_diffusion() && !Response::new(&wet(&[(TIME, 0.03)]), 120.0, RATE).has_diffusion()
    );
}
