//! Offline warp: make audio for a new timing with one of the warp modes.
//!
//! A [`TimeMap`] gives the input frame for each output frame. A constant
//! factor is a straight line. Warp markers make a line of straight parts. The
//! modes ([`WarpMode`]):
//!
//! - Beats: cut the input at its transients. Each part starts at its mapped
//!   output position and plays at its original speed. A part that is too long
//!   ends with a short fade. A part that is too short ends with a fade and
//!   silence.
//! - Tones: WSOLA (waveform similarity overlap-add) with frames of 40 ms. Near
//!   the mapped input position (±10 ms) it finds the frame that matches best
//!   the continuation of the previous frame, so the overlap has no phase jumps.
//! - Texture: overlap-add of grains of 100 ms at the mapped positions with a
//!   small random offset and no search.
//! - Re-Pitch: read the input at the mapped position with cubic
//!   interpolation, like a tape at another speed. The pitch changes.
//! - Complex: a phase vocoder with frames of 2048 points. The phase of each
//!   frequency advances by its measured frequency, so the pitch stays the same
//!   for each speed. All channels use the phase advance of their sum, so the
//!   stereo image stays.
//!
//! A transpose (all modes except Re-Pitch) renders `2^(semitones / 12)` times
//! longer and then reads the result faster with cubic interpolation.
//!
//! The functions allocate: call them from a worker thread, never from the
//! audio thread.

use std::f32::consts::PI;

use sounder_core::buffer::AudioBuffer;
pub use sounder_core::warp::WarpMode;
use sounder_core::warp::{inverse, piecewise};

use crate::fft::{Fft, hann};

/// The frame length of the Tones mode in seconds.
const TONES_FRAME_SECONDS: f64 = 0.04;

/// The search range of the Tones mode around the mapped position, as a part of the frame length.
const TONES_SEARCH_PART: f64 = 0.25;

/// The grain length of the Texture mode in seconds.
const GRAIN_SECONDS: f64 = 0.1;

/// The largest random offset of a grain, as a part of the grain length.
const GRAIN_JITTER: f64 = 0.25;

/// The fade at the end of a part in the Beats mode in seconds.
const BEAT_FADE_SECONDS: f64 = 0.005;

/// The frame size of the Complex mode.
const VOCODER_SIZE: usize = 2048;

/// The hop of the Complex mode: a quarter of the frame.
const VOCODER_HOP: usize = VOCODER_SIZE / 4;

/// The input frame for each output frame. See the module documentation.
#[derive(Debug, Clone, PartialEq)]
pub struct TimeMap {
    /// `(output frame, input frame)` pairs with both values increasing.
    points: Vec<(f64, f64)>,
    /// The input frames for each output frame after the last point.
    end_slope: f64,
}

impl TimeMap {
    /// Make a map through `points` (`(output frame, input frame)`, both
    /// increasing) that continues with `end_slope` input frames for each output
    /// frame after the last point.
    pub fn new(points: Vec<(f64, f64)>, end_slope: f64) -> Self {
        Self { points, end_slope }
    }

    /// Make a map for a constant length factor: 2 makes the audio two times longer.
    pub fn linear(factor: f64) -> Self {
        Self::new(vec![(0.0, 0.0)], 1.0 / factor)
    }

    /// Give the input frame for the output frame `output`.
    pub fn input_at(&self, output: f64) -> f64 {
        piecewise(&self.points, self.end_slope, output)
    }

    /// Give the output frame for the input frame `input`.
    pub fn output_at(&self, input: f64) -> f64 {
        piecewise(&inverse(&self.points), 1.0 / self.end_slope, input)
    }

    /// Give the map for an output that is `factor` times longer.
    fn scaled(&self, factor: f64) -> Self {
        let points = self.points.iter().map(|&(o, i)| (o * factor, i)).collect();
        Self::new(points, self.end_slope / factor)
    }
}

/// Give a copy of `buffer` with the length multiplied by `factor` and the same pitch (Tones mode).
///
/// A factor of 2 makes the audio two times longer (half speed). The output
/// has `round(frames * factor)` frames. A factor that is not positive or not
/// finite gives a copy.
pub fn stretch(buffer: &AudioBuffer, factor: f64) -> AudioBuffer {
    if !(factor.is_finite() && factor > 0.0) || (factor - 1.0).abs() < 1e-9 {
        return buffer.clone();
    }
    let frames = (buffer.frames() as f64 * factor).round() as usize;
    render(
        buffer,
        &TimeMap::linear(factor),
        frames,
        WarpMode::Tones,
        0.0,
        &[],
    )
}

/// Make `out_frames` frames of audio from `buffer` with the timing of `map`.
///
/// `transpose` is in semitones (Re-Pitch ignores it). `transients` are the
/// input frames where the Beats mode cuts the audio; the other modes ignore
/// them. An empty input gives silence.
pub fn render(
    buffer: &AudioBuffer,
    map: &TimeMap,
    out_frames: usize,
    mode: WarpMode,
    transpose: f32,
    transients: &[u64],
) -> AudioBuffer {
    let channels: Vec<&[f32]> = (0..buffer.channel_count())
        .filter_map(|c| buffer.channel(c))
        .collect();
    let rate = buffer.sample_rate();
    if buffer.frames() == 0 || channels.is_empty() {
        return AudioBuffer::new(rate, vec![vec![0.0; out_frames]; channels.len().max(1)]);
    }
    let pitch = 2.0_f64.powf(f64::from(transpose) / 12.0);
    let shifted = mode != WarpMode::RePitch && (pitch - 1.0).abs() > 1e-6;
    let (map, frames) = if shifted {
        (
            map.scaled(pitch),
            (out_frames as f64 * pitch).round() as usize,
        )
    } else {
        (map.clone(), out_frames)
    };
    let rendered: Vec<Vec<f32>> = match mode {
        WarpMode::Beats => beats(&channels, &map, frames, rate, transients),
        WarpMode::Tones => wsola(&channels, &map, frames, rate),
        WarpMode::Texture => texture(&channels, &map, frames, rate),
        WarpMode::RePitch => channels
            .iter()
            .map(|c| {
                (0..frames)
                    .map(|n| cubic(c, map.input_at(n as f64)))
                    .collect()
            })
            .collect(),
        WarpMode::Complex => vocoder(&channels, &map, frames),
    };
    let rendered = if shifted {
        rendered
            .iter()
            .map(|c| {
                (0..out_frames)
                    .map(|n| cubic(c, n as f64 * pitch))
                    .collect()
            })
            .collect()
    } else {
        rendered
    };
    AudioBuffer::new(rate, rendered)
}

/// Read `signal` at a fractional position with cubic (Catmull-Rom) interpolation. Outside is silence.
fn cubic(signal: &[f32], position: f64) -> f32 {
    let at = |i: i64| -> f32 {
        usize::try_from(i)
            .ok()
            .and_then(|i| signal.get(i))
            .copied()
            .unwrap_or(0.0)
    };
    let base = position.floor();
    let t = (position - base) as f32;
    let i = base as i64;
    let (p0, p1, p2, p3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
    p1 + 0.5
        * t
        * (p2 - p0 + t * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * (3.0 * (p1 - p2) + p3 - p0)))
}

/// Read `signal` at `index`. Outside is silence.
fn read(signal: &[f32], index: i64) -> f32 {
    usize::try_from(index)
        .ok()
        .and_then(|i| signal.get(i))
        .copied()
        .unwrap_or(0.0)
}

/// Give the mean of the channels.
fn mono(channels: &[&[f32]]) -> Vec<f32> {
    let frames = channels[0].len();
    (0..frames)
        .map(|i| channels.iter().map(|c| c[i]).sum::<f32>() / channels.len() as f32)
        .collect()
}

/// The Beats mode. See the module documentation.
fn beats(
    channels: &[&[f32]],
    map: &TimeMap,
    frames: usize,
    rate: u32,
    transients: &[u64],
) -> Vec<Vec<f32>> {
    let input_frames = channels[0].len() as u64;
    let mut cuts: Vec<u64> = std::iter::once(0)
        .chain(transients.iter().copied())
        .filter(|&t| t < input_frames)
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    let fade = (f64::from(rate) * BEAT_FADE_SECONDS).max(1.0) as usize;
    let out_of = |input: u64| map.output_at(input as f64).round().max(0.0) as usize;
    let mut out = vec![vec![0.0_f32; frames]; channels.len()];
    for (index, &cut) in cuts.iter().enumerate() {
        let next = cuts.get(index + 1).copied().unwrap_or(input_frames);
        let start = out_of(cut).min(frames);
        let end = if index + 1 < cuts.len() {
            out_of(next).min(frames)
        } else {
            frames
        };
        let room = end.saturating_sub(start);
        let own = (next - cut) as usize;
        // The part plays its own audio at the original speed, at most to the next transient.
        let length = room.min(own);
        // A part that does not join the next part ends with a fade.
        let fade = if room == own { 0 } else { fade.min(length) };
        for (channel, signal) in out.iter_mut().zip(channels) {
            for n in 0..length {
                let left = length - n;
                let gain = if left <= fade {
                    left as f32 / fade as f32
                } else {
                    1.0
                };
                channel[start + n] = read(signal, (cut as usize + n) as i64) * gain;
            }
        }
    }
    out
}

/// The Tones mode (WSOLA). See the module documentation.
fn wsola(channels: &[&[f32]], map: &TimeMap, frames: usize, rate: u32) -> Vec<Vec<f32>> {
    // An even frame length: the hop is exactly half of it.
    let size = ((f64::from(rate) * TONES_FRAME_SECONDS) as usize / 2 * 2).max(16);
    let hop = size / 2;
    let search = ((size as f64 * TONES_SEARCH_PART) as i64).max(1);
    let window = hann(size);
    let mono = mono(channels);

    // The output and the input have `hop` frames of silence before the start,
    // so the first real frame gets two windows like all others.
    let padded = |signal: &[f32], index: i64| read(signal, index - hop as i64);
    let mut out = vec![vec![0.0_f32; frames + 2 * size]; channels.len()];
    let mut previous: Option<i64> = None;
    let mut k = 0;
    while k * hop < frames + hop {
        let output = k * hop;
        let nominal = (hop as f64 + map.input_at(output as f64 - hop as f64)).round() as i64;
        let position = match previous {
            None => nominal,
            Some(previous) => {
                best_match(&mono, &padded, previous + hop as i64, nominal, search, hop)
            }
        };
        for (channel, signal) in out.iter_mut().zip(channels) {
            for (n, weight) in window.iter().enumerate() {
                channel[output + n] += weight * padded(signal, position + n as i64);
            }
        }
        previous = Some(position);
        k += 1;
    }
    out.into_iter()
        .map(|mut channel| {
            channel.drain(..hop);
            channel.truncate(frames);
            channel
        })
        .collect()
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

/// The Texture mode. See the module documentation.
fn texture(channels: &[&[f32]], map: &TimeMap, frames: usize, rate: u32) -> Vec<Vec<f32>> {
    let size = ((f64::from(rate) * GRAIN_SECONDS) as usize / 4 * 4).max(16);
    let hop = size / 4;
    let window = hann(size);
    let jitter = (size as f64 * GRAIN_JITTER) as i64;
    // A fixed seed: the same input gives the same output.
    let mut seed: u32 = 0x9E37_79B9;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    // The output has `size` frames of room before the start: the first grains begin there.
    let mut out = vec![vec![0.0_f32; frames + 2 * size]; channels.len()];
    for begin in (0..frames + size).step_by(hop) {
        // The grain center is at the output frame `begin + size / 2 - size`.
        let center = begin as f64 - (size / 2) as f64;
        let offset = (i64::from(random() % 2001) - 1000) * jitter / 1000;
        let position = (map.input_at(center) - (size / 2) as f64).round() as i64 + offset;
        for (channel, signal) in out.iter_mut().zip(channels) {
            for (n, weight) in window.iter().enumerate() {
                channel[begin + n] += weight * read(signal, position + n as i64);
            }
        }
    }
    // Hann windows at a quarter hop add up to 2.
    out.into_iter()
        .map(|channel| {
            channel[size..size + frames]
                .iter()
                .map(|s| s * 0.5)
                .collect()
        })
        .collect()
}

/// The Complex mode (phase vocoder). See the module documentation.
fn vocoder(channels: &[&[f32]], map: &TimeMap, frames: usize) -> Vec<Vec<f32>> {
    let size = VOCODER_SIZE;
    let hop = VOCODER_HOP;
    let bins = size / 2 + 1;
    let fft = Fft::new(size);
    let window = hann(size);
    let mono = mono(channels);
    let expected: Vec<f32> = (0..bins)
        .map(|b| 2.0 * PI * b as f32 * hop as f32 / size as f32)
        .collect();

    let mut re = vec![0.0_f32; size];
    let mut im = vec![0.0_f32; size];
    // Give the spectrum of a windowed frame that starts at `start`.
    let spectrum = |signal: &[f32], start: i64, re: &mut Vec<f32>, im: &mut Vec<f32>| {
        for n in 0..size {
            re[n] = read(signal, start + n as i64) * window[n];
            im[n] = 0.0;
        }
        fft.forward(re, im);
    };

    let mut out = vec![vec![0.0_f32; frames + 2 * size]; channels.len()];
    let mut phases = vec![vec![0.0_f32; bins]; channels.len()];
    let mut previous_phase = vec![0.0_f32; bins];
    let mut first = true;
    // The output has `size` frames of room before the start: the first frames begin there.
    for begin in (0..frames + size).step_by(hop) {
        // The frame center is at the output frame `begin + size / 2 - size`.
        let center = begin as f64 - (size / 2) as f64;
        let start = (map.input_at(center) - (size / 2) as f64).round() as i64;

        // The phase advance of the sum over one hop of input at this position.
        spectrum(&mono, start - hop as i64, &mut re, &mut im);
        for b in 0..bins {
            previous_phase[b] = im[b].atan2(re[b]);
        }
        spectrum(&mono, start, &mut re, &mut im);
        let advance: Vec<f32> = (0..bins)
            .map(|b| {
                let deviation = wrap(im[b].atan2(re[b]) - previous_phase[b] - expected[b]);
                expected[b] + deviation
            })
            .collect();

        let magnitudes: Vec<f32> = (0..bins).map(|b| re[b].hypot(im[b])).collect();
        let peaks = peak_of_bins(&magnitudes);

        for (c, signal) in channels.iter().enumerate() {
            spectrum(signal, start, &mut re, &mut im);
            let analysis: Vec<f32> = (0..bins).map(|b| im[b].atan2(re[b])).collect();
            let peak_phase: Vec<f32> = (0..bins)
                .map(|b| {
                    if first {
                        analysis[b]
                    } else {
                        phases[c][b] + advance[b]
                    }
                })
                .collect();
            for b in 0..bins {
                let magnitude = re[b].hypot(im[b]);
                // Identity phase locking: a bin keeps its phase distance to the
                // peak of its region, so the partials stay clean.
                let p = peaks[b];
                let phase = peak_phase[p] + analysis[b] - analysis[p];
                phases[c][b] = phase;
                re[b] = magnitude * phase.cos();
                im[b] = magnitude * phase.sin();
            }
            for b in 1..size / 2 {
                re[size - b] = re[b];
                im[size - b] = -im[b];
            }
            fft.inverse(&mut re, &mut im);
            for n in 0..size {
                out[c][begin + n] += re[n] * window[n];
            }
        }
        first = false;
    }
    // Squared Hann windows at a quarter hop add up to 1.5.
    out.into_iter()
        .map(|channel| {
            channel[size..size + frames]
                .iter()
                .map(|s| s / 1.5)
                .collect()
        })
        .collect()
}

/// Give for each bin the bin of the magnitude peak of its region.
///
/// A peak is a bin that is larger than the two bins on each side. A region
/// ends at the lowest bin between two peaks.
fn peak_of_bins(magnitudes: &[f32]) -> Vec<usize> {
    let n = magnitudes.len();
    let peaks: Vec<usize> = (0..n)
        .filter(|&b| {
            let lo = b.saturating_sub(2);
            let hi = (b + 2).min(n - 1);
            (lo..=hi).all(|o| o == b || magnitudes[o] < magnitudes[b])
        })
        .collect();
    if peaks.is_empty() {
        return (0..n).collect();
    }
    let mut owner = vec![0; n];
    let mut region_start = 0;
    for (index, &peak) in peaks.iter().enumerate() {
        let region_end = match peaks.get(index + 1) {
            Some(&next) => {
                // The lowest bin between the two peaks starts the next region.
                (peak..next)
                    .min_by(|&a, &b| magnitudes[a].total_cmp(&magnitudes[b]))
                    .unwrap_or(next)
            }
            None => n,
        };
        owner[region_start..region_end].fill(peak);
        region_start = region_end;
    }
    owner
}

/// Wrap a phase into `-pi..pi`.
fn wrap(phase: f32) -> f32 {
    phase - 2.0 * PI * ((phase + PI) / (2.0 * PI)).floor()
}

#[cfg(test)]
mod tests {
    use std::f64::consts::TAU;

    use super::*;

    const RATE: u32 = 16_000;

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

    fn middle_peak(samples: &[f32]) -> f32 {
        samples[samples.len() / 4..samples.len() * 3 / 4]
            .iter()
            .fold(0.0_f32, |m, s| m.max(s.abs()))
    }

    fn render_factor(
        buffer: &AudioBuffer,
        factor: f64,
        mode: WarpMode,
        transpose: f32,
    ) -> AudioBuffer {
        let frames = (buffer.frames() as f64 * factor).round() as usize;
        render(
            buffer,
            &TimeMap::linear(factor),
            frames,
            mode,
            transpose,
            &[],
        )
    }

    #[test]
    fn all_modes_give_the_requested_length() {
        let buffer = AudioBuffer::new(RATE, vec![sine(200.0, 16_000)]);
        for mode in WarpMode::ALL {
            for factor in [0.5, 1.25, 2.0] {
                let out = render_factor(&buffer, factor, mode, 0.0);
                assert_eq!(
                    out.frames(),
                    (16_000.0 * factor) as usize,
                    "{mode:?} {factor}"
                );
            }
        }
    }

    #[test]
    fn stretch_modes_keep_pitch_and_level() {
        let buffer = AudioBuffer::new(RATE, vec![sine(200.0, 32_000)]);
        for mode in [WarpMode::Tones, WarpMode::Texture, WarpMode::Complex] {
            for factor in [0.75, 1.5] {
                let out = render_factor(&buffer, factor, mode, 0.0);
                let samples = out.channel(0).unwrap();
                let hz = frequency(samples);
                assert!((hz - 200.0).abs() < 4.0, "{mode:?} {factor}: {hz} Hz");
                let peak = middle_peak(samples);
                assert!((peak - 0.5).abs() < 0.1, "{mode:?} {factor}: peak {peak}");
            }
        }
    }

    #[test]
    fn repitch_changes_pitch_with_speed() {
        let buffer = AudioBuffer::new(RATE, vec![sine(200.0, 16_000)]);
        let out = render_factor(&buffer, 2.0, WarpMode::RePitch, 7.0);
        let hz = frequency(out.channel(0).unwrap());
        assert!((hz - 100.0).abs() < 2.0, "{hz} Hz");
    }

    #[test]
    fn transpose_changes_pitch_and_keeps_length() {
        let buffer = AudioBuffer::new(RATE, vec![sine(200.0, 32_000)]);
        for mode in [WarpMode::Tones, WarpMode::Complex] {
            let out = render_factor(&buffer, 1.0, mode, 12.0);
            assert_eq!(out.frames(), 32_000);
            let hz = frequency(out.channel(0).unwrap());
            assert!((hz - 400.0).abs() < 8.0, "{mode:?}: {hz} Hz");
        }
    }

    #[test]
    fn beats_puts_each_transient_at_its_mapped_place() {
        let mut input = vec![0.0_f32; 12_000];
        for &at in &[0, 4_000, 8_000] {
            for n in 0..100 {
                input[at + n] = 1.0 - n as f32 / 100.0;
            }
        }
        let buffer = AudioBuffer::new(RATE, vec![input]);
        let out = render(
            &buffer,
            &TimeMap::linear(1.5),
            18_000,
            WarpMode::Beats,
            0.0,
            &[4_000, 8_000],
        );
        let samples = out.channel(0).unwrap();
        for &at in &[0, 6_000, 12_000] {
            assert_eq!(samples[at], 1.0, "{at}");
            assert!(samples[at + 50] > 0.4, "{at}");
        }
        // Between the hits there is silence: the parts play at their original speed.
        assert_eq!(samples[3_000], 0.0);
        assert_eq!(samples[9_000], 0.0);
    }

    #[test]
    fn markers_map_parts_with_own_speeds() {
        // The first 8000 input frames become 4000 output frames, the next 8000 become 16000.
        let map = TimeMap::new(vec![(0.0, 0.0), (4_000.0, 8_000.0)], 0.5);
        assert_eq!(map.input_at(2_000.0), 4_000.0);
        assert_eq!(map.input_at(12_000.0), 12_000.0);
        assert_eq!(map.output_at(12_000.0), 12_000.0);
        let buffer = AudioBuffer::new(RATE, vec![sine(200.0, 16_000)]);
        let out = render(&buffer, &map, 20_000, WarpMode::RePitch, 0.0, &[]);
        let samples = out.channel(0).unwrap();
        assert!((frequency(&samples[..4_000]) - 400.0).abs() < 10.0);
        assert!((frequency(&samples[4_000..]) - 100.0).abs() < 5.0);
    }

    #[test]
    fn channels_keep_their_signals() {
        let left = sine(200.0, 16_000);
        let right: Vec<f32> = left.iter().map(|s| -s).collect();
        let buffer = AudioBuffer::new(RATE, vec![left, right]);
        for mode in WarpMode::ALL {
            let out = render_factor(&buffer, 1.3, mode, 0.0);
            let (l, r) = (out.channel(0).unwrap(), out.channel(1).unwrap());
            assert!(
                l.iter().zip(r).all(|(a, b)| (a + b).abs() < 1e-4),
                "{mode:?}"
            );
        }
    }

    #[test]
    fn stretch_with_factor_one_or_bad_factor_gives_a_copy() {
        let buffer = AudioBuffer::new(RATE, vec![sine(200.0, 1_000)]);
        assert_eq!(stretch(&buffer, 1.0), buffer);
        assert_eq!(stretch(&buffer, 0.0), buffer);
        assert_eq!(stretch(&buffer, f64::NAN), buffer);
        let empty = AudioBuffer::new(RATE, vec![Vec::new()]);
        assert_eq!(stretch(&empty, 2.0).frames(), 0);
    }
}
