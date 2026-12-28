//! The samples of the wave displays: a wave from its name, and one period of the live output.

use sounder_engine::TrackId;

use super::DISPLAY_POINTS;
use crate::controller::Controller;

/// Give one period of the output of the instrument of `track` while it
/// sounds, as [`DISPLAY_POINTS`] points with a peak of 1, or nothing.
pub fn live_cycle(controller: &Controller, track: TrackId) -> Vec<f32> {
    if !controller.instrument_wave_live(track) {
        return Vec::new();
    }
    let wave = controller.instrument_wave(track).unwrap_or_default();
    let Some(period) = one_period(wave) else {
        return Vec::new();
    };
    let peak = period.iter().fold(0.0_f32, |p, s| p.max(s.abs()));
    if peak <= f32::EPSILON {
        return Vec::new();
    }
    resample(period, DISPLAY_POINTS)
        .into_iter()
        .map(|s| s / peak)
        .collect()
}

/// Give the last full period of `wave`: the samples between the last two
/// rising zero crossings that are the same distance apart as the two before
/// them (within 2 %). Gives `None` for noise, a chord or a silence.
pub fn one_period(wave: &[f32]) -> Option<&[f32]> {
    let crossings: Vec<usize> = (1..wave.len())
        .rev()
        .filter(|&i| wave[i - 1] <= 0.0 && wave[i] > 0.0)
        .take(3)
        .collect();
    let [end, start, before] = crossings[..] else {
        return None;
    };
    let (length, previous) = ((end - start) as f32, (start - before) as f32);
    ((length - previous).abs() <= 0.02 * length && length >= 8.0).then(|| &wave[start..end])
}

/// Give `count` points of `samples` with linear interpolation.
pub fn resample(samples: &[f32], count: usize) -> Vec<f32> {
    let last = samples.len().saturating_sub(1) as f32;
    (0..count)
        .map(|n| {
            let at = n as f32 / (count - 1).max(1) as f32 * last;
            let (i, fraction) = (at as usize, at.fract());
            let next = samples.get(i + 1).copied().unwrap_or(samples[i]);
            samples[i] + (next - samples[i]) * fraction
        })
        .collect()
}

/// The phase offsets of the six side saws of the supersaw picture: the saws
/// of a supersaw drift apart, so one cycle shows a ramp with small steps.
const SUPERSAW_PHASES: [f32; 6] = [0.13, 0.29, 0.41, 0.58, 0.72, 0.86];

/// Give the value (-1 to 1) at `phase` (0 to 1) of a wave from its name
/// (lower case): saw, supersaw, square or pulse (with the pulse `width` from
/// 0 to 1), triangle, sine or noise. Other names give a saw.
pub fn named_wave(name: &str, width: f32, phase: f32) -> f32 {
    let t = phase.rem_euclid(1.0);
    let saw = |t: f32| 1.0 - 2.0 * t.rem_euclid(1.0);
    if name.contains("supersaw") {
        let sides: f32 = SUPERSAW_PHASES.iter().map(|o| saw(t + o)).sum();
        0.7 * saw(t) + 0.3 * sides / SUPERSAW_PHASES.len() as f32
    } else if name.contains("noise") {
        // A fixed random line: the picture does not flicker.
        let n = (t * 64.0) as u32;
        let hashed = n.wrapping_mul(2_654_435_761).rotate_left(13) ^ 0x9e37_79b9;
        (hashed >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    } else if name.contains("square") || name.contains("pulse") {
        let width = if name.contains("pulse") {
            width.clamp(0.05, 0.95)
        } else {
            0.5
        };
        if t < width { 1.0 } else { -1.0 }
    } else if name.contains("tri") {
        1.0 - 4.0 * (t - 0.5).abs()
    } else if name.contains("sine") {
        (t * std::f32::consts::TAU).sin()
    } else {
        saw(t)
    }
}

#[cfg(test)]
mod tests;
