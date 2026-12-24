use std::f32::consts::PI;

use super::*;
use crate::param::defaults;

const RATE: f32 = 48_000.0;

/// The EQ with four fixed bands of older projects: the reference for the
/// sound of an old project.
struct FourBands {
    ramps: Ramps<OLD_COUNT>,
    bands: [Biquad; 4],
    output: f32,
    rate: f32,
}

impl FourBands {
    fn new(rate: f32, params: &[f32]) -> Self {
        let mut eq = Self {
            ramps: Ramps::new(&OLD_PARAMS, params, rate),
            bands: [Biquad::new(); 4],
            output: 1.0,
            rate,
        };
        eq.update();
        eq
    }

    fn update(&mut self) {
        let value = |index| self.ramps.get(index);
        self.output = db_to_gain(value(10));
        let bands = [
            (BiquadShape::LowShelf, 0, 0.707, 1),
            (BiquadShape::Peak, 2, value(4), 3),
            (BiquadShape::Peak, 5, value(7), 6),
            (BiquadShape::HighShelf, 8, 0.707, 9),
        ];
        for (band, (shape, freq, q, gain)) in self.bands.iter_mut().zip(bands) {
            band.set(shape, value(freq), q, value(gain), self.rate);
        }
    }

    fn process(&mut self, input: (f32, f32)) -> (f32, f32) {
        if self.ramps.advance() {
            self.update();
        }
        let bands = self.bands.iter_mut();
        let out = bands.fold(input, |frame, band| band.process(frame.0, frame.1));
        (out.0 * self.output, out.1 * self.output)
    }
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

/// Give the level in dB of a sine at `hz` after the filters settle.
fn gain_db(eq: &mut Eq, hz: f32, rate: f32) -> f32 {
    let mut peak = 0.0_f32;
    let mut frames: Vec<(f32, f32)> = (0..rate as usize)
        .map(|n| (f64::from(hz) * n as f64 / f64::from(rate)).fract() as f32)
        .map(|phase| (2.0 * PI * phase).sin())
        .map(|x| (x, x))
        .collect();
    eq.process_frames(&mut frames);
    for (left, _) in &frames[frames.len() / 2..] {
        peak = peak.max(left.abs());
    }
    20.0 * peak.log10()
}

/// Give the values of an EQ with one point (point 5) and no other point.
fn one_point(kind: PointType, hz: f32, gain: f32, q: f32) -> Vec<f32> {
    let mut values = defaults(&PARAMS);
    for place in POINT {
        values[place.state] = STATE_NONE;
    }
    let place = POINT[4];
    for (index, value) in place
        .all()
        .into_iter()
        .zip([hz, gain, q, kind.value(), STATE_ON])
    {
        values[index] = value;
    }
    values
}

#[test]
fn the_parameters_have_their_places() {
    for (n, place) in POINT.iter().enumerate() {
        let words = ["freq", "gain", "Q", "type", "state"];
        for (index, word) in place.all().into_iter().zip(words) {
            assert_eq!(PARAMS[index].name, format!("Point {} {word}", n + 1));
            assert_eq!(PARAMS[index].group, format!("Point {}", n + 1));
            assert_eq!(point_of(index), Some(n));
        }
    }
    assert_eq!(PARAMS[OUTPUT].name, "Output");
    assert_eq!(point_of(OUTPUT), None);
    for (index, old) in OLD_PARAMS.iter().enumerate() {
        assert_eq!(PARAMS[index].default, old.default);
        assert_eq!(old_name(&PARAMS, &old.name.to_lowercase()), Some(index));
        let kept = OLD_RANGE_PARAMS[index];
        assert_eq!((kept.min, kept.max), (old.min, old.max));
        assert_eq!(kept.name, PARAMS[index].name);
    }
    assert_eq!(old_name(&PARAMS, "Point 1 freq"), None);
    assert_eq!(
        old_name(&crate::effects::multiband::PARAMS, "Low gain"),
        None
    );
    for (step, kind) in PointType::ALL.into_iter().enumerate() {
        assert_eq!(PointType::from_value(step as f32), kind);
        assert_eq!(kind.value(), step as f32);
        assert_eq!(kind.name(), PARAMS[POINT[0].kind].steps[step]);
    }
}

/// The sound of an old project, bit for bit: with the 11 values of the file
/// and with the new defaults, while all old parameters move.
#[test]
fn an_old_project_keeps_its_samples() {
    let presets: [&[(usize, f32)]; 5] = [
        &[],
        &[(1, -12.0), (9, 3.0), (8, 10_000.0)],
        &[(1, 3.0), (6, -2.0), (9, -4.0), (8, 6_000.0)],
        &[(0, 120.0), (1, -6.0), (5, 3_500.0), (6, 3.0)],
        &[(0, 400.0), (1, -18.0), (8, 3_000.0), (2, 1_200.0), (3, 6.0)],
    ];
    let moves = [
        60.0, 9.0, 900.0, -7.0, 4.0, 7_000.0, 5.0, 0.4, 15_000.0, -9.0, -3.0,
    ];
    for rate in [44_100.0, 96_000.0] {
        for changes in presets {
            let mut values = defaults(&OLD_PARAMS);
            for (index, value) in changes {
                values[*index] = *value;
            }
            let mut long = defaults(&PARAMS);
            long[..OLD_COUNT].copy_from_slice(&values);
            let mut old = FourBands::new(rate, &values);
            let mut new = [Eq::new(rate, &values), Eq::new(rate, &long)];
            for (block, input) in noise(20_000).chunks(100).enumerate() {
                if block > 20 && block % 7 == 0 {
                    for step in [block / 7, block / 7 + 3] {
                        let index = step % OLD_COUNT;
                        old.ramps.set(index, moves[index]);
                        for eq in &mut new {
                            eq.set_param(index, moves[index]);
                        }
                    }
                }
                let expected: Vec<_> = input.iter().map(|frame| old.process(*frame)).collect();
                for eq in &mut new {
                    let mut frames = input.to_vec();
                    eq.process_frames(&mut frames);
                    assert_eq!(frames, expected, "{rate} Hz, {changes:?}, block {block}");
                }
            }
        }
    }
}

/// The curve of the window and the filters agree for each type and slope.
#[test]
fn the_curve_is_the_gain_of_the_filters() {
    for rate in [44_100.0, 96_000.0] {
        for kind in PointType::ALL {
            for q in [0.707, 3.0] {
                let mut values = one_point(kind, 1_000.0, 9.0, q);
                values[OUTPUT] = -3.0;
                let curve = Response::new(&values, rate);
                for hz in [500.0, 1_300.0, 3_000.0] {
                    let gain = gain_db(&mut Eq::new(rate, &values), hz, rate);
                    let expected = curve.db(hz);
                    let near = (gain - expected).abs() < 0.2 || gain.max(expected) < -80.0;
                    assert!(near, "{kind:?} Q {q} {hz} Hz: {gain} {expected}");
                }
            }
        }
    }
}

#[test]
fn a_cut_has_its_slope_and_a_flat_pass_band() {
    let slopes = [
        (PointType::LowCut12, 12.0),
        (PointType::LowCut24, 24.0),
        (PointType::LowCut48, 48.0),
        (PointType::HighCut12, -12.0),
        (PointType::HighCut24, -24.0),
        (PointType::HighCut48, -48.0),
    ];
    for (kind, slope) in slopes {
        let curve = Response::new(&one_point(kind, 400.0, 6.0, 0.707), RATE);
        let (low, pass) = if slope > 0.0 {
            (50.0, 8_000.0)
        } else {
            (1_600.0, 30.0)
        };
        let octave = curve.db(low * 2.0) - curve.db(low);
        assert!((octave - slope).abs() < 1.5, "{kind:?}: {octave}");
        assert!(curve.db(pass).abs() < 0.1, "{kind:?}");
        assert!((curve.db(400.0) + 3.0).abs() < 0.1, "{kind:?}");
        // More quality gives a peak, also at the highest quality.
        let peaks = [2.0, 5.0, 8.0].map(|q| {
            let curve = Response::new(&one_point(kind, 400.0, 0.0, q), RATE);
            curve.db(400.0)
        });
        assert!(peaks.is_sorted() && peaks[2] < 12.0, "{kind:?}: {peaks:?}");
    }
}

/// The handle of a cut is on its curve, and the place gives the quality back.
#[test]
fn the_level_of_a_quality_goes_both_ways() {
    for kind in [PointType::LowCut12, PointType::HighCut48, PointType::Notch] {
        for q in [0.3, 0.707, 1.0, 3.0, 8.0] {
            let level = kind.q_level(q);
            assert!((kind.q_at_level(level) / q - 1.0).abs() < 1e-3);
            if kind != PointType::Notch {
                let curve = Response::new(&one_point(kind, 500.0, 0.0, q), RATE);
                assert!((curve.db(500.0) - level).abs() < 0.05, "{kind:?} {q}");
            }
        }
    }
}

/// A point without a place in the sound changes no bit and costs no work.
#[test]
fn points_that_are_off_change_nothing() {
    for state in [STATE_NONE, STATE_OFF] {
        let mut values = one_point(PointType::LowCut48, 1_000.0, 18.0, 4.0);
        values[POINT[4].state] = state;
        assert_eq!(Response::new(&values, RATE).db(1_000.0), 0.0);
        assert!(Response::new(&values, RATE).point_db(4, 500.0) < -20.0);
        let mut eq = Eq::new(RATE, &values);
        let input = noise(1_000);
        let mut frames = input.clone();
        eq.process_frames(&mut frames);
        assert_eq!(frames, input);
        assert!(eq.skip_silence(100));
    }
}

/// Run a sine of 100 Hz and `change` in its middle. Give the largest
/// difference between two samples.
fn largest_step(values: &[f32], change: impl Fn(&mut Eq)) -> f32 {
    let mut eq = Eq::new(RATE, values);
    let mut last = None;
    let mut largest = 0.0_f32;
    for n in 0..24_000 {
        // Not at a zero crossing.
        if n == 12_120 {
            change(&mut eq);
        }
        let x = (2.0 * PI * 100.0 * n as f32 / RATE).sin();
        let (out, _) = eq.process(x, x);
        if n > 6_000 {
            largest = largest.max((out - last.unwrap_or(out)).abs());
        }
        last = Some(out);
    }
    largest
}

#[test]
fn a_change_of_state_or_type_has_no_click() {
    let place = POINT[4];
    let sine = 2.0 * PI * 100.0 / RATE;
    // A fade of 10 ms between two levels adds a slope of (difference / 480).
    let bell = one_point(PointType::Bell, 100.0, 6.0, 1.0);
    let mut none = bell.clone();
    none[place.state] = STATE_NONE;
    let limit = sine * 2.0 + 1.0 / 480.0;
    for state in [STATE_NONE, STATE_OFF] {
        let removed = largest_step(&bell, |eq| eq.set_param(place.state, state));
        assert!(removed < limit * 1.01, "{removed} {limit}");
    }
    let added = largest_step(&none, |eq| eq.set_param(place.state, STATE_ON));
    assert!(added < limit * 1.01, "{added} {limit}");
    for kind in PointType::ALL {
        let changed = largest_step(&bell, |eq| eq.set_param(place.kind, kind.value()));
        assert!(changed < limit * 1.2, "{kind:?}: {changed} {limit}");
    }
    let heard = largest_step(&bell, |eq| eq.set_param(LISTEN, 5.0));
    assert!(heard < limit * 1.01, "{heard} {limit}");
}

/// After a change of the type the EQ has the sound of a new EQ with the type.
#[test]
fn a_changed_type_sounds_like_a_new_eq() {
    let mut eq = Eq::new(RATE, &one_point(PointType::Bell, 1_000.0, 6.0, 1.0));
    eq.set_param(POINT[4].kind, PointType::LowCut24.value());
    eq.set_param(POINT[4].state, STATE_OFF);
    eq.set_param(POINT[4].state, STATE_ON);
    let curve = Response::new(&one_point(PointType::LowCut24, 1_000.0, 6.0, 1.0), RATE);
    assert!((gain_db(&mut eq, 500.0, RATE) - curve.db(500.0)).abs() < 0.2);
}

#[test]
fn listening_gives_the_range_of_the_point_until_the_next_state() {
    let mut values = one_point(PointType::Bell, 1_000.0, 0.0, 4.0);
    values[OUTPUT] = 0.0;
    let mut eq = Eq::new(RATE, &values);
    eq.set_param(LISTEN, 5.0);
    assert!(gain_db(&mut eq, 1_000.0, RATE).abs() < 0.1);
    assert!(gain_db(&mut eq, 100.0, RATE) < -20.0);
    eq.set_params(&values);
    assert!(gain_db(&mut eq, 100.0, RATE).abs() < 0.1);
    for (kind, low, high) in [
        (PointType::LowShelf, true, false),
        (PointType::HighCut24, false, true),
    ] {
        eq.set_param(POINT[4].kind, kind.value());
        eq.set_param(LISTEN, 5.0);
        assert_eq!(gain_db(&mut eq, 60.0, RATE) > -6.0, low, "{kind:?}");
        assert_eq!(gain_db(&mut eq, 15_000.0, RATE) > -6.0, high, "{kind:?}");
        eq.set_param(LISTEN, 0.0);
        gain_db(&mut eq, 60.0, RATE);
    }
}

/// The block code and the frame code give the same bits, also while values
/// and types change.
#[test]
fn a_block_gives_the_samples_of_the_frames() {
    let mut values = start_values(5);
    values[POINT[1].gain] = 6.0;
    let (mut by_block, mut by_frame) = (Eq::new(RATE, &values), Eq::new(RATE, &values));
    let mut sides = Eq::new(RATE, &values);
    for (block, input) in noise(12_000).chunks(150).enumerate() {
        let (index, value) = match block % 10 {
            1 => (POINT[1].freq, 100.0 * (1 + block) as f32),
            3 => (POINT[2].kind, (block / 10) as f32),
            5 => (POINT[2].state, (block % 3) as f32),
            7 => (POINT[6].state, STATE_ON),
            8 => (LISTEN, (block % 4) as f32),
            _ => (usize::MAX, 0.0),
        };
        for eq in [&mut by_block, &mut by_frame, &mut sides] {
            eq.set_param(index, value);
        }
        let mut frames = input.to_vec();
        by_block.process_frames(&mut frames);
        let single: Vec<_> = (input.iter()).map(|f| by_frame.process(f.0, f.1)).collect();
        assert_eq!(frames, single, "block {block}");
        let (mut left, mut right): (Vec<f32>, Vec<f32>) = input.iter().copied().unzip();
        sides.process_block(&mut left, &mut right);
        assert!(
            frames
                .iter()
                .zip(left.iter().zip(&right))
                .all(|(f, s)| *f == (*s.0, *s.1))
        );
    }
}

#[test]
fn a_point_at_the_highest_frequency_is_stable() {
    for rate in [44_100.0, 96_000.0] {
        for kind in PointType::ALL {
            let mut eq = Eq::new(rate, &one_point(kind, 20_000.0, 18.0, 8.0));
            let mut frames = noise(20_000);
            eq.process_frames(&mut frames);
            assert!(frames.iter().all(|f| f.0.abs() < 200.0), "{kind:?} {rate}");
        }
    }
}

#[test]
fn a_new_eq_is_flat_with_3_or_5_points() {
    for points in [3, 5] {
        let values = start_values(points);
        let states = POINT.map(|place| values[place.state]);
        assert_eq!(states.iter().filter(|s| **s == STATE_ON).count(), points);
        let curve = Response::new(&values, RATE);
        assert!(
            [30.0, 1_000.0, 15_000.0]
                .iter()
                .all(|hz| curve.db(*hz).abs() < 0.01)
        );
        assert!(gain_db(&mut Eq::new(RATE, &values), 1_000.0, RATE).abs() < 0.01);
    }
}
