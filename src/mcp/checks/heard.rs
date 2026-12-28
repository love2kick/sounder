//! The pitch that sounds against the pitch of the written note.

use sounder_dsp::analysis::detect_pitch;

use super::describe_sound::spectrum_shape;
use crate::mcp::harmony;

/// Give the pitch of a part of a signal from `from` to `to` seconds, or `None`.
pub(super) fn pitch_at(signal: &[f32], rate: f64, from: f64, to: f64) -> Option<f64> {
    let (a, b) = ((from * rate) as usize, (to * rate) as usize);
    let b = b.min(signal.len()).min(a + 8_192);
    if b <= a + 1_024 {
        return None;
    }
    detect_pitch(&signal[a..b], rate as f32).map(f64::from)
}

/// The spectral flatness from which a note counts as noise.
const NOISY: f64 = 0.3;

/// The harmonic fit (see [`harmony::harmonic_fit`]) from which a pitch
/// explains the sound.
const CLEAR_FIT: f64 = 0.5;

/// What a note sounds like.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Heard {
    /// The pitch in Hz.
    Pitch(f64),
    /// The detected pitch differs, but the harmonics of the written note
    /// explain the sound better: a formant or a strong overtone led the
    /// detector. The note sounds as written.
    Formant,
    /// No single clear pitch (a detuned stack of oscillators, noise), but
    /// the strongest pitch class is the written one. The octave is not known.
    Class,
    /// No single clear pitch: noise, or a detected pitch that does not
    /// explain the harmonics either (an interval of two oscillators, a
    /// formant, an inharmonic sound).
    Unclear,
}

/// The largest share of the strongest spectral peak that a peak of a
/// related detected pitch, which is no harmonic of the written note, can
/// have when the note sounds as written (see [`detector_slip`]).
const FOREIGN_PEAK: f64 = 0.3;

/// The time in seconds after the start of a note in which its release can
/// still sound under the next notes.
pub(super) const TAIL_SECONDS: f64 = 1.0;

/// Give what a note of `expected` Hz sounds like from `from` to `to`
/// seconds, or `None` without a pitch. `tails` has the pitches in Hz of the
/// notes before it that can still sound. The detector (YIN) gives the pitch.
/// The spectral peaks check it: a pitch that differs from the note must
/// explain the harmonics of the sound, else it is not a clear pitch.
pub(super) fn heard_at(
    spectra: &mut harmony::Spectra,
    signal: &[f32],
    rate: f64,
    (from, to): (f64, f64),
    (expected, tails): (f64, &[f64]),
) -> Option<Heard> {
    let (a, b) = ((from * rate) as usize, (to * rate) as usize);
    let b = b.min(signal.len()).min(a + 8_192);
    if b <= a + 1_024 {
        return None;
    }
    let part = &signal[a..b];
    let peaks = spectra.peaks(part, 0, rate);
    let written = harmony::harmonic_fit(&peaks, expected);
    if spectrum_shape(part, rate).1 >= NOISY && written < CLEAR_FIT {
        return Some(class_of(&peaks, expected));
    }
    // A detuned stack (a supersaw) has no single period: the pitch class
    // of the peaks still tells the note (D102).
    let Some(hz) = detect_pitch(part, rate as f32).map(f64::from) else {
        return (!peaks.is_empty()).then(|| class_of(&peaks, expected));
    };
    if (1_200.0 * (hz / expected).log2()).abs() < 60.0 {
        return Some(Heard::Pitch(hz));
    }
    let detected = harmony::harmonic_fit(&peaks, hz);
    if written >= CLEAR_FIT
        && (written >= detected + 0.1 || detector_slip(&peaks, hz, expected, tails))
    {
        Some(Heard::Formant)
    } else if detected < CLEAR_FIT {
        Some(class_of(&peaks, expected))
    } else {
        Some(Heard::Pitch(hz))
    }
}

/// Tell [`Heard::Class`] if the strongest pitch class of `peaks` is the one
/// of `expected` Hz, else [`Heard::Unclear`].
fn class_of(peaks: &[harmony::Peak], expected: f64) -> Heard {
    let classes = harmony::pitch_classes(peaks);
    let top = classes.iter().copied().fold(0.0, f64::max);
    let class = (69.0 + 12.0 * (expected / 440.0).log2()).round() as i64;
    if top > 0.0 && classes[class.rem_euclid(12) as usize] >= 0.9 * top {
        Heard::Class
    } else {
        Heard::Unclear
    }
}

/// Give `p` and `q` if `hz` is `p`/`q` times `expected` (within 40 cents)
/// with small whole numbers and `q` of 2 or more: then both are harmonics
/// of one lower pitch, and the detector can take one for the other.
fn small_ratio(hz: f64, expected: f64) -> Option<(u32, u32)> {
    (2..=8_u32).find_map(|q| {
        (1..=8_u32)
            .filter(|p| p % q != 0)
            .find(|&p| {
                (1_200.0 * (hz / expected * f64::from(q) / f64::from(p)).log2()).abs() < 40.0
            })
            .map(|p| (p, q))
    })
}

/// Tell if the detector took a related pitch (see [`small_ratio`]) for a
/// note that sounds as written (a formant sweep or the tail of the last
/// notes, D102). A sound that really plays at `hz` has strong peaks that are
/// harmonics of `hz` and not of the note or of the `tails` (the pitches of
/// the notes before it), for example its fundamental.
pub(super) fn detector_slip(
    peaks: &[harmony::Peak],
    hz: f64,
    expected: f64,
    tails: &[f64],
) -> bool {
    if small_ratio(hz, expected).is_none() {
        return false;
    }
    let harmonic = |f: f64, f0: f64| harmony::harmonic_fit(&[(f, 1.0)], f0) > 0.0;
    let loudest = peaks.iter().map(|p| p.1).fold(0.0, f64::max);
    let foreign = (peaks.iter())
        .filter(|(f, _)| {
            harmonic(*f, hz)
                && !harmonic(*f, expected)
                && !tails.iter().any(|tail| harmonic(*f, *tail))
        })
        .map(|p| p.1)
        .fold(0.0, f64::max);
    foreign < FOREIGN_PEAK * loudest
}

/// Tell if `hz` is a harmonic or a subharmonic (2 to 8 times) of `expected`
/// within 40 cents.
pub(super) fn harmonic_of(hz: f64, expected: f64) -> bool {
    let ratio = if hz > expected {
        hz / expected
    } else {
        expected / hz
    };
    let k = ratio.round();
    (2.0..=8.0).contains(&k) && (1_200.0 * (ratio / k).log2()).abs() < 40.0
}
