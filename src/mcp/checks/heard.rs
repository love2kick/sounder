//! The pitch that sounds against the pitch of the written note.

use serde_json::{Value, json};
use sounder_core::buffer::AudioBuffer;
use sounder_dsp::analysis::detect_pitch;
use sounder_dsp::onset;
use sounder_dsp::param::{note_frequency, note_name};
use sounder_model::Note;

use super::describe_sound::spectrum_shape;
use super::level_at;
use super::masking::r1;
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
enum Heard {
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
const TAIL_SECONDS: f64 = 1.0;

/// Give what a note of `expected` Hz sounds like from `from` to `to`
/// seconds, or `None` without a pitch. `tails` has the pitches in Hz of the
/// notes before it that can still sound. The detector (YIN) gives the pitch.
/// The spectral peaks check it: a pitch that differs from the note must
/// explain the harmonics of the sound, else it is not a clear pitch.
fn heard_at(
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
fn harmonic_of(hz: f64, expected: f64) -> bool {
    let ratio = if hz > expected {
        hz / expected
    } else {
        expected / hz
    };
    let k = ratio.round();
    (2.0..=8.0).contains(&k) && (1_200.0 * (ratio / k).log2()).abs() < 40.0
}

/// Compare the notes that a track plays with the sound of its render:
/// octave errors, notes off pitch, pitch that moves in a note, releases that
/// fill the rest before the next note, and drum notes without a hit.
pub fn compare_notes(
    notes: &[Note],
    drums: bool,
    signal: &[f32],
    rate: f64,
    seconds: &dyn Fn(f64) -> f64,
    place: &dyn Fn(f64) -> String,
) -> Value {
    let mut notes: Vec<Note> = notes.to_vec();
    notes.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut findings = Vec::new();
    let mut add = |kind: &str, at: String, text: String| {
        if findings.len() < 30 {
            findings.push(json!({ "kind": kind, "at": at, "text": text }));
        }
    };
    if drums {
        let buffer = AudioBuffer::new(rate as u32, vec![signal.to_vec()]);
        let hits: Vec<f64> = onset::transients(&buffer, 0.5)
            .into_iter()
            .map(|s| s as f64 / rate)
            .collect();
        let mut silent = 0;
        for n in &notes {
            let t = seconds(n.start);
            if !hits.iter().any(|h| (h - t).abs() < 0.04)
                && level_at(signal, rate, t, t + 0.08) < -50.0
            {
                silent += 1;
                add(
                    "silent",
                    place(n.start),
                    format!("Pad {} gives no sound.", n.pitch),
                );
            }
        }
        return json!({
            "drums": true,
            "notes": notes.len(),
            "hits_found": hits.len(),
            "summary": if silent == 0 {
                format!("Each of the {} drum notes gives a hit.", notes.len())
            } else {
                format!("{silent} of {} drum notes give no sound: the pad has no sample or is muted.", notes.len())
            },
            "findings": findings,
        });
    }
    let (mut checked, mut octave_off, mut off, mut moving, mut covered) = (0, 0, 0, 0, 0);
    let (mut formant, mut class, mut unclear) = (0, 0, 0);
    let mut octaves = Vec::new();
    let mut spectra = harmony::Spectra::new();
    for (i, n) in notes.iter().enumerate() {
        let (start, end) = (seconds(n.start), seconds(n.start + n.length));
        // Only notes that sound alone: a chord has no single pitch.
        let alone = !notes
            .iter()
            .enumerate()
            .any(|(j, m)| j != i && m.start < n.start + n.length && m.start + m.length > n.start);
        let next = notes[i + 1..]
            .iter()
            .find(|m| m.start >= n.start + n.length);
        if alone && end - start >= 0.06 && checked < 300 {
            let (from, to) = (start + 0.02, end.min(start + 0.4));
            let expected = f64::from(note_frequency(f32::from(n.pitch)));
            // The releases of the notes of the last second can still sound.
            let tails: Vec<f64> = (notes[..i].iter())
                .filter(|m| seconds(m.start) > start - TAIL_SECONDS)
                .map(|m| f64::from(note_frequency(f32::from(m.pitch))))
                .collect();
            let heard = heard_at(&mut spectra, signal, rate, (from, to), (expected, &tails));
            match heard {
                Some(Heard::Pitch(_)) => checked += 1,
                Some(Heard::Formant) => {
                    checked += 1;
                    formant += 1;
                }
                Some(Heard::Class) => {
                    checked += 1;
                    class += 1;
                }
                Some(Heard::Unclear) => unclear += 1,
                None => {}
            }
            if let Some(Heard::Pitch(hz)) = heard {
                let cents = 1_200.0 * (hz / expected).log2();
                let octave = (cents / 1_200.0).round();
                let rest = cents - 1_200.0 * octave;
                if octave != 0.0 && rest.abs() < 60.0 {
                    octave_off += 1;
                    octaves.push(octave as i32);
                    add(
                        "octave",
                        place(n.start),
                        format!(
                            "{} sounds as {} ({} octave{}).",
                            note_name(n.pitch),
                            note_name((i32::from(n.pitch) + 12 * octave as i32).clamp(0, 127) as u8),
                            if octave > 0.0 { "up" } else { "down" },
                            if octave.abs() > 1.0 { "s" } else { "" },
                        ),
                    );
                } else if rest.abs() >= 60.0 {
                    off += 1;
                    add(
                        "off pitch",
                        place(n.start),
                        format!(
                            "{} sounds {} cents {}.",
                            note_name(n.pitch),
                            r1(rest.abs()),
                            if rest > 0.0 { "high" } else { "low" }
                        ),
                    );
                }
                let third = (to - from) / 3.0;
                let parts: Vec<f64> = (0..3)
                    .filter_map(|k| {
                        let span = (from + third * f64::from(k), from + third * f64::from(k + 1));
                        match heard_at(&mut spectra, signal, rate, span, (expected, &tails))? {
                            // A jump to a harmonic is the detector, not a glide.
                            Heard::Pitch(hz) if harmonic_of(hz, expected) => Some(expected),
                            Heard::Pitch(hz) => Some(hz),
                            Heard::Formant | Heard::Class => Some(expected),
                            Heard::Unclear => None,
                        }
                    })
                    .collect();
                if parts.len() == 3 {
                    let high = parts.iter().copied().fold(f64::MIN, f64::max);
                    let low = parts.iter().copied().fold(f64::MAX, f64::min);
                    let spread = 1_200.0 * (high / low).log2();
                    if spread > 80.0 {
                        moving += 1;
                        add(
                            "pitch moves",
                            place(n.start),
                            format!(
                                "The pitch of {} moves {} cents in the note (a glide, a pitch envelope or vibrato).",
                                note_name(n.pitch),
                                r1(spread)
                            ),
                        );
                    }
                }
            }
        }
        if let Some(next) = next {
            let gap = seconds(next.start) - end;
            if gap >= 0.06 {
                let body = level_at(signal, rate, start, start + (end - start).min(0.1));
                let rest = level_at(signal, rate, end + gap * 0.4, end + gap * 0.8);
                if body > -60.0 && rest > body - 12.0 {
                    covered += 1;
                    let level = if rest > body {
                        format!("{} dB louder than the start of the note", r1(rest - body))
                    } else {
                        format!("only {} dB under the start of the note", r1(body - rest))
                    };
                    add(
                        "long release",
                        place(n.start + n.length),
                        format!(
                            "The sound of {} fills the rest before the next note ({level}): a long release, a reverb or a delay.",
                            note_name(n.pitch)
                        ),
                    );
                }
            }
        }
    }
    let mut summary = vec![format!("{checked} single notes checked for pitch.")];
    if octave_off > 0 {
        let up = octaves.iter().filter(|o| **o > 0).count();
        summary.push(format!(
            "{octave_off} notes sound in another octave ({} up, {} down): check the octave of the preset or the notes.",
            up,
            octaves.len() - up
        ));
    }
    if off > 0 {
        summary.push(format!("{off} notes are off pitch by more than 60 cents."));
    }
    if moving > 0 {
        summary.push(format!("{moving} notes have a pitch that moves."));
    }
    if covered > 0 {
        summary.push(format!(
            "{covered} releases fill the rest before the next note."
        ));
    }
    if formant > 0 {
        summary.push(format!(
            "{formant} notes have a formant or a strong overtone: the detected pitch differs, \
             but the harmonics fit the written note, so they count as written."
        ));
    }
    if class > 0 {
        summary.push(format!(
            "{class} notes have no single clear pitch (a detuned stack such as a supersaw, or \
             noise), but their strongest pitch class is the written one: they count as \
             written, and their octave is not checked."
        ));
    }
    if unclear > 0 {
        summary.push(format!(
            "{unclear} notes have no single clear pitch (noise, an interval of two oscillators, \
             a formant or an inharmonic sound): their pitch is not judged. music_check gives \
             the chords of the audio."
        ));
    }
    if summary.len() == 1 {
        summary.push("The notes sound as written.".to_owned());
    }
    json!({
        "drums": false,
        "notes": notes.len(),
        "checked": checked,
        "octave_errors": octave_off,
        "off_pitch": off,
        "moving_pitch": moving,
        "long_releases": covered,
        "formant_notes": formant,
        "pitch_class_notes": class,
        "unclear_notes": unclear,
        "summary": summary.join(" "),
        "findings": findings,
    })
}
