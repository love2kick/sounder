use super::*;

const INPUT: f64 = 246_312.0;

/// Convert `frames` frames of the input `signal(sample)` in blocks of `block` frames.
fn convert(
    output_rate: f64,
    frames: usize,
    block: usize,
    signal: impl Fn(usize) -> f32,
) -> Vec<f32> {
    let mut converter = RateConverter::new(INPUT, output_rate);
    let mut at = 0;
    let mut all = vec![0.0; frames];
    for left in all.chunks_mut(block) {
        let count = converter.input_len(left.len());
        let input: Vec<f32> = (at..at + count).map(&signal).collect();
        at += count;
        let mut right = vec![0.0; left.len()];
        converter.convert([&input, &input], [left, &mut right]);
        assert_eq!(left, &right[..]);
    }
    all
}

fn sine(hz: f64) -> impl Fn(usize) -> f32 {
    move |sample| (2.0 * PI * hz * sample as f64 / INPUT).sin() as f32
}

/// Give the level of a sine at `hz` after the converter in dB.
fn gain(output_rate: f64, hz: f64) -> f64 {
    // A tenth of a second has whole periods of all tones of the test.
    let frames = (output_rate / 10.0) as usize;
    let out = convert(output_rate, frames + 500, 64, sine(hz));
    let sum: f64 = out[500..].iter().map(|x| f64::from(*x).powi(2)).sum();
    10.0 * (2.0 * sum / frames as f64 + 1e-30).log10()
}

#[test]
fn the_pass_band_is_flat_and_the_stop_band_is_quiet() {
    // 28 kHz folds back to 20 kHz at 48 kHz.
    for (rate, hz, low, high) in [
        (48_000.0, 100.0, -0.01, 0.01),
        (48_000.0, 10_000.0, -0.01, 0.01),
        (48_000.0, 15_000.0, -0.05, 0.05),
        (48_000.0, 28_000.0, -200.0, -80.0),
        (48_000.0, 60_000.0, -200.0, -85.0),
        (44_100.0, 14_000.0, -0.1, 0.05),
        (96_000.0, 20_000.0, -0.05, 0.05),
        (192_000.0, 20_000.0, -0.05, 0.05),
    ] {
        let gain = gain(rate, hz);
        assert!(
            (low..high).contains(&gain),
            "{hz} Hz at {rate} Hz: {gain} dB"
        );
    }
}

#[test]
fn a_constant_stays_the_same_constant() {
    for rate in [44_100.0, 48_000.0, 192_000.0] {
        let out = convert(rate, 3_000, 64, |_| 0.7);
        assert!(out[500..].iter().all(|x| (x - 0.7).abs() < 1e-5));
    }
}

#[test]
fn the_block_size_does_not_change_a_bit() {
    let signal = |sample: usize| ((sample * 7_919) % 1_000) as f32 / 500.0 - 1.0;
    for rate in [8_000.0, 44_100.0, 48_000.0, 192_000.0] {
        let whole = convert(rate, 1_000, 64, signal);
        for block in [1, 7, 33] {
            assert_eq!(convert(rate, 1_000, block, signal), whole, "{rate} {block}");
        }
    }
}

#[test]
fn the_delay_is_64_input_samples() {
    let out = convert(48_000.0, 2_000, 64, |sample| sample as f32);
    // The output frame n is at the input place (n + 1) × ratio. The newest sample is one before.
    let place = 1_000.0 * INPUT / 48_000.0 - 1.0;
    assert!(
        (f64::from(out[999]) - (place - 64.0)).abs() < 0.01,
        "{}",
        out[999]
    );
}

#[test]
fn silence_after_a_sound_is_exact() {
    let out = convert(
        48_000.0,
        200,
        64,
        |sample| if sample < 100 { 1.0 } else { 0.0 },
    );
    assert!(out[..40].iter().any(|x| *x != 0.0));
    assert!(out[128..].iter().all(|x| x.to_bits() == 0));
}

#[test]
fn the_lowest_rate_fits_into_the_buffers() {
    let converter = RateConverter::new(255_682.0, 1.0);
    assert!(converter.input_len(MAX_FRAMES) < MAX_INPUT);
}
