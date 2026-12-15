//! Offline time-stretch with WSOLA (waveform similarity overlap-add).
//!
//! The stretch changes the length of audio and keeps its pitch. It works in
//! frames of 40 ms with 50% overlap and a Hann window:
//!
//! 1. Output frame `k` starts at `k * hop`. Its nominal input position is the
//!    output position divided by the stretch factor.
//! 2. Near the nominal position (±10 ms), the stretch finds the input frame
//!    that matches best the natural continuation of the previous frame (the
//!    highest cross-correlation). Thus the overlap has no phase jumps.
//! 3. The window adds the frame into the output.
//!
//! The quality is basic: transients can double a little at large factors.
//! The function allocates: call it from a worker thread, never from the audio thread.

use std::f64::consts::TAU;

use sounder_core::buffer::AudioBuffer;

/// The frame length in seconds.
const FRAME_SECONDS: f64 = 0.04;

/// The search range around the nominal input position, as a part of the frame length.
const SEARCH_PART: f64 = 0.25;

/// Give a copy of `buffer` with the length multiplied by `factor` and the same pitch.
///
/// A factor of 2 makes the audio two times longer (half speed). The output
/// has `round(frames * factor)` frames. A factor that is not positive or not
/// finite gives a copy.
pub fn stretch(buffer: &AudioBuffer, factor: f64) -> AudioBuffer {
    let frames = buffer.frames();
    let channels: Vec<&[f32]> = (0..buffer.channel_count())
        .filter_map(|c| buffer.channel(c))
        .collect();
    if !(factor.is_finite() && factor > 0.0) || frames == 0 || (factor - 1.0).abs() < 1e-9 {
        return buffer.clone();
    }

    // An even frame length: the hop is exactly half of it.
    let size = ((f64::from(buffer.sample_rate()) * FRAME_SECONDS) as usize / 2 * 2).max(16);
    let hop = size / 2;
    let search = ((size as f64 * SEARCH_PART) as i64).max(1);
    // The periodic Hann window: two windows at half overlap add up to 1.
    let window: Vec<f32> = (0..size)
        .map(|n| (0.5 - 0.5 * (TAU * n as f64 / size as f64).cos()) as f32)
        .collect();
    let mono: Vec<f32> = (0..frames)
        .map(|i| channels.iter().map(|c| c[i]).sum::<f32>() / channels.len() as f32)
        .collect();

    // The output and the input have `hop` frames of silence before the start,
    // so the first real frame gets two windows like all others.
    let out_frames = (frames as f64 * factor).round() as usize;
    let mut out = vec![vec![0.0_f32; out_frames + 2 * size]; channels.len()];
    let read = |signal: &[f32], index: i64| -> f32 {
        index
            .checked_sub(hop as i64)
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| signal.get(i))
            .copied()
            .unwrap_or(0.0)
    };

    let mut previous: Option<i64> = None;
    let mut k = 0;
    while k * hop < out_frames + hop {
        let output = k * hop;
        let nominal = (hop as f64 + (output as f64 - hop as f64) / factor).round() as i64;
        let position = match previous {
            None => nominal,
            Some(previous) => {
                let target = previous + hop as i64;
                best_match(&mono, &read, target, nominal, search, hop)
            }
        };
        for (channel, signal) in out.iter_mut().zip(&channels) {
            for (n, weight) in window.iter().enumerate() {
                channel[output + n] += weight * read(signal, position + n as i64);
            }
        }
        previous = Some(position);
        k += 1;
    }

    let channels = out
        .into_iter()
        .map(|mut channel| {
            channel.drain(..hop);
            channel.truncate(out_frames);
            channel
        })
        .collect();
    AudioBuffer::new(buffer.sample_rate(), channels)
}

/// Find the input position near `nominal` whose frame matches best the frame at `target`.
///
/// The match is the cross-correlation over `length` frames. The search uses
/// a coarse step first, then the frames next to the best coarse position.
fn best_match(
    mono: &[f32],
    read: &impl Fn(&[f32], i64) -> f32,
    target: i64,
    nominal: i64,
    search: i64,
    length: usize,
) -> i64 {
    const STEP: i64 = 2;
    let score = |candidate: i64| -> f32 {
        (0..length)
            .step_by(2)
            .map(|n| read(mono, target + n as i64) * read(mono, candidate + n as i64))
            .sum()
    };
    let mut best = nominal;
    let mut best_score = f32::MIN;
    let mut offset = -search;
    while offset <= search {
        let value = score(nominal + offset);
        if value > best_score {
            best_score = value;
            best = nominal + offset;
        }
        offset += STEP;
    }
    for candidate in [best - 1, best + 1] {
        let value = score(candidate);
        if value > best_score {
            best_score = value;
            best = candidate;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 8_000;

    fn sine(hz: f64, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|n| (TAU * hz * n as f64 / f64::from(RATE)).sin() as f32 * 0.5)
            .collect()
    }

    /// Give the frequency from the rising zero crossings in the middle half.
    fn frequency(samples: &[f32]) -> f64 {
        let part = &samples[samples.len() / 4..samples.len() * 3 / 4];
        let crossings = part
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count();
        crossings as f64 * f64::from(RATE) / part.len() as f64
    }

    #[test]
    fn length_is_frames_times_factor() {
        let buffer = AudioBuffer::new(RATE, vec![sine(200.0, 8_000)]);
        for factor in [0.5, 0.8, 1.25, 2.0] {
            let out = stretch(&buffer, factor);
            assert_eq!(out.frames(), (8_000.0 * factor) as usize, "factor {factor}");
        }
    }

    #[test]
    fn pitch_does_not_change() {
        let buffer = AudioBuffer::new(RATE, vec![sine(200.0, 16_000)]);
        for factor in [0.75, 1.5] {
            let out = stretch(&buffer, factor);
            let hz = frequency(out.channel(0).unwrap());
            assert!((hz - 200.0).abs() < 4.0, "factor {factor}: {hz} Hz");
        }
    }

    #[test]
    fn level_stays_the_same() {
        let buffer = AudioBuffer::new(RATE, vec![sine(200.0, 16_000)]);
        let out = stretch(&buffer, 1.5);
        let samples = out.channel(0).unwrap();
        let middle = &samples[samples.len() / 4..samples.len() * 3 / 4];
        let peak = middle.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!((peak - 0.5).abs() < 0.05, "peak {peak}");
    }

    #[test]
    fn channels_keep_their_signals() {
        let left = sine(200.0, 8_000);
        let right: Vec<f32> = left.iter().map(|s| -s).collect();
        let out = stretch(&AudioBuffer::new(RATE, vec![left, right]), 1.3);
        assert_eq!(out.channel_count(), 2);
        let (l, r) = (out.channel(0).unwrap(), out.channel(1).unwrap());
        assert!(l.iter().zip(r).all(|(a, b)| (a + b).abs() < 1e-6));
    }

    #[test]
    fn factor_one_and_bad_factors_give_a_copy() {
        let buffer = AudioBuffer::new(RATE, vec![sine(200.0, 1_000)]);
        assert_eq!(stretch(&buffer, 1.0), buffer);
        assert_eq!(stretch(&buffer, 0.0), buffer);
        assert_eq!(stretch(&buffer, f64::NAN), buffer);
        let empty = AudioBuffer::new(RATE, vec![Vec::new()]);
        assert_eq!(stretch(&empty, 2.0).frames(), 0);
    }
}
