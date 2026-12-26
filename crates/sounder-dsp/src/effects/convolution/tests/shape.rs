//! Tests of the changes of the impulse and of its picture.

use super::*;

const RATE: f32 = 48_000.0;

fn shape(changes: &[(usize, f32)]) -> Shape {
    let mut values = defaults(&PARAMS);
    for (index, value) in changes {
        values[*index] = *value;
    }
    Shape::new(&values)
}

fn applied(source: &[f32], changes: &[(usize, f32)]) -> Vec<f32> {
    let [left, right] = shape(changes).apply([source, source], RATE);
    assert_eq!(left, right);
    left.into_owned()
}

/// The gain of an impulse at a frequency in Hz.
fn gain(impulse: &[f32], hz: f32) -> f32 {
    let (mut re, mut im) = (0.0_f64, 0.0_f64);
    for (n, x) in impulse.iter().enumerate() {
        let turn = std::f64::consts::TAU * f64::from(hz) * n as f64 / f64::from(RATE);
        re += f64::from(*x) * turn.cos();
        im += f64::from(*x) * turn.sin();
    }
    re.hypot(im) as f32
}

#[test]
fn start_and_length_cut_the_frames_exactly() {
    let source = noise(1_000, 3);
    assert_eq!(applied(&source, &[(START, 0.25)]), source[250..]);
    assert_eq!(applied(&source, &[(LENGTH, 0.3)]), source[..300]);
    let both = applied(&source, &[(START, 0.5), (LENGTH, 0.2)]);
    assert_eq!(both, source[500..700]);
    // The end of the source is the limit.
    let over = applied(&source, &[(START, 0.9), (LENGTH, 0.5)]);
    assert_eq!(over, source[900..]);
    // One frame stays, also of a short source.
    assert_eq!(
        applied(&source[..3], &[(START, 0.99), (LENGTH, 0.01)]).len(),
        1
    );
    assert!(applied(&[], &[(START, 0.5)]).is_empty());
}

/// The two sides can have different lengths: the frames stay at the same time.
#[test]
fn the_shorter_side_gets_silence() {
    let source = noise(1_000, 3);
    let sides = shape(&[(START, 0.5)]).apply([&source, &source[..600]], RATE);
    assert_eq!(*sides[0], source[500..]);
    assert_eq!(sides[1][..100], source[500..600]);
    assert!(sides[1].len() == 500 && sides[1][100..].iter().all(|x| *x == 0.0));
}

#[test]
fn the_fades_have_their_length_and_their_middle() {
    let ones = vec![1.0; 1_000];
    let faded = applied(&ones, &[(FADE_IN, 0.2), (FADE_OUT, 0.4)]);
    assert_eq!((faded[0], faded[999]), (0.0, 0.0));
    assert!((faded[100] - 0.5).abs() < 1e-3 && (faded[799] - 0.5).abs() < 5e-3);
    assert!(faded[200..600].iter().all(|x| *x == 1.0));
    assert!(faded[..200].windows(2).all(|pair| pair[1] > pair[0]));
    assert!(faded[600..].windows(2).all(|pair| pair[1] < pair[0]));
}

/// The gain at a frequency is the one of the source at the stretched
/// frequency: a longer impulse sounds lower, not louder.
#[test]
fn a_stretch_moves_the_frequencies_and_keeps_their_gain() {
    // A resonance at 1 kHz that decays, with sound at the low end.
    let source: Vec<f32> = (0..9_600)
        .map(|n| n as f32 / RATE)
        .map(|t| (-60.0 * t).exp() * (1.0 + (std::f32::consts::TAU * 1_000.0 * t).cos()))
        .collect();
    for stretch in [0.5, 0.77, 1.3, 2.0] {
        let out = applied(&source, &[(STRETCH, stretch)]);
        assert_eq!(out.len(), (9_600.0 * stretch).round() as usize);
        for hz in [100.0, 990.0, 1_000.0, 1_030.0, 3_000.0] {
            let (now, before) = (gain(&out, hz / stretch), gain(&source, hz));
            let db = 20.0 * (now / before).log10();
            assert!(db.abs() < 0.3, "{stretch}, {hz} Hz: {db} dB");
        }
    }
}

/// A shorter impulse has no mirror of the high frequencies.
#[test]
fn a_shorter_impulse_has_no_aliases() {
    let tone = |hz: f32| -> Vec<f32> {
        (0..9_600)
            .map(|n| (std::f32::consts::TAU * hz * n as f32 / RATE).sin())
            .collect()
    };
    let energy = |x: &[f32]| x[500..4_000].iter().map(|x| x * x).sum::<f32>();
    let pass = energy(&applied(&tone(8_000.0), &[(STRETCH, 0.5)]));
    let stop = energy(&applied(&tone(15_000.0), &[(STRETCH, 0.5)]));
    assert!(stop < pass * 1e-6, "{stop} of {pass}");
}

#[test]
fn the_longest_impulse_is_the_limit_after_the_stretch() {
    let source = vec![0.1; 48_000 * 7];
    let out = applied(&source, &[(STRETCH, 2.0), (FADE_OUT, 0.1)]);
    assert_eq!(out.len(), 480_000);
    // The fade is at the end that sounds.
    assert_eq!(out[479_999], 0.0);
}

/// The picture has the samples that the engine plays, at their time and in
/// the scale of the whole impulse.
#[test]
fn the_picture_shows_the_changed_impulse() {
    let mut source = vec![0.5_f32; 51_200];
    source[..25_600].fill(1.0);
    let changes = [
        (START, 0.25),
        (LENGTH, 0.5),
        (FADE_OUT, 0.5),
        (STRETCH, 2.0),
    ];
    let (kernel, picture) = prepare([&source, &source], &shape(&changes), RATE);
    assert_eq!(
        kernel.parts(),
        (51_200_usize - TAIL_START).div_ceil(TAIL_BLOCK) + 15
    );
    assert!((picture.seconds - 102_400.0 / RATE).abs() < 1e-4);
    assert!((picture.range.0 - 0.25 * picture.seconds).abs() < 1e-4);
    assert!((picture.range.1 - 0.75 * picture.seconds).abs() < 1e-4);
    assert_eq!(
        (picture.whole.len(), picture.sound.len()),
        (COLUMNS, COLUMNS)
    );
    let level = |list: &[[f32; 2]], part: f32| list[(part * COLUMNS as f32) as usize][0];
    assert_eq!(level(&picture.whole, 0.1), 0.0);
    assert!((level(&picture.whole, 0.9) + 6.02).abs() < 0.01);
    assert!(level(&picture.sound, 0.2) < -100.0);
    assert!(level(&picture.sound, 0.4).abs() < 0.1);
    // The middle of the fade: half of the level 0.5.
    assert!((level(&picture.sound, 0.625) + 12.04).abs() < 0.2);
    assert!(level(&picture.sound, 0.8) < -100.0);
}
