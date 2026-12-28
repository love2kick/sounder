//! The description of a sound in numbers and words.

use sounder_core::buffer::AudioBuffer;
use sounder_dsp::fft::{Fft, hann};
use sounder_dsp::param::{note_frequency, note_name};

use super::heard::pitch_at;
use super::masking::r1;
use super::mono;
use crate::mcp::analysis;

/// The sound of one preset preview in numbers and words.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Descriptors {
    /// The loudness in LUFS.
    pub loudness_lufs: f64,
    /// The peak in dBFS.
    pub peak_dbfs: f64,
    /// The spectral centroid in Hz while the note sounds.
    pub centroid_hz: f64,
    /// The spectral flatness from 0 (pure tone) to 1 (white noise).
    pub flatness: f64,
    /// The time from the note start to half the peak level (-6 dB), in ms.
    pub attack_ms: f64,
    /// The level at the note end against the peak, in dB (0: it holds).
    pub sustain_db: f64,
    /// The time from the note end to 40 dB under the peak, in ms.
    pub tail_ms: f64,
    /// The pitch that sounds, or `None` for noise.
    pub pitch: Option<String>,
    /// The difference to the played note in cents, or `None`.
    pub pitch_cents: Option<f64>,
    /// The pitch movement in the note in cents (0: stable).
    pub pitch_movement_cents: Option<f64>,
    /// The side energy in percent of all energy: 0 is mono.
    pub width_percent: f64,
    /// The sound in a few words.
    pub words: String,
}

/// Measure the sound of a preview: one note of `note_seconds` from the start of `buffer`.
pub fn describe(buffer: &AudioBuffer, played: u8, note_seconds: f64) -> Option<Descriptors> {
    let rate = f64::from(buffer.sample_rate());
    let signal = mono(buffer);
    let a = analysis::analyze(buffer);
    if a.peak_dbfs < -80.0 {
        return None;
    }
    // The RMS envelope in steps of 10 ms: the beats of detuned voices average out.
    const STEP: f64 = 0.01;
    let step = (rate * STEP) as usize;
    let envelope: Vec<f64> = signal
        .chunks(step.max(1))
        .map(|c| {
            (c.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>() / c.len() as f64).sqrt()
        })
        .collect();
    // The peak while the key is down: the tail of a reverb does not count.
    let held = ((note_seconds + 0.05) / STEP) as usize;
    let peak = envelope
        .iter()
        .take(held.max(1))
        .copied()
        .fold(0.0, f64::max)
        .max(1e-9);
    // Half the peak (-6 dB): a chorus or a reverb can lift the peak later.
    let peak_index = envelope.iter().position(|v| *v >= peak * 0.5).unwrap_or(0);
    let attack_ms = peak_index as f64 * STEP * 1_000.0;
    let note_end = ((note_seconds / STEP) as usize).min(envelope.len().saturating_sub(1));
    let at_end = envelope
        .get(note_end.saturating_sub(2))
        .copied()
        .unwrap_or(0.0);
    let sustain_db = r1(20.0 * (at_end.max(1e-9) / peak).log10()).max(-90.0);
    let tail_end = envelope
        .iter()
        .enumerate()
        .skip(note_end)
        .rfind(|(_, v)| **v > peak * 0.01)
        .map(|(i, _)| i)
        .unwrap_or(note_end);
    let tail_ms = (tail_end.saturating_sub(note_end)) as f64 * STEP * 1_000.0;
    // The spectrum while the note sounds.
    let sounding = &signal[..(((note_seconds + 0.3) * rate) as usize).min(signal.len())];
    let (centroid_hz, flatness) = spectrum_shape(sounding, rate);
    // The pitch.
    let from = (attack_ms / 1_000.0).max(0.02);
    let to = note_seconds.max(from + 0.1);
    let pitch_hz = pitch_at(&signal, rate, from, to);
    let expected = f64::from(note_frequency(f32::from(played)));
    let pitch_cents = pitch_hz.map(|hz| r1(1_200.0 * (hz / expected).log2()));
    let pitch = pitch_hz.map(|hz| {
        note_name(
            (69.0 + 12.0 * (hz / 440.0).log2())
                .round()
                .clamp(0.0, 127.0) as u8,
        )
    });
    let third = (to - from) / 3.0;
    let parts: Vec<f64> = (0..3)
        .filter_map(|k| {
            pitch_at(
                &signal,
                rate,
                from + third * f64::from(k),
                from + third * f64::from(k + 1),
            )
        })
        .collect();
    let pitch_movement_cents = (parts.len() == 3).then(|| {
        let high = parts.iter().copied().fold(f64::MIN, f64::max);
        let low = parts.iter().copied().fold(f64::MAX, f64::min);
        r1(1_200.0 * (high / low).log2())
    });
    let width_percent = side_percent(buffer);
    let mut d = Descriptors {
        loudness_lufs: a.loudness_lufs,
        peak_dbfs: a.peak_dbfs,
        centroid_hz: centroid_hz.round(),
        flatness: (flatness * 100.0).round() / 100.0,
        attack_ms,
        sustain_db,
        tail_ms,
        pitch,
        pitch_cents,
        pitch_movement_cents,
        width_percent,
        words: String::new(),
    };
    d.words = words(&d);
    Some(d)
}

/// Give the spectral centroid (of the magnitudes) and the flatness of a signal.
pub(in crate::mcp) fn spectrum_shape(signal: &[f32], rate: f64) -> (f64, f64) {
    const SIZE: usize = 4_096;
    let fft = Fft::new(SIZE);
    let window = hann(SIZE);
    let mut power = vec![0.0_f64; SIZE / 2];
    let mut magnitude = vec![0.0_f64; SIZE / 2];
    let (mut re, mut im) = (vec![0.0; SIZE], vec![0.0; SIZE]);
    let mut start = 0;
    loop {
        for i in 0..SIZE {
            re[i] = signal.get(start + i).copied().unwrap_or(0.0) * window[i];
            im[i] = 0.0;
        }
        fft.forward(&mut re, &mut im);
        for (k, p) in power.iter_mut().enumerate() {
            *p += f64::from(re[k] * re[k] + im[k] * im[k]);
            magnitude[k] += f64::from(re[k] * re[k] + im[k] * im[k]).sqrt();
        }
        start += SIZE / 2;
        if start + SIZE > signal.len() {
            break;
        }
    }
    let bin_hz = rate / SIZE as f64;
    let (low, high) = (
        (40.0 / bin_hz) as usize,
        ((12_000.0 / bin_hz) as usize).min(SIZE / 2),
    );
    let total_magnitude: f64 = magnitude[low..high].iter().sum();
    if total_magnitude <= 0.0 {
        return (0.0, 0.0);
    }
    // The centroid of the magnitudes: the usual measure of brightness.
    let centroid = magnitude[low..high]
        .iter()
        .enumerate()
        .map(|(k, m)| (k + low) as f64 * bin_hz * m)
        .sum::<f64>()
        / total_magnitude;
    // The flatness only over the bins with sound (at most 60 dB under the
    // loudest bin): a filtered noise has silent bins that are not "tonal".
    let loudest = power[low..high].iter().copied().fold(0.0, f64::max);
    let sounding: Vec<f64> = power[low..high]
        .iter()
        .copied()
        .filter(|p| *p > loudest * 1e-6)
        .collect();
    let n = sounding.len().max(1) as f64;
    let mean = sounding.iter().sum::<f64>() / n;
    let geometric = (sounding.iter().map(|p| p.ln()).sum::<f64>() / n).exp();
    (centroid, (geometric / mean).clamp(0.0, 1.0))
}

/// Give the side energy of a stereo buffer in percent of all energy.
pub(in crate::mcp) fn side_percent(buffer: &AudioBuffer) -> f64 {
    let (Some(l), Some(r)) = (buffer.channel(0), buffer.channel(1)) else {
        return 0.0;
    };
    let (mut mid, mut side) = (0.0, 0.0);
    for (a, b) in l.iter().zip(r) {
        let (m, s) = (f64::from(a + b) / 2.0, f64::from(a - b) / 2.0);
        mid += m * m;
        side += s * s;
    }
    if mid + side <= 0.0 {
        0.0
    } else {
        (1_000.0 * side / (mid + side)).round() / 10.0
    }
}

/// Describe a sound in a few words from its numbers.
pub fn words(d: &Descriptors) -> String {
    let tone = match d.centroid_hz {
        c if c < 300.0 => "deep",
        c if c < 1_000.0 => "dark",
        c if c < 2_000.0 => "warm",
        c if c < 4_000.0 => "bright",
        _ => "very bright",
    };
    let body = match d.flatness {
        f if f < 0.08 => "tonal",
        f if f < 0.3 => "rich",
        _ => "noisy",
    };
    let attack = match d.attack_ms {
        a if a <= 15.0 => "a sharp attack",
        a if a <= 60.0 => "a quick attack",
        a if a <= 300.0 => "a soft attack",
        _ => "a slow fade-in",
    };
    let hold = match d.sustain_db {
        s if s > -6.0 => "holds while the key is down",
        s if s > -24.0 => "fades while the key is down",
        _ => "is short like a pluck or a hit",
    };
    let tail = match d.tail_ms {
        t if t < 100.0 => "almost no tail".to_owned(),
        t if t < 600.0 => format!("a short tail of {} ms", t.round()),
        t => format!("a long tail of {:.1} s", t / 1_000.0),
    };
    let stereo = match d.width_percent {
        w if w < 2.0 => "mono",
        w if w < 15.0 => "narrow stereo",
        _ => "wide stereo",
    };
    let moving = match d.pitch_movement_cents {
        Some(m) if m > 80.0 => ", the pitch moves",
        _ => "",
    };
    format!("A {tone}, {body} sound with {attack} that {hold}, {tail}, {stereo}{moving}.")
}
