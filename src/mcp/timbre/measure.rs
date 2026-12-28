//! The numbers of a timbre: brightness, attack, noise, width, tone curve and spectral envelope.

use serde::Serialize;
use sounder_core::buffer::AudioBuffer;
use sounder_dsp::fft::{Fft, hann};
use sounder_dsp::onset;

use super::r1;
use crate::mcp::analysis;
use crate::mcp::checks::{mono, side_percent, spectrum_shape, tilt};
use crate::mcp::hearing::{self, BarClock};

/// The frame size and the step of the MFCC analysis.
const FRAME: usize = 2_048;

const HOP: usize = 1_024;

/// The mel bands of the MFCC from 40 Hz to 16 kHz.
const MEL_BANDS: usize = 40;

const MEL_HZ: (f64, f64) = (40.0, 16_000.0);

/// The range of the mel band levels in dB under the loudest band of a frame.
const MEL_RANGE_DB: f64 = 60.0;

/// The MFCC coefficients 1 to 12: coefficient 0 is the loudness.
const COEFFICIENTS: usize = 12;

/// A frame counts for the spectrum when it is at most this many dB under the loudest frame.
const BODY_DB: f64 = 30.0;

/// The step of the level envelope of the attack in seconds.
const ENVELOPE_STEP: f64 = 0.002;

/// The most notes that the attack measures.
const MAX_ATTACKS: usize = 300;

/// The timbre of one sound in numbers.
#[derive(Debug, Clone, Serialize)]
pub struct Timbre {
    /// The name of the sound: the track, the preset or the file.
    pub name: String,
    /// The spectral centroid (of the magnitudes) in Hz: the brightness.
    pub centroid_hz: f64,
    /// The median rise time of the notes from 10 % to 90 % of their peak
    /// in ms, or `None` without a note.
    pub attack_ms: Option<f64>,
    /// The spectral flatness from 0 (pure tone) to 1 (white noise).
    pub flatness: f64,
    /// The side energy in percent of all energy: 0 is mono.
    pub width_percent: f64,
    /// The main pitch, or `None`.
    pub pitch: Option<String>,
    /// The loudness in LUFS.
    pub loudness_lufs: f64,
    /// The mean MFCC 1 to 12 of the sounding frames.
    #[serde(skip)]
    pub(super) mfcc: Option<[f64; COEFFICIENTS]>,
    /// The main pitch in Hz.
    #[serde(skip)]
    pub(super) pitch_hz: Option<f64>,
    /// The third-octave tone curve without the loudness.
    #[serde(skip)]
    pub(super) tilt: Vec<(f64, f64)>,
}

/// Measure the timbre of `buffer`, or give `None` for silence (a peak under
/// -80 dBFS). `clock` is the bar grid of the buffer.
pub fn measure(name: &str, buffer: &AudioBuffer, clock: BarClock) -> Option<Timbre> {
    let rate = f64::from(buffer.sample_rate());
    let a = analysis::analyze(buffer);
    if a.peak_dbfs < -80.0 {
        return None;
    }
    let signal = mono(buffer);
    let (centroid, flatness) = spectrum_shape(&signal, rate);
    Some(Timbre {
        name: name.to_owned(),
        centroid_hz: centroid.round(),
        attack_ms: attack_ms(buffer, &signal),
        flatness: (flatness * 100.0).round() / 100.0,
        width_percent: side_percent(buffer),
        pitch: a.pitch_note,
        loudness_lufs: a.loudness_lufs,
        mfcc: mfcc(&signal, rate),
        pitch_hz: a.pitch_hz,
        tilt: tilt(&hearing::listen(buffer, clock)),
    })
}

impl Timbre {
    /// Give the MFCC distance to `other` (see [`mfcc_distance`]), or `None` if one is silent.
    pub fn distance(&self, other: &Timbre) -> Option<f64> {
        self.mfcc
            .zip(other.mfcc)
            .map(|(a, b)| r1(mfcc_distance(&a, &b)))
    }

    /// Give the brightness against `other` in percent: 0 is the same, -50
    /// is half the spectral centroid.
    pub fn brightness_percent(&self, other: &Timbre) -> f64 {
        (self.centroid_hz.max(1.0) / other.centroid_hz.max(1.0) * 100.0 - 100.0).round()
    }
}

/// Give the median rise time in ms of the notes of a sound: from 10 % to
/// 90 % of the peak of each note, in a level envelope of 2 ms steps. The
/// notes start at the transients and at the first sound. Notes more than
/// 30 dB under the loudest note do not count.
pub(super) fn attack_ms(buffer: &AudioBuffer, signal: &[f32]) -> Option<f64> {
    let rate = f64::from(buffer.sample_rate());
    let step = ((rate * ENVELOPE_STEP) as usize).max(1);
    let envelope: Vec<f64> = signal
        .chunks(step)
        .map(|c| {
            (c.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>() / c.len() as f64).sqrt()
        })
        .collect();
    let loudest = envelope.iter().copied().fold(0.0, f64::max);
    if loudest <= 1e-6 {
        return None;
    }
    let mut starts: Vec<usize> = onset::transients(buffer, 0.5)
        .into_iter()
        .map(|s| s as usize / step)
        .collect();
    // The transients never give the first frame: the first sound is a note too.
    if let Some(first) = envelope.iter().position(|v| *v > loudest * 0.1)
        && starts
            .first()
            .is_none_or(|s| s.abs_diff(first) * step > rate as usize / 20)
    {
        starts.insert(0, first);
    }
    let reach = (0.5 / ENVELOPE_STEP) as usize;
    let back = (0.03 / ENVELOPE_STEP) as usize;
    let mut rises: Vec<f64> = Vec::new();
    for (i, start) in starts.iter().enumerate().take(MAX_ATTACKS) {
        let from = start.saturating_sub(back);
        let to = starts
            .get(i + 1)
            .copied()
            .unwrap_or(usize::MAX)
            .min(start + reach)
            .min(envelope.len());
        let Some((peak_at, peak)) = envelope[from..to]
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .map(|(k, v)| (from + k, *v))
        else {
            continue;
        };
        if peak < loudest * 10f64.powf(-BODY_DB / 20.0) {
            continue;
        }
        let low = (from..peak_at)
            .rev()
            .find(|k| envelope[*k] < peak * 0.1)
            .map_or(from, |k| k + 1);
        let high = (low..=peak_at)
            .find(|k| envelope[*k] >= peak * 0.9)
            .unwrap_or(peak_at);
        rises.push((high - low) as f64 * ENVELOPE_STEP * 1_000.0);
    }
    if rises.is_empty() {
        return None;
    }
    rises.sort_by(f64::total_cmp);
    Some(rises[rises.len() / 2].round())
}

/// Give the mel scale of a frequency.
fn mel(hz: f64) -> f64 {
    2_595.0 * (1.0 + hz / 700.0).log10()
}

/// Give the mean MFCC 1 to 12 of the frames of a signal that sound (at
/// most 30 dB under the loudest frame), or `None` for silence. The bands
/// are in dB, so the coefficients are in dB too and their distance does
/// not depend on the loudness.
pub(super) fn mfcc(signal: &[f32], rate: f64) -> Option<[f64; COEFFICIENTS]> {
    let fft = Fft::new(FRAME);
    let window = hann(FRAME);
    let bin_hz = rate / FRAME as f64;
    let top = MEL_HZ.1.min(rate / 2.0);
    let (low, high) = (mel(MEL_HZ.0), mel(top));
    let edge = |k: usize| {
        let m = low + (high - low) * k as f64 / (MEL_BANDS + 1) as f64;
        700.0 * (10f64.powf(m / 2_595.0) - 1.0)
    };
    // The triangle of each band over the FFT bins.
    let bands: Vec<Vec<(usize, f64)>> = (0..MEL_BANDS)
        .map(|b| {
            let (left, center, right) = (edge(b), edge(b + 1), edge(b + 2));
            (1..FRAME / 2)
                .filter_map(|k| {
                    let hz = k as f64 * bin_hz;
                    let w = if hz <= left || hz >= right {
                        0.0
                    } else if hz <= center {
                        (hz - left) / (center - left)
                    } else {
                        (right - hz) / (right - center)
                    };
                    (w > 0.0).then_some((k, w))
                })
                .collect()
        })
        .collect();
    let rms: Vec<f64> = (0..signal.len().saturating_sub(FRAME) / HOP + 1)
        .map(|f| {
            let part = &signal[f * HOP..(f * HOP + FRAME).min(signal.len())];
            part.iter()
                .map(|x| f64::from(*x) * f64::from(*x))
                .sum::<f64>()
                / FRAME as f64
        })
        .collect();
    let loudest = rms.iter().copied().fold(0.0, f64::max);
    if loudest <= 1e-12 {
        return None;
    }
    let floor = loudest * 10f64.powf(-BODY_DB / 10.0);
    let (mut re, mut im) = (vec![0.0; FRAME], vec![0.0; FRAME]);
    let mut sum = [0.0; COEFFICIENTS];
    let mut frames = 0;
    for (f, _) in rms.iter().enumerate().filter(|(_, r)| **r >= floor) {
        for i in 0..FRAME {
            re[i] = signal.get(f * HOP + i).copied().unwrap_or(0.0) * window[i];
            im[i] = 0.0;
        }
        fft.forward(&mut re, &mut im);
        let levels: Vec<f64> = bands
            .iter()
            .map(|band| {
                let power: f64 = band
                    .iter()
                    .map(|(k, w)| f64::from(re[*k] * re[*k] + im[*k] * im[*k]) * w)
                    .sum();
                10.0 * (power + 1e-10).log10()
            })
            .collect();
        // Bands more than 60 dB under the loudest band count at that floor:
        // the empty bands of a dark sound do not set its envelope.
        let floor = levels.iter().copied().fold(f64::MIN, f64::max) - MEL_RANGE_DB;
        let levels: Vec<f64> = levels.into_iter().map(|l| l.max(floor)).collect();
        let n = MEL_BANDS as f64;
        for (c, value) in sum.iter_mut().enumerate() {
            let order = (c + 1) as f64;
            *value += (2.0 / n).sqrt()
                * levels
                    .iter()
                    .enumerate()
                    .map(|(b, l)| l * (std::f64::consts::PI * order * (b as f64 + 0.5) / n).cos())
                    .sum::<f64>();
        }
        frames += 1;
    }
    (frames > 0).then(|| sum.map(|s| s / f64::from(frames)))
}

/// Give the distance of two MFCC sets: the RMS of the differences of the
/// coefficients, in dB.
pub(super) fn mfcc_distance(a: &[f64; COEFFICIENTS], b: &[f64; COEFFICIENTS]) -> f64 {
    (a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum::<f64>() / COEFFICIENTS as f64).sqrt()
}
