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
}
