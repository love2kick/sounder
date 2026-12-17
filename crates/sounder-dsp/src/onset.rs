//! Offline analysis of audio: transients, tempo and drum hits.
//!
//! - The onset strength is the spectral flux of the sum of the channels: the
//!   sum of the increases of the log magnitude of all frequencies from one
//!   analysis frame to the next (frames of 1024 points, a hop of about 5 ms).
//! - A transient is a peak of the onset strength over a moving threshold
//!   (the median around it plus a part of the mean), at least 50 ms after the
//!   previous transient. A search in blocks of 1 ms puts it at the start of
//!   the rise of the level.
//! - The tempo is the beat period with the highest autocorrelation, from 60
//!   to 200 BPM, weighted to prefer tempos near 120 BPM. The correlation of a
//!   period is the mean of the period, two and four periods. Two signals give
//!   an estimate each: a train of equal pulses at the transients, and the
//!   onset strength. A loop of 1, 2, 4, 8 or 16 bars of 4/4 gets the exact
//!   tempo of its length if that beat period correlates almost as well. See
//!   [`tempo`] for the choice between the two estimates.
//! - A drum hit is a transient with the kind from the energy in three
//!   frequency bands in the 50 ms after it: low (kick), high (hi-hat) or else
//!   a snare.
//!
//! The functions allocate: call them from a worker thread or the UI thread,
//! never from the audio thread.

use sounder_core::buffer::AudioBuffer;

use crate::fft::{Fft, hann};

/// The frame size of the onset strength.
const SIZE: usize = 1024;

/// The shortest distance between two transients in seconds.
const MIN_DISTANCE_SECONDS: f64 = 0.05;

/// The lowest and the highest tempo of [`tempo`] in BPM.
const TEMPO_RANGE: (f64, f64) = (60.0, 200.0);

/// The analysis length of a drum hit in seconds.
const HIT_SECONDS: f64 = 0.05;

/// The kind of a drum hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DrumKind {
    /// Most energy below 150 Hz.
    Kick,
    /// Energy in the middle, or spread over all bands.
    Snare,
    /// Most energy above 5 kHz.
    HiHat,
}

impl DrumKind {
    /// The General MIDI drum note of the kind.
    pub fn note(self) -> u8 {
        match self {
            Self::Kick => 36,
            Self::Snare => 38,
            Self::HiHat => 42,
        }
    }
}

/// A drum hit in a sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrumHit {
    /// The frame of the hit.
    pub frame: u64,
    /// The kind of the hit.
    pub kind: DrumKind,
    /// The MIDI velocity from the peak level, 1 to 127.
    pub velocity: u8,
}

/// The hop of the onset strength in frames for a sample rate: about 5 ms.
fn hop(rate: u32) -> usize {
    ((rate as usize) / 200).next_power_of_two().clamp(64, 512)
}

/// Give the sum of the channels divided by the channel count.
fn mono(buffer: &AudioBuffer) -> Vec<f32> {
    let channels: Vec<&[f32]> = (0..buffer.channel_count())
        .filter_map(|c| buffer.channel(c))
        .collect();
    if channels.is_empty() {
        return Vec::new();
    }
    (0..buffer.frames())
        .map(|i| channels.iter().map(|c| c[i]).sum::<f32>() / channels.len() as f32)
        .collect()
}

/// Give the onset strength of each hop. Value `k` is for the frame that starts at `k * hop`.
fn onset_strength(signal: &[f32], hop: usize) -> Vec<f32> {
    let fft = Fft::new(SIZE);
    let window = hann(SIZE);
    let mut previous = vec![0.0_f32; SIZE / 2];
    let mut re = vec![0.0_f32; SIZE];
    let mut im = vec![0.0_f32; SIZE];
    let hops = signal.len().div_ceil(hop);
    (0..hops)
        .map(|k| {
            for n in 0..SIZE {
                // The frame ends at the hop position, so a rise shows at once.
                let index = (k * hop + n).checked_sub(SIZE - hop);
                re[n] = index.and_then(|i| signal.get(i)).copied().unwrap_or(0.0) * window[n];
                im[n] = 0.0;
            }
            fft.forward(&mut re, &mut im);
            let mut flux = 0.0;
            for (b, last) in previous.iter_mut().enumerate() {
                // A log scale makes soft and loud hits count about the same.
                let magnitude = (1.0 + 100.0 * re[b].hypot(im[b])).ln();
                flux += (magnitude - *last).max(0.0);
                *last = magnitude;
            }
            flux
        })
        .collect()
}

/// Give the frames of the transients in `buffer`, in order. The first frame is not one.
///
/// `sensitivity` from 0 to 1 sets the threshold: 1 finds the most transients.
pub fn transients(buffer: &AudioBuffer, sensitivity: f32) -> Vec<u64> {
    let signal = mono(buffer);
    let rate = buffer.sample_rate();
    let hop = hop(rate);
    let strength = onset_strength(&signal, hop);
    if strength.is_empty() {
        return Vec::new();
    }
    let mean = strength.iter().sum::<f32>() / strength.len() as f32;
    let peak = signal.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    let weight = 1.5 - sensitivity.clamp(0.0, 1.0);
    let min_distance = (f64::from(rate) * MIN_DISTANCE_SECONDS) as u64;
    let mut found: Vec<u64> = Vec::new();
    for k in 1..strength.len().saturating_sub(1) {
        let value = strength[k];
        if value < strength[k - 1] || value < strength[k + 1] {
            continue;
        }
        let lo = k.saturating_sub(8);
        let hi = (k + 8).min(strength.len() - 1);
        let mut around: Vec<f32> = strength[lo..=hi].to_vec();
        around.sort_by(f32::total_cmp);
        let median = around[around.len() / 2];
        if value <= median + weight * mean || value <= f32::EPSILON {
            continue;
        }
        let frame = rise_start(&signal, k * hop, hop, rate);
        if frame == 0 || !is_rise(&signal, frame as usize, rate, peak) {
            continue;
        }
        match found.last() {
            Some(&last) if frame < last + min_distance => {}
            _ => found.push(frame),
        }
    }
    found
}

/// Tell if the level in the 20 ms after `frame` is higher than in the 20 ms
/// before it by at least 5 % of `peak`. The end of a sound is not a transient.
fn is_rise(signal: &[f32], frame: usize, rate: u32, peak: f32) -> bool {
    let span = rate as usize / 50;
    let level = |range: std::ops::Range<usize>| {
        signal[range.start.min(signal.len())..range.end.min(signal.len())]
            .iter()
            .fold(0.0_f32, |m, s| m.max(s.abs()))
    };
    level(frame..frame + span) - level(frame.saturating_sub(span)..frame) > 0.05 * peak
}

/// Find the start of the level rise before the frame `end`, in blocks of about 1 ms.
fn rise_start(signal: &[f32], end: usize, hop: usize, rate: u32) -> u64 {
    let block = (rate as usize / 1000).max(8);
    let begin = end.saturating_sub(2 * hop);
    let end = end.min(signal.len());
    let level = |at: usize| {
        signal[at..(at + block).min(signal.len())]
            .iter()
            .fold(0.0_f32, |m, s| m.max(s.abs()))
    };
    let mut best = end;
    let mut best_jump = 0.0_f32;
    let mut previous = level(begin.saturating_sub(block));
    let mut at = begin;
    while at < end {
        let current = level(at);
        let jump = current - previous;
        if jump > best_jump {
            best_jump = jump;
            best = at;
        }
        previous = current;
        at += block;
    }
    // The first sample of the block that goes over a quarter of the new level.
    let target = level(best) * 0.25;
    let start = best.saturating_sub(block);
    (start..(best + block).min(signal.len()))
        .find(|&i| signal[i].abs() >= target && target > 0.0)
        .unwrap_or(best) as u64
}

/// Give the tempo of `buffer` in BPM, or `None` if it has no clear beat.
///
/// Two estimates run on the same lags: the pulse train of the transients
/// (all hits count the same) and the onset strength itself (loud and dense
/// hits count more). If both find a beat and they differ, the estimate with
/// the clearer beat (its correlation for the energy) wins.
pub fn tempo(buffer: &AudioBuffer) -> Option<f64> {
    tempo_estimate(buffer).map(|estimate| estimate.bpm)
}

/// Give the tempo estimate of `buffer` with its clarity, or `None` if it has
/// no beat at all. See [`tempo`].
pub fn tempo_estimate(buffer: &AudioBuffer) -> Option<Estimate> {
    let hop = hop(buffer.sample_rate());
    let signal = mono(buffer);
    let pulses = pulse_train(buffer, hop);
    let envelope = onset_strength(&signal, hop);
    let seconds = buffer.frames() as f64 / f64::from(buffer.sample_rate());
    let hops_per_second = f64::from(buffer.sample_rate()) / hop as f64;
    let a = estimate(&pulses, hops_per_second, seconds);
    let b = estimate(&envelope, hops_per_second, seconds);
    match (a, b) {
        (Some(a), Some(b)) => Some(choose(a, b)),
        (a, b) => a.or(b),
    }
}

/// Choose between two tempo estimates:
///
/// - If only one fits whole bars of the sample length, it wins: a loop is
///   usually cut on bar lines.
/// - An octave apart (one is about two times the other), the tempo nearer to
///   120 BPM wins: both methods see the same beat, and half or double tempo
///   is the usual error.
/// - Else the clearer beat wins.
fn choose(a: Estimate, b: Estimate) -> Estimate {
    if a.whole_bars != b.whole_bars {
        return if a.whole_bars { a } else { b };
    }
    let ratio = a.bpm.max(b.bpm) / a.bpm.min(b.bpm);
    if (ratio - 2.0).abs() < 0.08 {
        let distance = |bpm: f64| (bpm / 120.0).log2().abs();
        return if distance(b.bpm) < distance(a.bpm) {
            b
        } else {
            a
        };
    }
    if b.clarity > a.clarity { b } else { a }
}

/// A tempo estimate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Estimate {
    /// The tempo in BPM.
    pub bpm: f64,
    /// The weighted correlation of the beat period for the energy of the
    /// signal: higher is a clearer beat.
    pub clarity: f64,
    /// Tells if the sample is a whole number of 4/4 bars at `bpm`.
    pub whole_bars: bool,
}

/// Give a train of equal pulses at the transients of `buffer` (and at its
/// first frame), one value for each hop.
fn pulse_train(buffer: &AudioBuffer, hop: usize) -> Vec<f32> {
    let mut strength = vec![0.0_f32; buffer.frames().div_ceil(hop)];
    for frame in std::iter::once(0).chain(transients(buffer, 0.5)) {
        let k = frame as usize / hop;
        for (index, weight) in [(k.wrapping_sub(1), 0.5), (k, 1.0), (k + 1, 0.5)] {
            if let Some(value) = strength.get_mut(index) {
                *value += weight;
            }
        }
    }
    strength
}

/// Estimate the beat period of `strength` (one value for each hop, at
/// `hops_per_second`) by its autocorrelation. `seconds` is the length of the
/// sample: a loop of 1, 2, 4, 8 or 16 bars of 4/4 gets the exact tempo of its
/// length if that beat period correlates almost as well as the best one.
fn estimate(strength: &[f32], hops_per_second: f64, seconds: f64) -> Option<Estimate> {
    let lag_of = |bpm: f64| 60.0 / bpm * hops_per_second;
    // A short sample allows only shorter beat periods: half of its length at most.
    let (min_lag, max_lag) = (
        lag_of(TEMPO_RANGE.1).floor() as usize,
        (lag_of(TEMPO_RANGE.0).ceil() as usize).min(strength.len() / 2),
    );
    if max_lag < min_lag + 2 {
        return None;
    }
    let mean = strength.iter().sum::<f32>() / strength.len() as f32;
    let centered: Vec<f64> = strength.iter().map(|&v| f64::from(v - mean)).collect();
    let correlation = |lag: usize| -> f64 {
        let sum: f64 = centered
            .iter()
            .zip(&centered[lag..])
            .map(|(a, b)| a * b)
            .sum();
        sum / (centered.len() - lag) as f64
    };
    let values: Vec<f64> = (min_lag..=max_lag + 1).map(correlation).collect();
    let energy = correlation(0);
    if energy <= 0.0 {
        return None;
    }
    let weight = |bpm: f64| {
        // Prefer tempos near 120 BPM (a log-normal weight of one octave).
        let octaves = (bpm / 120.0).log2();
        (-0.5 * octaves * octaves).exp()
    };
    // A beat also repeats at two and four beats (half a bar and a bar of
    // 4/4): the mean correlation at these lags. It lowers a period of 3/4 or
    // 3/2 beats, which can correlate well alone.
    let metric = |lag: usize, value: f64| {
        let more: Vec<f64> = [2, 4]
            .into_iter()
            .map(|k| k * lag)
            .filter(|&l| l < centered.len() * 3 / 4)
            .map(correlation)
            .collect();
        (value + more.iter().sum::<f64>()) / (1 + more.len()) as f64
    };
    let free = (1..values.len() - 1)
        .filter(|&i| values[i] >= values[i - 1] && values[i] >= values[i + 1])
        .map(|i| {
            let lag = min_lag + i;
            (
                i,
                metric(lag, values[i]) * weight(60.0 * hops_per_second / lag as f64),
            )
        })
        .max_by(|a, b| a.1.total_cmp(&b.1));

    let score_of = |bpm: f64| {
        let lag = lag_of(bpm) - min_lag as f64;
        let i = lag.floor();
        if i < 0.0 || i as usize + 1 >= values.len() {
            return f64::MIN;
        }
        let t = lag - i;
        let value = values[i as usize] * (1.0 - t) + values[i as usize + 1] * t;
        value * weight(bpm)
    };
    let candidates: Vec<(f64, f64)> = [1.0, 2.0, 4.0, 8.0, 16.0]
        .into_iter()
        .map(|bars| bars * 4.0 * 60.0 / seconds)
        .filter(|bpm| (TEMPO_RANGE.0..=TEMPO_RANGE.1).contains(bpm))
        .map(|bpm| (bpm, score_of(bpm)))
        .collect();
    // Of loop tempos with almost the best score, the one nearer to 120 BPM
    // wins: 4 s is 1 bar at 60 BPM or 2 bars at 120 BPM, and the weight
    // alone does not split a near tie.
    let top = candidates.iter().map(|c| c.1).fold(f64::MIN, f64::max);
    let looped = candidates
        .into_iter()
        .filter(|c| c.1 >= 0.9 * top)
        .min_by(|a, b| {
            let distance = |bpm: f64| (bpm / 120.0).log2().abs();
            distance(a.0).total_cmp(&distance(b.0))
        });
    let score = free.map_or(0.0, |(_, score)| score);
    if let Some((bpm, loop_score)) = looped
        && loop_score > 0.0
        && loop_score >= 0.5 * score
    {
        return Some(Estimate {
            bpm,
            clarity: loop_score / energy,
            whole_bars: true,
        });
    }
    let (best, score) = free?;
    if score <= 0.1 * energy {
        return None;
    }

    // A parabola through the peak and its neighbours gives a lag between hops.
    let (a, b, c) = (values[best - 1], values[best], values[best + 1]);
    let shift = 0.5 * (a - c) / (a - 2.0 * b + c);
    let lag = (min_lag + best) as f64 + if shift.is_finite() { shift } else { 0.0 };
    Some(Estimate {
        bpm: 60.0 * hops_per_second / lag,
        clarity: score / energy,
        whole_bars: false,
    })
}

/// Give the drum hits of `buffer`: its transients (and the first frame if it
/// starts with a hit) with a kind and a velocity.
pub fn drum_hits(buffer: &AudioBuffer) -> Vec<DrumHit> {
    let signal = mono(buffer);
    let rate = buffer.sample_rate();
    let length = ((f64::from(rate) * HIT_SECONDS) as usize).next_power_of_two();
    let fft = Fft::new(length);
    let window = hann(length);
    let band = f64::from(rate) / length as f64;
    let mut starts = transients(buffer, 0.5);
    let opening = signal
        .iter()
        .take(rate as usize / 100)
        .fold(0.0_f32, |m, s| m.max(s.abs()));
    if opening > 0.05 {
        let near = (f64::from(rate) * MIN_DISTANCE_SECONDS) as u64;
        starts.retain(|&frame| frame >= near);
        starts.insert(0, 0);
    }
    starts
        .into_iter()
        .filter_map(|frame| {
            let at = frame as usize;
            let mut re: Vec<f32> = (0..length)
                .map(|n| signal.get(at + n).copied().unwrap_or(0.0) * window[n])
                .collect();
            let mut im = vec![0.0; length];
            fft.forward(&mut re, &mut im);
            let (mut low, mut mid, mut high) = (0.0_f64, 0.0_f64, 0.0_f64);
            for b in 1..length / 2 {
                let power = f64::from(re[b] * re[b] + im[b] * im[b]);
                let hz = b as f64 * band;
                if hz < 150.0 {
                    low += power;
                } else if hz < 5_000.0 {
                    mid += power;
                } else {
                    high += power;
                }
            }
            let total = low + mid + high;
            if total <= 0.0 {
                return None;
            }
            let kind = if low > 0.5 * total {
                DrumKind::Kick
            } else if high > 0.5 * total {
                DrumKind::HiHat
            } else {
                DrumKind::Snare
            };
            let peak = signal[at..(at + length).min(signal.len())]
                .iter()
                .fold(0.0_f32, |m, s| m.max(s.abs()));
            let velocity = (peak.sqrt() * 127.0).round().clamp(1.0, 127.0) as u8;
            Some(DrumHit {
                frame,
                kind,
                velocity,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;

    const RATE: u32 = 44_100;

    /// Give a hit of `kind` with the length `frames`.
    fn hit(kind: DrumKind, frames: usize) -> Vec<f32> {
        let mut seed: u32 = 12_345;
        let mut noise = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed as f32 / u32::MAX as f32) * 2.0 - 1.0
        };
        let mut last = 0.0;
        (0..frames)
            .map(|n| {
                let t = n as f32 / RATE as f32;
                match kind {
                    DrumKind::Kick => (TAU * 55.0 * t).sin() * (-t * 20.0).exp() * 0.9,
                    DrumKind::Snare => {
                        ((TAU * 200.0 * t).sin() * 0.4 + noise() * 0.4) * (-t * 25.0).exp()
                    }
                    DrumKind::HiHat => {
                        // A first difference makes the noise bright.
                        let value = noise();
                        let bright = value - last;
                        last = value;
                        bright * 0.3 * (-t * 60.0).exp()
                    }
                }
            })
            .collect()
    }

    fn pattern(hits: &[(usize, DrumKind)], frames: usize) -> AudioBuffer {
        let mut signal = vec![0.0_f32; frames];
        for &(at, kind) in hits {
            for (n, value) in hit(kind, 8_000).into_iter().enumerate() {
                if let Some(s) = signal.get_mut(at + n) {
                    *s += value;
                }
            }
        }
        AudioBuffer::new(RATE, vec![signal])
    }

    fn click_track(bpm: f64, beats: usize) -> AudioBuffer {
        let period = 60.0 / bpm * f64::from(RATE);
        let frames = (period * beats as f64).round() as usize;
        let hits: Vec<(usize, DrumKind)> = (0..beats)
            .map(|b| {
                let kind = if b % 2 == 0 {
                    DrumKind::Kick
                } else {
                    DrumKind::Snare
                };
                ((b as f64 * period).round() as usize, kind)
            })
            .collect();
        pattern(&hits, frames)
    }

    #[test]
    fn transients_are_found_near_the_hits() {
        let at = [11_025, 33_075, 55_125, 66_150];
        let hits: Vec<(usize, DrumKind)> = at.iter().map(|&a| (a, DrumKind::Snare)).collect();
        let found = transients(&pattern(&hits, 88_200), 0.5);
        assert_eq!(found.len(), at.len(), "{found:?}");
        for (f, a) in found.iter().zip(at) {
            let error = (*f as f64 - a as f64).abs() / f64::from(RATE);
            assert!(error < 0.003, "{f} against {a}");
        }
    }

    #[test]
    fn silence_has_no_transients_and_no_tempo() {
        let silence = AudioBuffer::new(RATE, vec![vec![0.0; 88_200]]);
        assert!(transients(&silence, 1.0).is_empty());
        assert_eq!(tempo(&silence), None);
    }

    #[test]
    fn tempo_of_click_tracks() {
        for bpm in [96.0, 120.0, 128.0, 140.0] {
            let found = tempo(&click_track(bpm, 16)).unwrap();
            assert!((found - bpm).abs() < 0.5, "{bpm}: {found}");
        }
    }

    #[test]
    fn whole_bars_give_the_exact_tempo() {
        let found = tempo(&click_track(128.0, 8)).unwrap();
        assert!((found - 128.0).abs() < 1e-6, "{found}");
    }

    #[test]
    fn drum_hits_have_kinds() {
        let hits = [
            (0, DrumKind::Kick),
            (11_025, DrumKind::HiHat),
            (22_050, DrumKind::Snare),
            (33_075, DrumKind::HiHat),
            (44_100, DrumKind::Kick),
        ];
        let found = drum_hits(&pattern(&hits, 66_150));
        let kinds: Vec<DrumKind> = found.iter().map(|h| h.kind).collect();
        let expected: Vec<DrumKind> = hits.iter().map(|h| h.1).collect();
        assert_eq!(kinds, expected, "{found:?}");
        assert!(found.iter().all(|h| h.velocity > 20));
        assert_eq!(DrumKind::Kick.note(), 36);
    }
}
