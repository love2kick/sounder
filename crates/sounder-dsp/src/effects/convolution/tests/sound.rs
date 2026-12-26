//! Tests of the live functions of the wet sound.

use super::*;
use crate::effects::testing::{clicks, sine};

const RATE: f32 = 48_000.0;

/// Make a reverb whose wet sound is its input, with some values.
fn wet(changes: &[(usize, f32)]) -> Convolution {
    let mut values = defaults(&PARAMS);
    (values[DRY], values[WET]) = (0.0, 1.0);
    for (index, value) in changes {
        values[*index] = *value;
    }
    Convolution::new(RATE, &values, Some([&[1.0], &[1.0]]))
}

fn play(reverb: &mut Convolution, input: &[(f32, f32)]) -> Vec<(f32, f32)> {
    input.iter().map(|x| reverb.process(x.0, x.1)).collect()
}

fn level(sound: &[(f32, f32)]) -> f32 {
    let sum: f32 = sound.iter().map(|x| x.0 * x.0).sum();
    10.0 * (2.0 * sum / sound.len() as f32).log10()
}

/// The curve of the window is the gain of the sound.
#[test]
fn the_curve_is_the_gain_of_the_sound() {
    let cases: [&[(usize, f32)]; 5] = [
        &[(LOW_GAIN, -12.0), (LOW_FREQ, 400.0)],
        &[(HIGH_GAIN, 9.0), (HIGH_FREQ, 2_000.0)],
        &[(LOW_CUT, 300.0)],
        &[(HIGH_CUT, 3_000.0)],
        &[
            (LOW_GAIN, 6.0),
            (HIGH_GAIN, -18.0),
            (LOW_CUT, 60.0),
            (HIGH_CUT, 9_000.0),
        ],
    ];
    for changes in cases {
        let mut values = defaults(&PARAMS);
        changes
            .iter()
            .for_each(|(index, value)| values[*index] = *value);
        let response = Response::new(&values, RATE);
        for hz in [50.0, 200.0, 1_000.0, 4_000.0, 12_000.0] {
            let out = play(&mut wet(changes), &sine(hz, 0.5, 48_000));
            let measured = level(&out[24_000..]) - 20.0 * 0.5_f32.log10();
            let shown = response.db(hz);
            assert!(
                (measured - shown).abs() < 0.1,
                "{changes:?}, {hz}: {measured}, {shown}"
            );
        }
    }
    let flat = Response::new(&[], RATE);
    assert!(
        [20.0, 1_000.0, 20_000.0]
            .iter()
            .all(|hz| flat.db(*hz).abs() < 1e-3)
    );
}

#[test]
fn the_width_goes_to_mono() {
    let input = crate::effects::testing::noise(4_096, 0.5);
    let mono = play(&mut wet(&[(WIDTH, 0.0)]), &input);
    for (out, frame) in mono[BLOCK..].iter().zip(&input) {
        assert_eq!(out.0, out.1);
        assert!((out.0 - 0.5 * (frame.0 + frame.1)).abs() < 1e-5);
    }
    let half = play(&mut wet(&[(WIDTH, 0.5)]), &input);
    for (out, frame) in half[BLOCK..].iter().zip(&input) {
        assert!((out.0 - (0.75 * frame.0 + 0.25 * frame.1)).abs() < 1e-5);
    }
}

#[test]
fn a_loud_input_ducks_the_wet_sound_and_the_meter_shows_it() {
    let mut reverb = wet(&[(DUCKING, 1.0)]);
    let out = play(&mut reverb, &sine(1_000.0, 0.5, 48_000));
    let reduction = level(&out[24_000..]) - 20.0 * 0.5_f32.log10();
    assert!((reduction + 24.0).abs() < 1.0, "{reduction}");
    assert!((reverb.gain_reduction() - reduction).abs() < 1.0);
    // Under -36 dB nothing changes.
    let mut quiet = wet(&[(DUCKING, 1.0)]);
    let out = play(&mut quiet, &sine(1_000.0, 0.01, 48_000));
    assert!((level(&out[24_000..]) + 40.0).abs() < 0.05);
    assert_eq!(quiet.gain_reduction(), 0.0);
    // The shown level is the one of the wet sound.
    assert!((quiet.display_value() + 40.0).abs() < 0.5);
}

/// A function that goes on and off while a low sine plays has no click, and
/// after its end the sound has the bits of a reverb that never had it.
#[test]
fn the_functions_go_on_and_off_without_a_click() {
    let input = sine(100.0, 0.5, 96_000);
    let plain = play(&mut wet(&[]), &input);
    let base = clicks(&plain[20_000..]);
    for (index, value) in [
        (LOW_GAIN, 12.0),
        (HIGH_GAIN, -24.0),
        (LOW_CUT, 2_000.0),
        (HIGH_CUT, 200.0),
        (WIDTH, 0.0),
        (DUCKING, 1.0),
    ] {
        let mut reverb = wet(&[]);
        let mut out = play(&mut reverb, &input[..30_000]);
        reverb.set_param(index, value);
        out.extend(play(&mut reverb, &input[30_000..50_000]));
        assert!(index == WIDTH || out[49_000..] != plain[49_000..50_000]);
        reverb.set_param(index, PARAMS[index].default);
        out.extend(play(&mut reverb, &input[50_000..]));
        let click = clicks(&out[20_000..]);
        assert!(click < base + 1.5e-3, "{index}: {click}, base {base}");
        assert_eq!(out[80_000..], plain[80_000..], "{index}");
    }
}

/// The level of the window has the tail too, also with a function on.
#[test]
fn the_shown_level_follows_the_tail() {
    for ducking in [0.0, 1e-3] {
        let mut values = defaults(&PARAMS);
        (values[WET], values[DUCKING]) = (1.0, ducking);
        let mut reverb = Convolution::new(RATE, &values, None);
        play(&mut reverb, &crate::effects::testing::noise(24_000, 0.5));
        let loud = reverb.display_value();
        play(&mut reverb, &vec![(0.0, 0.0); 48_000]);
        let tail = reverb.display_value();
        assert!(
            loud > -20.0 && tail < loud - 10.0 && tail > loud - 45.0,
            "{loud}, {tail}"
        );
        reverb.reset();
        assert_eq!(reverb.display_value(), -120.0);
    }
}
