//! Tests of the utility. [`before`] compares it with its old form.

use super::super::testing::{Noise, clicks, noise, sine};
use super::*;
use crate::analysis::{magnitude, rms};
use crate::param::defaults;
use crate::trace::{SoundParts, StereoParts, stereo_band_hz};

mod before;

const RATE: f32 = 48_000.0;

fn utility(changes: &[(usize, f32)]) -> Utility {
    let mut values = defaults(&PARAMS);
    for (index, value) in changes {
        values[*index] = *value;
    }
    Utility::new(RATE, &values)
}

/// Give the two sides after the device.
fn run(device: &mut Utility, input: &[(f32, f32)]) -> [Vec<f32>; 2] {
    let mut out = input.to_vec();
    out.chunks_mut(100)
        .for_each(|part| device.process_frames(part));
    [
        out.iter().map(|f| f.0).collect(),
        out.iter().map(|f| f.1).collect(),
    ]
}

/// A sine with the sides in opposite polarity.
fn side_sine(hz: f32) -> Vec<(f32, f32)> {
    sine(hz, 0.5, 48_000).iter().map(|f| (f.0, -f.1)).collect()
}

#[test]
fn defaults_change_nothing() {
    let mut u = utility(&[]);
    let (l, r) = u.process(0.5, -0.25);
    assert!((l - 0.5).abs() < 1e-6 && (r + 0.25).abs() < 1e-6);
}

#[test]
fn zero_width_gives_mono() {
    let mut u = utility(&[(WIDTH, 0.0)]);
    assert_eq!(u.process(1.0, 0.0), (0.5, 0.5));
}

#[test]
fn gain_and_pan_apply() {
    let mut u = utility(&[(GAIN, -6.0206)]);
    assert!((u.process(1.0, 1.0).0 - 0.5).abs() < 1e-4);
    let mut u = utility(&[(PAN, -1.0)]);
    assert_eq!(u.process(1.0, 1.0).1, 0.0);
}

#[test]
fn the_channels_and_the_polarity_choose_the_sides() {
    let frame = (0.5, -0.25);
    for (step, wanted) in [
        (0.0, (0.5, -0.25)),
        (1.0, (0.5, 0.5)),
        (2.0, (-0.25, -0.25)),
        (3.0, (-0.25, 0.5)),
        (4.0, (0.125, 0.125)),
        (5.0, (0.375, -0.375)),
    ] {
        let out = utility(&[(CHANNELS, step)]).process(frame.0, frame.1);
        assert_eq!(out, wanted, "{step}");
        // The polarity is the one of the input: the sum of the sides changes too.
        let mut inverted = utility(&[(CHANNELS, step), (INVERT_RIGHT, 1.0)]);
        let mut other = utility(&[(CHANNELS, step)]);
        assert_eq!(inverted.process(0.5, -0.25), other.process(0.5, 0.25));
    }
    let mut left = utility(&[(INVERT_LEFT, 1.0)]);
    assert_eq!(left.process(0.5, 0.25), (-0.5, 0.25));
}

/// The chains "Mid" and "Side" of a rack add up to the input.
#[test]
fn mid_and_side_add_up_to_the_input() {
    let (mut mid, mut side) = (utility(&[(CHANNELS, 4.0)]), utility(&[(CHANNELS, 5.0)]));
    for (l, r) in noise(1_000, 0.7) {
        let (m, s) = (mid.process(l, r), side.process(l, r));
        assert!((m.0 + s.0 - l).abs() < 1e-6 && (m.1 + s.1 - r).abs() < 1e-6);
    }
}

#[test]
fn bass_mono_removes_the_low_side_and_keeps_the_high_places() {
    let changes = [(BASS_MONO, 1.0), (BASS_FREQ, 200.0)];
    let level = |hz: f32| {
        let [left, right] = run(&mut utility(&changes), &side_sine(hz));
        let side: Vec<f32> = (left.iter().zip(&right)).map(|(l, r)| l - r).collect();
        20.0 * magnitude(&side[24_000..], hz, RATE).max(1e-9).log10()
    };
    assert!(level(50.0) < -45.0, "{}", level(50.0));
    // 24 dB per octave: 6 dB down at the frequency.
    assert!((level(200.0) + 6.0).abs() < 0.2, "{}", level(200.0));
    assert!(level(2_000.0).abs() < 0.1);
    // A sound that is only on the left stays there over the frequency: mid and side have the
    // same phase.
    for (hz, limit) in [(400.0, -24.0), (1_000.0, -50.0), (3_000.0, -65.0)] {
        let input: Vec<_> = sine(hz, 0.5, 48_000).iter().map(|f| (f.0, 0.0)).collect();
        let sides = run(&mut utility(&changes), &input).map(|side| rms(&side[24_000..]));
        let db = 20.0 * (sides[1] / sides[0]).log10();
        assert!(db < limit, "{hz}: {db} dB on the right");
    }
}

#[test]
fn the_dc_filter_removes_a_constant_offset_only() {
    let input: Vec<_> = sine(50.0, 0.3, 96_000)
        .iter()
        .map(|f| (f.0 + 0.2, f.1 - 0.1))
        .collect();
    for side in run(&mut utility(&[(DC_FILTER, 1.0)]), &input) {
        let end = &side[48_000..];
        let mean = end.iter().sum::<f32>() / end.len() as f32;
        assert!(mean.abs() < 1e-3, "{mean}");
        assert!((magnitude(end, 50.0, RATE) - 0.3).abs() < 0.005);
    }
}

/// Each switch and each frequency moves without a click, also back to the plain path.
#[test]
fn the_new_parts_come_and_go_without_a_click() {
    let input: Vec<(f32, f32)> = sine(110.0, 0.5, 9_600)
        .iter()
        .zip(sine(150.0, 0.5, 9_600))
        .map(|(l, r)| (l.0, r.1))
        .collect();
    let changes: [(usize, f32); 7] = [
        (CHANNELS, 3.0),
        (CHANNELS, 5.0),
        (INVERT_LEFT, 1.0),
        (INVERT_RIGHT, 1.0),
        (BASS_MONO, 1.0),
        (BASS_FREQ, 500.0),
        (DC_FILTER, 1.0),
    ];
    let quiet = clicks(&input);
    for (index, value) in changes {
        let mut device = utility(&[(BASS_MONO, f32::from(index == BASS_FREQ))]);
        let mut out = input.clone();
        for (n, part) in out.chunks_mut(2_400).enumerate() {
            match n {
                1 => device.set_param(index, value),
                2 => device.set_param(index, PARAMS[index].default),
                _ => {}
            }
            device.process_frames(part);
        }
        let found = clicks(&out);
        assert!(found < quiet + 0.004, "{index}: {found} {quiet}");
        let plain = index != BASS_FREQ;
        assert_eq!(device.is_plain(), plain, "{index}");
    }
}

/// A device that is on sleeps in silence only when its filters are empty.
#[test]
fn the_filters_ring_out_before_the_device_sleeps() {
    sounder_core::denormal::flush_denormals();
    let mut device = utility(&[(BASS_MONO, 1.0), (DC_FILTER, 1.0)]);
    assert!(device.at_rest() && device.skip_silence(64));
    device.process(0.5, -0.5);
    assert!(!device.at_rest() && !device.skip_silence(64));
    for _ in 0..48_000 * 4 {
        device.process(0.0, 0.0);
    }
    assert!(device.at_rest() && device.skip_silence(64));
}

/// Give the measurement of the output of a device while a panel shows it.
fn picture(device: &mut Utility, input: &[(f32, f32)]) -> StereoParts {
    device.set_traced(true);
    let mut sum = StereoParts::SILENCE;
    for part in input.chunks(240) {
        device.process_frames(&mut part.to_vec());
        let point = device.take_trace(0.005).unwrap();
        let SoundParts::Stereo(parts) = point.parts else {
            panic!("no stereo picture");
        };
        assert_eq!(parts.points.iter().count(), 16);
        sum.join(&parts);
    }
    device.set_traced(false);
    assert!(device.take_trace(0.005).is_none());
    sum
}

#[test]
fn the_picture_has_the_correlation_of_each_band() {
    // The low sound is mono, the high sound has its sides in opposite polarity.
    let (low, high) = (stereo_band_hz(2), stereo_band_hz(6));
    let input: Vec<_> = (sine(low, 0.4, 24_000).iter().zip(side_sine(high)))
        .map(|(a, b)| (a.0 + b.0, a.1 + b.1))
        .collect();
    let parts = picture(&mut utility(&[]), &input);
    let bands = parts.bands.map(|band| band.correlation().unwrap());
    assert!(bands[2] > 0.99 && bands[6] < -0.99, "{bands:?}");
    // It shows the output: a mono device has a full correlation.
    let mono = picture(&mut utility(&[(WIDTH, 0.0)]), &input);
    assert!(mono.total.correlation().unwrap() > 0.999);
    let left = picture(&mut utility(&[(PAN, -1.0)]), &input);
    assert!(left.total.balance().unwrap() < -0.99);
}
