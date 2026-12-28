//! The comparison of the notes that a track plays with the sound of its render.

use serde_json::{Value, json};
use sounder_core::buffer::AudioBuffer;
use sounder_dsp::onset;
use sounder_dsp::param::{note_frequency, note_name};
use sounder_model::Note;

use super::heard::{Heard, TAIL_SECONDS, harmonic_of, heard_at};
use super::level_at;
use super::masking::r1;
use crate::mcp::harmony;

/// The most findings of an answer.
const MAX_FINDINGS: usize = 30;

/// The most notes whose pitch the check hears.
const MAX_CHECKED: usize = 300;

/// The shortest note, and the shortest rest after a note, in seconds that the check hears.
const SHORTEST: f64 = 0.06;

/// The render of a track, and the times and the places of its notes.
struct Played<'a> {
    signal: &'a [f32],
    rate: f64,
    /// Gives the seconds in the render for a tick.
    seconds: &'a dyn Fn(f64) -> f64,
    /// Gives `bar.beat` for a tick.
    place: &'a dyn Fn(f64) -> String,
}

/// What the check found, at most [`MAX_FINDINGS`].
#[derive(Default)]
struct Findings(Vec<Value>);

impl Findings {
    fn add(&mut self, kind: &str, at: String, text: String) {
        if self.0.len() < MAX_FINDINGS {
            self.0.push(json!({ "kind": kind, "at": at, "text": text }));
        }
    }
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
    let played = Played {
        signal,
        rate,
        seconds,
        place,
    };
    if drums {
        return drum_hits(&played, &notes);
    }
    let mut check = PitchCheck::new(&played);
    for i in 0..notes.len() {
        check.note(&notes, i);
        check.release(&notes, i);
    }
    json!({
        "drums": false,
        "notes": notes.len(),
        "checked": check.checked,
        "octave_errors": check.octaves.len(),
        "off_pitch": check.off,
        "moving_pitch": check.moving,
        "long_releases": check.covered,
        "formant_notes": check.formant,
        "pitch_class_notes": check.class,
        "unclear_notes": check.unclear,
        "summary": check.summary(),
        "findings": check.findings.0,
    })
}

/// Find the drum notes that give no hit.
fn drum_hits(played: &Played<'_>, notes: &[Note]) -> Value {
    let (signal, rate) = (played.signal, played.rate);
    let buffer = AudioBuffer::new(rate as u32, vec![signal.to_vec()]);
    let hits: Vec<f64> = onset::transients(&buffer, 0.5)
        .into_iter()
        .map(|s| s as f64 / rate)
        .collect();
    let mut findings = Findings::default();
    let mut silent = 0;
    for n in notes {
        let t = (played.seconds)(n.start);
        if !hits.iter().any(|h| (h - t).abs() < 0.04) && level_at(signal, rate, t, t + 0.08) < -50.0
        {
            silent += 1;
            findings.add(
                "silent",
                (played.place)(n.start),
                format!("Pad {} gives no sound.", n.pitch),
            );
        }
    }
    let count = notes.len();
    json!({
        "drums": true,
        "notes": count,
        "hits_found": hits.len(),
        "summary": if silent == 0 {
            format!("Each of the {count} drum notes gives a hit.")
        } else {
            format!("{silent} of {count} drum notes give no sound: the pad has no sample or is muted.")
        },
        "findings": findings.0,
    })
}

/// The check of the notes of a pitched part, and its counts.
struct PitchCheck<'a> {
    played: &'a Played<'a>,
    spectra: harmony::Spectra,
    findings: Findings,
    /// The notes whose pitch counts.
    checked: usize,
    /// The octave steps of the notes that sound in another octave.
    octaves: Vec<i32>,
    /// The notes off pitch.
    off: usize,
    /// The notes with a pitch that moves.
    moving: usize,
    /// The releases that fill the rest before the next note.
    covered: usize,
    /// The notes of [`Heard::Formant`].
    formant: usize,
    /// The notes of [`Heard::Class`].
    class: usize,
    /// The notes of [`Heard::Unclear`].
    unclear: usize,
}

impl<'a> PitchCheck<'a> {
    fn new(played: &'a Played<'a>) -> Self {
        Self {
            played,
            spectra: harmony::Spectra::new(),
            findings: Findings::default(),
            checked: 0,
            octaves: Vec::new(),
            off: 0,
            moving: 0,
            covered: 0,
            formant: 0,
            class: 0,
            unclear: 0,
        }
    }

    fn seconds(&self, tick: f64) -> f64 {
        (self.played.seconds)(tick)
    }

    fn hear(&mut self, span: (f64, f64), note: (f64, &[f64])) -> Option<Heard> {
        let Played { signal, rate, .. } = *self.played;
        heard_at(&mut self.spectra, signal, rate, span, note)
    }

    /// Check the pitch of note `i` of `notes` if it sounds alone.
    fn note(&mut self, notes: &[Note], i: usize) {
        let n = &notes[i];
        let (start, end) = (self.seconds(n.start), self.seconds(n.start + n.length));
        // Only notes that sound alone: a chord has no single pitch.
        let alone = !notes
            .iter()
            .enumerate()
            .any(|(j, m)| j != i && m.start < n.start + n.length && m.start + m.length > n.start);
        if !alone || end - start < SHORTEST || self.checked >= MAX_CHECKED {
            return;
        }
        let span = (start + 0.02, end.min(start + 0.4));
        let expected = f64::from(note_frequency(f32::from(n.pitch)));
        // The releases of the notes of the last second can still sound.
        let tails: Vec<f64> = (notes[..i].iter())
            .filter(|m| self.seconds(m.start) > start - TAIL_SECONDS)
            .map(|m| f64::from(note_frequency(f32::from(m.pitch))))
            .collect();
        match self.hear(span, (expected, &tails)) {
            Some(Heard::Pitch(hz)) => {
                self.checked += 1;
                self.pitch(n, hz, expected);
                self.glide(n, span, (expected, &tails));
            }
            Some(Heard::Formant) => {
                self.checked += 1;
                self.formant += 1;
            }
            Some(Heard::Class) => {
                self.checked += 1;
                self.class += 1;
            }
            Some(Heard::Unclear) => self.unclear += 1,
            None => {}
        }
    }

    /// Compare the pitch `hz` of a note with the written pitch `expected`.
    fn pitch(&mut self, n: &Note, hz: f64, expected: f64) {
        let cents = 1_200.0 * (hz / expected).log2();
        let octave = (cents / 1_200.0).round();
        let rest = cents - 1_200.0 * octave;
        let (at, name) = ((self.played.place)(n.start), note_name(n.pitch));
        if octave != 0.0 && rest.abs() < 60.0 {
            self.octaves.push(octave as i32);
            let sounds = (i32::from(n.pitch) + 12 * octave as i32).clamp(0, 127) as u8;
            let text = format!(
                "{name} sounds as {} ({} octave{}).",
                note_name(sounds),
                if octave > 0.0 { "up" } else { "down" },
                if octave.abs() > 1.0 { "s" } else { "" },
            );
            self.findings.add("octave", at, text);
        } else if rest.abs() >= 60.0 {
            self.off += 1;
            let way = if rest > 0.0 { "high" } else { "low" };
            let text = format!("{name} sounds {} cents {way}.", r1(rest.abs()));
            self.findings.add("off pitch", at, text);
        }
    }

    /// Find a pitch that moves: compare the three thirds of the note.
    fn glide(&mut self, n: &Note, (from, to): (f64, f64), note: (f64, &[f64])) {
        let expected = note.0;
        let third = (to - from) / 3.0;
        let parts: Vec<f64> = (0..3)
            .filter_map(|k| {
                let span = (from + third * f64::from(k), from + third * f64::from(k + 1));
                match self.hear(span, note)? {
                    // A jump to a harmonic is the detector, not a glide.
                    Heard::Pitch(hz) if harmonic_of(hz, expected) => Some(expected),
                    Heard::Pitch(hz) => Some(hz),
                    Heard::Formant | Heard::Class => Some(expected),
                    Heard::Unclear => None,
                }
            })
            .collect();
        if parts.len() < 3 {
            return;
        }
        let high = parts.iter().copied().fold(f64::MIN, f64::max);
        let low = parts.iter().copied().fold(f64::MAX, f64::min);
        let spread = 1_200.0 * (high / low).log2();
        if spread > 80.0 {
            self.moving += 1;
            let text = format!(
                "The pitch of {} moves {} cents in the note (a glide, a pitch envelope or vibrato).",
                note_name(n.pitch),
                r1(spread)
            );
            let at = (self.played.place)(n.start);
            self.findings.add("pitch moves", at, text);
        }
    }

    /// Check that note `i` of `notes` is silent in the rest before the next note.
    fn release(&mut self, notes: &[Note], i: usize) {
        let n = &notes[i];
        let Some(next) = notes[i + 1..]
            .iter()
            .find(|m| m.start >= n.start + n.length)
        else {
            return;
        };
        let (start, end) = (self.seconds(n.start), self.seconds(n.start + n.length));
        let gap = self.seconds(next.start) - end;
        if gap < SHORTEST {
            return;
        }
        let Played { signal, rate, .. } = *self.played;
        let body = level_at(signal, rate, start, start + (end - start).min(0.1));
        let rest = level_at(signal, rate, end + gap * 0.4, end + gap * 0.8);
        if body > -60.0 && rest > body - 12.0 {
            self.covered += 1;
            let level = if rest > body {
                format!("{} dB louder than the start of the note", r1(rest - body))
            } else {
                format!("only {} dB under the start of the note", r1(body - rest))
            };
            let text = format!(
                "The sound of {} fills the rest before the next note ({level}): a long release, a reverb or a delay.",
                note_name(n.pitch)
            );
            let at = (self.played.place)(n.start + n.length);
            self.findings.add("long release", at, text);
        }
    }

    /// Give the counts in words.
    fn summary(&self) -> String {
        let mut summary = vec![format!("{} single notes checked for pitch.", self.checked)];
        let mut add = |count: usize, text: &str| {
            if count > 0 {
                summary.push(format!("{count} {text}"));
            }
        };
        let up = self.octaves.iter().filter(|o| **o > 0).count();
        let down = self.octaves.len() - up;
        add(
            self.octaves.len(),
            &format!(
                "notes sound in another octave ({up} up, {down} down): check the octave of the \
                 preset or the notes."
            ),
        );
        add(self.off, "notes are off pitch by more than 60 cents.");
        add(self.moving, "notes have a pitch that moves.");
        add(self.covered, "releases fill the rest before the next note.");
        add(
            self.formant,
            "notes have a formant or a strong overtone: the detected pitch differs, \
             but the harmonics fit the written note, so they count as written.",
        );
        add(
            self.class,
            "notes have no single clear pitch (a detuned stack such as a supersaw, or \
             noise), but their strongest pitch class is the written one: they count as \
             written, and their octave is not checked.",
        );
        add(
            self.unclear,
            "notes have no single clear pitch (noise, an interval of two oscillators, \
             a formant or an inharmonic sound): their pitch is not judged. music_check gives \
             the chords of the audio.",
        );
        if summary.len() == 1 {
            summary.push("The notes sound as written.".to_owned());
        }
        summary.join(" ")
    }
}
