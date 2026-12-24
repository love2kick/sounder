//! The measurements of a tail: how dense it starts, how fast it decays, and
//! how much a single line of its spectrum stands out.

pub(super) use super::super::*;
pub(super) use crate::effects::biquad::{Biquad, BiquadShape};
use crate::fft::Fft;
use crate::param::defaults;

pub(super) const RATE: f32 = 48_000.0;

/// The middle of each octave band in Hz.
pub(super) const OCTAVES: [f32; 7] = [125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0];

/// Give the start values for a wet sound without a pre-delay, with `changes`.
pub(super) fn wet(kind: Kind, changes: &[(usize, f32)]) -> Vec<f32> {
    let mut values = start_values();
    values[TYPE] = kind.value();
    values[MIX] = 1.0;
    values[PRE_DELAY] = 0.0;
    for (index, value) in changes {
        values[*index] = *value;
    }
    values
}

/// The values of the new types for the measurements: a usual Size and Decay.
pub(super) fn usual(kind: Kind) -> [(usize, f32); 2] {
    match kind {
        Kind::Classic => [(SIZE, 0.7), (DAMPING, 0.5)],
        Kind::Room => [(SIZE, 0.5), (DECAY, 0.8)],
        Kind::Hall => [(SIZE, 0.7), (DECAY, 2.0)],
        Kind::Plate => [(SIZE, 0.7), (DECAY, 1.6)],
        Kind::Ambience => [(SIZE, 0.5), (DECAY, 0.4)],
    }
}

/// Give the response of each side to an impulse on both sides.
pub(super) fn impulse(rate: f32, values: &[f32], seconds: f32) -> [Vec<f32>; 2] {
    let mut frames = vec![(0.0, 0.0); (seconds * rate) as usize];
    frames[0] = (1.0, 1.0);
    Reverb::new(rate, values).process_frames(&mut frames);
    // The sound of the first frame is only the dry signal: the wet one is later.
    sides(&frames)
}

pub(super) fn sides(frames: &[(f32, f32)]) -> [Vec<f32>; 2] {
    let (left, right) = frames.iter().copied().unzip();
    [left, right]
}

pub(super) fn energy(signal: &[f32]) -> f64 {
    signal.iter().map(|x| f64::from(*x).powi(2)).sum()
}

/// Give the time in ms at which the response is as dense as noise: 90 % of the part of
/// its samples outside one standard deviation, in a window of 20 ms.
pub(super) fn dense_after_ms(response: &[f32]) -> f32 {
    let window = (0.02 * RATE) as usize;
    let dense = |start: usize| {
        let part = &response[start..start + window];
        let limit = (energy(part) / window as f64).sqrt() as f32;
        let outside = part.iter().filter(|x| x.abs() > limit).count();
        limit > 0.0 && outside as f32 / window as f32 / 0.3173 >= 0.9
    };
    let start = (0..response.len() - window)
        .step_by(48)
        .find(|start| dense(*start));
    start.map_or(f32::INFINITY, |start| {
        (start + window / 2) as f32 * 1_000.0 / RATE
    })
}

/// Give for each octave how far the highest line of the spectrum is over the
/// median of the octave in dB. The window has one second from `start` on.
pub(super) fn lines_db(response: &[f32], start: f32) -> [f32; 7] {
    let size = 65_536;
    let length = RATE as usize;
    let from = (start * RATE) as usize;
    let mut re = vec![0.0; size];
    let mut im = vec![0.0; size];
    for (n, x) in response[from..].iter().take(length).enumerate() {
        let phase = std::f32::consts::TAU * n as f32 / length as f32;
        re[n] = x * (0.5 - 0.5 * phase.cos());
    }
    Fft::new(size).forward(&mut re, &mut im);
    OCTAVES.map(|hz| {
        let bin = |hz: f32| (hz * size as f32 / RATE) as usize;
        let range = bin(hz / std::f32::consts::SQRT_2)..bin(hz * std::f32::consts::SQRT_2);
        let mut power: Vec<f32> = range.map(|n| re[n].powi(2) + im[n].powi(2)).collect();
        power.sort_by(f32::total_cmp);
        10.0 * (power[power.len() - 1] / power[power.len() / 2]).log10()
    })
}

/// Keep one octave of a signal.
pub(super) fn octave(signal: &[f32], hz: f32, rate: f32) -> Vec<f32> {
    let mut filters = [Biquad::new(); 3];
    for filter in &mut filters {
        filter.set(BiquadShape::BandPass, hz, 2.0, 0.0, rate);
    }
    let pass = |x: &f32| filters.iter_mut().fold(*x, |x, f| f.process(x, 0.0).0);
    signal.iter().map(pass).collect()
}

/// Give the time for -60 dB in seconds from the energy that is left, between -5 and -35 dB.
pub(super) fn decay_time(signal: &[f32], rate: f32) -> f32 {
    let mut left = vec![0.0_f64; signal.len()];
    let mut sum = 0.0;
    for (n, x) in signal.iter().enumerate().rev() {
        sum += f64::from(*x).powi(2);
        left[n] = sum;
    }
    let at = |db: f64| {
        let limit = sum * 10.0_f64.powf(db / 10.0);
        left.iter().position(|e| *e < limit).unwrap_or(left.len())
    };
    2.0 * (at(-35.0) - at(-5.0)) as f32 / rate
}

/// Give the default values of an old reverb with a wet sound.
pub(super) fn classic(changes: &[(usize, f32)]) -> Vec<f32> {
    let mut values = defaults(&PARAMS);
    values[MIX] = 1.0;
    values[PRE_DELAY] = 0.0;
    for (index, value) in changes {
        values[*index] = *value;
    }
    values
}
