//! Measurements of rendered signals for tests: level, pitch and spectrum.
//!
//! These functions are for tests and tools, not for the audio thread.

use std::f64::consts::TAU;

/// Give the largest absolute sample value.
pub fn peak(signal: &[f32]) -> f32 {
    signal.iter().fold(0.0, |peak: f32, x| peak.max(x.abs()))
}

/// Give the root mean square level.
pub fn rms(signal: &[f32]) -> f32 {
    if signal.is_empty() {
        return 0.0;
    }
    let sum: f64 = signal.iter().map(|x| f64::from(*x) * f64::from(*x)).sum();
    (sum / signal.len() as f64).sqrt() as f32
}

/// Give the amplitude of the sine at `frequency` Hz in the signal (Goertzel).
///
/// A full-scale sine at the frequency gives about 1. The result is exact
/// when the signal holds a whole number of cycles.
pub fn magnitude(signal: &[f32], frequency: f32, sample_rate: f32) -> f32 {
    let omega = TAU * f64::from(frequency) / f64::from(sample_rate);
    let coefficient = 2.0 * omega.cos();
    let (mut s1, mut s2) = (0.0_f64, 0.0_f64);
    for x in signal {
        let s0 = f64::from(*x) + coefficient * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = s1 * s1 + s2 * s2 - coefficient * s1 * s2;
    (2.0 * power.max(0.0).sqrt() / signal.len().max(1) as f64) as f32
}

/// The lowest pitch that [`detect_pitch`] finds, in Hz.
pub const MIN_PITCH: f32 = 40.0;

/// Give the pitch in Hz of a signal with one note, or `None` for noise or silence.
///
/// The method is YIN (A. de Cheveigné and H. Kawahara, 2002): the cumulative
/// mean normalized difference of the signal with itself, the first lag below
/// a threshold, and a parabola through the three values around that lag. The
/// signal must hold at least two periods of the lowest pitch: 2048 samples
/// at 48 kHz find pitches from about 47 Hz.
pub fn detect_pitch(signal: &[f32], sample_rate: f32) -> Option<f32> {
    const THRESHOLD: f32 = 0.15;
    let max_lag = ((sample_rate / MIN_PITCH) as usize).min(signal.len() / 2);
    let window = signal.len() - max_lag;
    if max_lag < 4 || rms(signal) < 1e-4 {
        return None;
    }
    let mut difference = vec![0.0_f32; max_lag + 1];
    for (lag, value) in difference.iter_mut().enumerate().skip(1) {
        *value = signal[..window]
            .iter()
            .zip(&signal[lag..lag + window])
            .map(|(a, b)| (a - b) * (a - b))
            .sum();
    }
    let mut normalized = vec![1.0_f32; max_lag + 1];
    let mut sum = 0.0;
    for lag in 1..=max_lag {
        sum += difference[lag];
        normalized[lag] = if sum > 0.0 {
            difference[lag] * lag as f32 / sum
        } else {
            1.0
        };
    }
    let mut lag = (2..max_lag).find(|&lag| normalized[lag] < THRESHOLD)?;
    while lag + 1 < max_lag && normalized[lag + 1] < normalized[lag] {
        lag += 1;
    }
    let (a, b, c) = (normalized[lag - 1], normalized[lag], normalized[lag + 1]);
    let curve = a - 2.0 * b + c;
    let shift = if curve.abs() > 1e-9 {
        0.5 * (a - c) / curve
    } else {
        0.0
    };
    Some(sample_rate / (lag as f32 + shift))
}

/// Give the pitch in Hz from the rising zero crossings, or `None` with fewer than two.
///
/// Good for signals with one strong fundamental, for example a filtered saw.
pub fn zero_crossing_pitch(signal: &[f32], sample_rate: f32) -> Option<f32> {
    let crossings: Vec<f64> = signal
        .windows(2)
        .enumerate()
        .filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0)
        .map(|(i, w)| i as f64 + f64::from(-w[0] / (w[1] - w[0])))
        .collect();
    if crossings.len() < 2 {
        return None;
    }
    let (first, last) = (crossings.first()?, crossings.last()?);
    let cycles = (crossings.len() - 1) as f64;
    Some((cycles * f64::from(sample_rate) / (last - first)) as f32)
}

/// Tell if the signal has a subnormal value (a denormal), which costs much CPU time.
pub fn has_subnormal(signal: &[f32]) -> bool {
    signal.iter().any(|x| x.is_subnormal())
}

/// The lowest loudness that [`integrated_loudness`] gives, in LUFS (the absolute gate).
pub const LOUDNESS_FLOOR: f64 = -70.0;

/// Give the integrated loudness of a signal in LUFS (ITU-R BS.1770-4, EBU R 128).
///
/// `channels` holds one slice for each channel (left and right, or one for
/// mono). The method: the K-weighting filter (a high shelf and a high-pass),
/// the mean square in blocks of 400 ms with 75 % overlap, an absolute gate at
/// -70 LUFS and a relative gate 10 LU below the mean of the blocks that pass.
/// Silence and signals shorter than one block give [`LOUDNESS_FLOOR`].
pub fn integrated_loudness(channels: &[&[f32]], sample_rate: f32) -> f64 {
    let frames = channels.iter().map(|c| c.len()).min().unwrap_or(0);
    let block = (0.4 * f64::from(sample_rate)) as usize;
    let hop = block / 4;
    if channels.is_empty() || block == 0 || frames < block {
        return LOUDNESS_FLOOR;
    }
    let weighted: Vec<Vec<f64>> = channels
        .iter()
        .map(|c| k_weighting(&c[..frames], f64::from(sample_rate)))
        .collect();
    // The power of each block: the sum of the mean squares of the channels.
    let powers: Vec<f64> = (0..=(frames - block) / hop)
        .map(|k| {
            weighted
                .iter()
                .map(|c| {
                    c[k * hop..k * hop + block]
                        .iter()
                        .map(|x| x * x)
                        .sum::<f64>()
                })
                .sum::<f64>()
                / block as f64
        })
        .collect();
    let loudness = |power: f64| -0.691 + 10.0 * power.max(1e-20).log10();
    let mean = |gate: f64| {
        let passed: Vec<f64> = powers
            .iter()
            .copied()
            .filter(|p| loudness(*p) > gate)
            .collect();
        (!passed.is_empty()).then(|| passed.iter().sum::<f64>() / passed.len() as f64)
    };
    let Some(absolute) = mean(LOUDNESS_FLOOR) else {
        return LOUDNESS_FLOOR;
    };
    mean(loudness(absolute) - 10.0)
        .map_or(LOUDNESS_FLOOR, |power| loudness(power).max(LOUDNESS_FLOOR))
}

/// Give the highest momentary loudness of a signal in LUFS: the loudest block
/// of 400 ms (EBU R 128), with blocks every 100 ms and no gate.
///
/// A signal shorter than one block gets silence at its end, so a drum hit of
/// 0.1 s has a value (the integrated loudness of such a hit is the floor).
/// Silence gives [`LOUDNESS_FLOOR`].
pub fn max_momentary_loudness(channels: &[&[f32]], sample_rate: f32) -> f64 {
    let frames = channels.iter().map(|c| c.len()).min().unwrap_or(0);
    let block = (0.4 * f64::from(sample_rate)) as usize;
    let hop = (block / 4).max(1);
    if channels.is_empty() || block == 0 || frames == 0 {
        return LOUDNESS_FLOOR;
    }
    let length = frames.max(block);
    let weighted: Vec<Vec<f64>> = channels
        .iter()
        .map(|c| {
            let mut padded = c[..frames].to_vec();
            padded.resize(length, 0.0);
            k_weighting(&padded, f64::from(sample_rate))
        })
        .collect();
    let power = (0..=(length - block) / hop)
        .map(|k| {
            weighted
                .iter()
                .map(|c| {
                    c[k * hop..k * hop + block]
                        .iter()
                        .map(|x| x * x)
                        .sum::<f64>()
                })
                .sum::<f64>()
                / block as f64
        })
        .fold(0.0, f64::max);
    (-0.691 + 10.0 * power.max(1e-20).log10()).max(LOUDNESS_FLOOR)
}

/// Filter a signal with the K-weighting of BS.1770 at any sample rate.
fn k_weighting(signal: &[f32], rate: f64) -> Vec<f64> {
    let [shelf, high_pass] = k_weighting_coefficients(rate);
    let first: Vec<f64> = biquad(signal.iter().map(|x| f64::from(*x)), shelf);
    biquad(first.into_iter(), high_pass)
}

/// Give the two biquads of the K-weighting of BS.1770 at a sample rate, each
/// as `[b0, b1, b2, a1, a2]`: a high shelf, then a high-pass.
///
/// The coefficients come from the analog prototypes (the method of
/// `libebur128`), so they match the table of the standard at 48 kHz.
pub fn k_weighting_coefficients(rate: f64) -> [[f64; 5]; 2] {
    use std::f64::consts::PI;
    // Stage 1: a high shelf of about +4 dB above 1.5 kHz.
    let k = (PI * 1_681.974_450_955_533 / rate).tan();
    let (vh, q) = (
        10f64.powf(3.999_843_853_973_347 / 20.0),
        0.707_175_236_955_419_6,
    );
    let vb = vh.powf(0.499_666_774_154_541_6);
    let a0 = 1.0 + k / q + k * k;
    let shelf = [
        (vh + vb * k / q + k * k) / a0,
        2.0 * (k * k - vh) / a0,
        (vh - vb * k / q + k * k) / a0,
        2.0 * (k * k - 1.0) / a0,
        (1.0 - k / q + k * k) / a0,
    ];
    // Stage 2: a high-pass at about 38 Hz.
    let k = (PI * 38.135_470_876_024_44 / rate).tan();
    let q = 0.500_327_037_323_877_3;
    let a0 = 1.0 + k / q + k * k;
    let high_pass = [
        1.0,
        -2.0,
        1.0,
        2.0 * (k * k - 1.0) / a0,
        (1.0 - k / q + k * k) / a0,
    ];
    [shelf, high_pass]
}

/// Run a direct form I biquad with the coefficients `[b0, b1, b2, a1, a2]`.
fn biquad(signal: impl Iterator<Item = f64>, [b0, b1, b2, a1, a2]: [f64; 5]) -> Vec<f64> {
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    signal
        .map(|x| {
            let y = b0 * x + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, x, y1, y);
            y
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    const RATE: f32 = 48_000.0;

    fn sine(frequency: f32, amplitude: f32) -> Vec<f32> {
        (0..48_000)
            .map(|i| amplitude * (2.0 * PI * frequency * i as f32 / RATE).sin())
            .collect()
    }

    #[test]
    fn magnitude_finds_sine_amplitude() {
        let signal = sine(1_000.0, 0.5);
        assert!((magnitude(&signal, 1_000.0, RATE) - 0.5).abs() < 0.01);
        assert!(magnitude(&signal, 3_000.0, RATE) < 0.01);
    }

    #[test]
    fn pitch_of_sine() {
        let pitch = zero_crossing_pitch(&sine(440.0, 1.0), RATE).unwrap_or(0.0);
        assert!((pitch - 440.0).abs() < 0.1, "{pitch}");
        assert_eq!(zero_crossing_pitch(&[0.0; 10], RATE), None);
    }

    #[test]
    fn levels() {
        let signal = sine(100.0, 1.0);
        assert!((peak(&signal) - 1.0).abs() < 1e-3);
        assert!((rms(&signal) - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
        assert!(has_subnormal(&[1e-40]));
        assert!(!has_subnormal(&signal));
    }

    #[test]
    fn detect_pitch_finds_the_note_within_one_cent() {
        let rate = 48_000.0;
        for hz in [55.0_f32, 82.41, 440.0, 1_000.0] {
            let signal: Vec<f32> = (0..2_048)
                .map(|n| {
                    let t = n as f32 / rate;
                    // A sine with two harmonics, like a plucked string.
                    (std::f32::consts::TAU * hz * t).sin()
                        + 0.5 * (std::f32::consts::TAU * 2.0 * hz * t).sin()
                        + 0.25 * (std::f32::consts::TAU * 3.0 * hz * t).sin()
                })
                .collect();
            let found = detect_pitch(&signal, rate).unwrap();
            let cents = 1_200.0 * (found / hz).log2();
            assert!(cents.abs() < 1.0, "{hz}: {found}");
        }
        assert_eq!(detect_pitch(&[0.0; 2_048], rate), None);
    }
    #[test]
    fn loudness_of_sine_and_silence() {
        // A 1 kHz sine in both channels: the K-weighting is about 0 dB at
        // 1 kHz, so the loudness is the peak level in dB.
        let signal = sine(1_000.0, 0.5);
        let lufs = integrated_loudness(&[&signal, &signal], RATE);
        assert!((lufs + 6.02).abs() < 0.2, "{lufs}");
        let mono = integrated_loudness(&[&signal], RATE);
        assert!((mono - lufs + 3.01).abs() < 0.1, "{mono}");
        assert_eq!(integrated_loudness(&[&[0.0; 48_000]], RATE), LOUDNESS_FLOOR);
        assert_eq!(integrated_loudness(&[&signal[..100]], RATE), LOUDNESS_FLOOR);
    }

    #[test]
    fn loudness_gate_ignores_silence() {
        let mut signal = sine(1_000.0, 0.5);
        signal.extend(std::iter::repeat_n(0.0, 96_000));
        // Only the blocks at the end of the sine lower the value a little.
        let lufs = integrated_loudness(&[&signal, &signal], RATE);
        assert!((lufs + 6.02).abs() < 1.0, "{lufs}");
    }

    #[test]
    fn momentary_loudness_reads_a_short_hit() {
        // A hit of 0.1 s: the integrated loudness is the floor, the momentary
        // value is the hit in a block of 400 ms (a quarter of the power, -6 dB).
        let signal = sine(1_000.0, 0.5);
        let hit = &signal[..4_800];
        assert_eq!(integrated_loudness(&[hit, hit], RATE), LOUDNESS_FLOOR);
        let momentary = max_momentary_loudness(&[hit, hit], RATE);
        assert!((momentary + 12.04).abs() < 0.5, "{momentary}");
        let long = max_momentary_loudness(&[&signal, &signal], RATE);
        assert!((long + 6.02).abs() < 0.2, "{long}");
        assert_eq!(max_momentary_loudness(&[&[0.0; 100]], RATE), LOUDNESS_FLOOR);
    }
}
