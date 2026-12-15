//! Offline render and measurements for the tests of the synth plugins.
//!
//! The functions drive a [`SynthEngine`] directly, without CLAP, at a fixed
//! sample rate. The measurements come from [`sounder_dsp::analysis`].

use sounder_dsp::TransportInfo;
use sounder_dsp::analysis::{has_subnormal, magnitude};

use crate::engine::{SynthDef, SynthEngine};

/// The block size of the offline render, the same as a typical host block.
pub const BLOCK: usize = 256;

/// Make the engine of `D` and give it the parameter values (one for each spec).
pub fn engine_with<D: SynthDef>(sample_rate: f32, values: &[f64]) -> D::Engine {
    let mut engine = D::engine(sample_rate);
    for (index, spec) in D::PARAMS.iter().enumerate() {
        let value = values.get(index).copied().unwrap_or(spec.default);
        engine.set_param(index, value as f32);
    }
    engine
}

/// Check the sections of `D` ([`SynthDef::GROUPS`]): the first starts at
/// parameter 0, the starts go up, each start is a parameter, and each name is
/// not empty.
///
/// # Panics
///
/// Panics with the bad section if a check fails.
pub fn assert_groups<D: SynthDef>() {
    let groups = D::GROUPS;
    assert_eq!(
        groups.first().map(|g| g.0),
        Some(0),
        "the first section starts at 0"
    );
    for pair in groups.windows(2) {
        assert!(pair[0].0 < pair[1].0, "sections out of order: {pair:?}");
    }
    for (start, name) in groups {
        assert!(
            *start < D::PARAMS.len(),
            "section {name} starts after the last parameter"
        );
        assert!(!name.is_empty(), "section at {start} has no name");
    }
}

/// Render `frames` frames in blocks of [`BLOCK`] with a stopped transport. Give left and right.
pub fn render<E: SynthEngine>(engine: &mut E, frames: usize) -> (Vec<f32>, Vec<f32>) {
    let mut left = vec![0.0; frames];
    let mut right = vec![0.0; frames];
    let transport = TransportInfo::default();
    for (l, r) in left.chunks_mut(BLOCK).zip(right.chunks_mut(BLOCK)) {
        engine.render(l, r, &transport);
    }
    (left, right)
}

/// Play `key` for `hold` frames, then release it and render `tail` frames more. Give the left side.
pub fn render_note<E: SynthEngine>(
    engine: &mut E,
    key: u8,
    velocity: f32,
    hold: usize,
    tail: usize,
) -> Vec<f32> {
    engine.note_on(key, velocity);
    let (mut out, _) = render(engine, hold);
    engine.note_off(key);
    out.extend(render(engine, tail).0);
    out
}

/// Give the part of the signal energy that is not at a harmonic of `fundamental`.
///
/// 0 is a clean periodic sound, 1 is only noise or aliasing. Use a whole
/// number of cycles of the fundamental for an exact result. The harmonics
/// above half the sample rate are not counted: there, only aliasing can be.
pub fn inharmonic_ratio(signal: &[f32], fundamental: f32, sample_rate: f32) -> f32 {
    let total: f32 = signal.iter().map(|x| x * x).sum::<f32>() / signal.len().max(1) as f32;
    if total <= 0.0 {
        return 0.0;
    }
    let mut harmonic = 0.0;
    let mut frequency = fundamental;
    while frequency < sample_rate / 2.0 {
        let amplitude = magnitude(signal, frequency, sample_rate);
        harmonic += amplitude * amplitude / 2.0;
        frequency += fundamental;
    }
    (1.0 - harmonic / total).clamp(0.0, 1.0)
}

/// Tell if the signal has a sample that is not finite or is subnormal.
pub fn has_bad_samples(signal: &[f32]) -> bool {
    signal.iter().any(|x| !x.is_finite()) || has_subnormal(signal)
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    const RATE: f32 = 48_000.0;

    #[test]
    fn pure_saw_is_harmonic_and_noise_is_not() {
        let fundamental = 200.0;
        // An additive saw with only the harmonics below half the sample rate.
        let saw: Vec<f32> = (0..48_000)
            .map(|i| {
                let t = i as f32 / RATE;
                (1..120)
                    .map(|k| (2.0 * PI * fundamental * k as f32 * t).sin() / k as f32)
                    .sum()
            })
            .collect();
        assert!(inharmonic_ratio(&saw, fundamental, RATE) < 0.01);
        let mut seed = 1_u32;
        let noise: Vec<f32> = (0..48_000)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                seed as f32 / u32::MAX as f32 - 0.5
            })
            .collect();
        assert!(inharmonic_ratio(&noise, fundamental, RATE) > 0.9);
    }

    #[test]
    fn bad_samples() {
        assert!(has_bad_samples(&[0.0, f32::NAN]));
        assert!(has_bad_samples(&[1e-42]));
        assert!(!has_bad_samples(&[0.0, 0.5, -1.0]));
    }
}
