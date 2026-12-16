//! Note transformations: changes of a group of notes that the piano roll,
//! the console and the agents use.
//!
//! Each function gets the notes to change (a selection or a whole clip) and
//! gives the changed notes. Functions that use the place of the notes in
//! time (reverse, stretch, ramp) use the range from the first start to the
//! last end of the group. The caller puts the result into the clip:
//! [`crate::MidiClip::with_notes`] removes notes outside the clip.

use crate::midi::{Note, Random};
use crate::song::ProjectScale;

/// The shortest note in ticks after a transformation.
const MIN_TICKS: f64 = 1.0;

/// Notes that start at most this many ticks apart are one chord.
const CHORD_TICKS: f64 = 1.0;

/// The order of the notes of an arpeggio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArpOrder {
    /// From the lowest note up.
    Up,
    /// From the highest note down.
    Down,
    /// Up, then down, without the top and the bottom note two times.
    UpDown,
    /// A random order with a seed.
    Random(u64),
}

impl ArpOrder {
    /// Read an order from a console word: `up`, `down`, `updown` or `random`.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "up" => Some(Self::Up),
            "down" => Some(Self::Down),
            "updown" => Some(Self::UpDown),
            "random" => Some(Self::Random(1)),
            _ => None,
        }
    }
}

/// Give the first start and the last end of the notes in ticks, or `None` without notes.
pub fn span(notes: &[Note]) -> Option<(f64, f64)> {
    let start = notes.iter().map(|n| n.start).reduce(f64::min)?;
    let end = notes.iter().map(Note::end).reduce(f64::max)?;
    Some((start, end))
}

/// Move each note by `steps` notes of the scale. A note outside the scale
/// first goes to the nearest note of the scale.
pub fn transpose_in_scale(notes: &[Note], steps: i32, scale: ProjectScale) -> Vec<Note> {
    let in_scale =
        |pitch: i32| (0..=127).contains(&pitch) && scale.scale.contains(scale.root, pitch as u8);
    notes
        .iter()
        .map(|note| {
            let mut pitch = i32::from(scale.scale.snap(scale.root, note.pitch));
            for _ in 0..steps.unsigned_abs() {
                let next = (1..=12)
                    .map(|d| pitch + d * steps.signum())
                    .find(|&p| in_scale(p));
                match next {
                    Some(p) => pitch = p,
                    None => break,
                }
            }
            Note {
                pitch: pitch as u8,
                ..*note
            }
        })
        .collect()
}

/// Mirror the pitches: the highest note becomes the lowest and the other way.
pub fn invert(notes: &[Note]) -> Vec<Note> {
    let (Some(low), Some(high)) = (
        notes.iter().map(|n| n.pitch).min(),
        notes.iter().map(|n| n.pitch).max(),
    ) else {
        return Vec::new();
    };
    notes
        .iter()
        .map(|note| Note {
            pitch: high + low - note.pitch,
            ..*note
        })
        .collect()
}

/// Reverse the notes in time: the last note plays first. The range of the
/// group stays the same.
pub fn reverse(notes: &[Note]) -> Vec<Note> {
    let Some((start, end)) = span(notes) else {
        return Vec::new();
    };
    notes
        .iter()
        .map(|note| Note {
            start: start + end - note.end(),
            ..*note
        })
        .collect()
}

/// Multiply the starts (from the first start) and the lengths by `factor`.
/// A factor of 2 makes the notes twice as slow.
pub fn stretch(notes: &[Note], factor: f64) -> Vec<Note> {
    let Some((start, _)) = span(notes) else {
        return Vec::new();
    };
    let factor = factor.max(0.01);
    notes
        .iter()
        .map(|note| Note {
            start: start + (note.start - start) * factor,
            length: (note.length * factor).max(MIN_TICKS),
            ..*note
        })
        .collect()
}

/// Move the starts and change the velocities and lengths by random amounts.
///
/// Each start moves by at most `timing` ticks to each side, each velocity
/// changes by at most `velocity`, and each length changes by at most the
/// part `length` (0 to 1) of the length. The same `seed` gives the same result.
pub fn humanize(notes: &[Note], timing: f64, velocity: u8, length: f64, seed: u64) -> Vec<Note> {
    let mut random = Random::new(seed);
    let mut spread = || random.next_f64() * 2.0 - 1.0;
    notes
        .iter()
        .map(|note| {
            let start = (note.start + spread() * timing).max(0.0);
            let change = (spread() * f64::from(velocity)).round() as i32;
            let length = note.length * (1.0 + spread() * length.clamp(0.0, 1.0));
            Note {
                start,
                length: length.max(MIN_TICKS),
                velocity: (i32::from(note.velocity) + change).clamp(1, 127) as u8,
                ..*note
            }
        })
        .collect()
}

/// Give the chords of the notes: groups of notes with the same start,
/// sorted by start, each group sorted by pitch.
fn chords(notes: &[Note]) -> Vec<Vec<Note>> {
    let mut sorted = notes.to_vec();
    sorted.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.pitch.cmp(&b.pitch)));
    let mut groups: Vec<Vec<Note>> = Vec::new();
    for note in sorted {
        match groups.last_mut() {
            Some(group) if note.start - group[0].start <= CHORD_TICKS => group.push(note),
            _ => groups.push(vec![note]),
        }
    }
    for group in &mut groups {
        group.sort_by_key(|n| n.pitch);
    }
    groups
}

/// Play the notes of each chord one after the other, `ticks` apart.
/// A positive value strums up (the lowest note first), a negative value down.
/// The note ends do not move.
pub fn strum(notes: &[Note], ticks: f64) -> Vec<Note> {
    chords(notes)
        .into_iter()
        .flat_map(|mut group| {
            if ticks < 0.0 {
                group.reverse();
            }
            group.into_iter().enumerate().map(move |(index, note)| {
                let delay = (index as f64 * ticks.abs()).min(note.length - MIN_TICKS);
                Note {
                    start: note.start + delay,
                    length: note.length - delay,
                    ..note
                }
            })
        })
        .collect()
}

/// Make an arpeggio of each chord: notes of `step` ticks in the order
/// `order`, for the length of the longest note of the chord.
pub fn arpeggiate(notes: &[Note], step: f64, order: ArpOrder) -> Vec<Note> {
    let step = step.max(MIN_TICKS);
    let mut random = match order {
        ArpOrder::Random(seed) => Some(Random::new(seed)),
        _ => None,
    };
    let mut result = Vec::new();
    for group in chords(notes) {
        let start = group[0].start;
        let end = group.iter().map(Note::end).fold(start, f64::max);
        let mut cycle: Vec<Note> = match order {
            ArpOrder::Down => group.iter().rev().copied().collect(),
            ArpOrder::UpDown if group.len() > 2 => group
                .iter()
                .copied()
                .chain(group[1..group.len() - 1].iter().rev().copied())
                .collect(),
            _ => group.clone(),
        };
        let mut at = start;
        let mut index = 0;
        while at < end - MIN_TICKS / 2.0 {
            if index % cycle.len() == 0
                && let Some(random) = &mut random
            {
                shuffle(&mut cycle, random);
            }
            let note = cycle[index % cycle.len()];
            result.push(Note {
                start: at,
                length: step.min(end - at),
                ..note
            });
            at += step;
            index += 1;
        }
    }
    result
}

/// Put the items in a random order (Fisher and Yates).
fn shuffle<T>(items: &mut [T], random: &mut Random) {
    for i in (1..items.len()).rev() {
        let j = (random.next_f64() * (i + 1) as f64) as usize;
        items.swap(i, j.min(i));
    }
}

/// Cut each note into `parts` notes of the same length.
pub fn chop(notes: &[Note], parts: usize) -> Vec<Note> {
    let parts = parts.max(1);
    notes
        .iter()
        .flat_map(|note| {
            let length = note.length / parts as f64;
            (0..parts).map(move |i| Note {
                start: note.start + i as f64 * length,
                length: length.max(MIN_TICKS),
                ..*note
            })
        })
        .collect()
}

/// Join the notes of the same pitch that touch or overlap into one note.
/// The joined note keeps the values of its first note.
pub fn join(notes: &[Note]) -> Vec<Note> {
    let mut sorted = notes.to_vec();
    sorted.sort_by(|a, b| a.pitch.cmp(&b.pitch).then(a.start.total_cmp(&b.start)));
    let mut result: Vec<Note> = Vec::new();
    for note in sorted {
        match result.last_mut() {
            Some(last) if last.pitch == note.pitch && note.start <= last.end() + CHORD_TICKS => {
                last.length = last.length.max(note.end() - last.start);
            }
            _ => result.push(note),
        }
    }
    result
}

/// Change the velocities from `from` at the first start to `to` at the last
/// start, in a straight line (a crescendo or a decrescendo).
pub fn velocity_ramp(notes: &[Note], from: u8, to: u8) -> Vec<Note> {
    let first = notes
        .iter()
        .map(|n| n.start)
        .reduce(f64::min)
        .unwrap_or(0.0);
    let last = notes
        .iter()
        .map(|n| n.start)
        .reduce(f64::max)
        .unwrap_or(0.0);
    let width = (last - first).max(MIN_TICKS);
    notes
        .iter()
        .map(|note| {
            let part = ((note.start - first) / width).clamp(0.0, 1.0);
            let velocity = f64::from(from) + (f64::from(to) - f64::from(from)) * part;
            Note {
                velocity: velocity.round().clamp(1.0, 127.0) as u8,
                ..*note
            }
        })
        .collect()
}

/// Move the velocities toward their mean (`factor` under 1, compress) or
/// away from it (`factor` over 1, expand).
pub fn velocity_spread(notes: &[Note], factor: f64) -> Vec<Note> {
    if notes.is_empty() {
        return Vec::new();
    }
    let mean = notes.iter().map(|n| f64::from(n.velocity)).sum::<f64>() / notes.len() as f64;
    notes
        .iter()
        .map(|note| Note {
            velocity: (mean + (f64::from(note.velocity) - mean) * factor.max(0.0))
                .round()
                .clamp(1.0, 127.0) as u8,
            ..*note
        })
        .collect()
}

/// Give all notes the length `length` in ticks.
pub fn set_length(notes: &[Note], length: f64) -> Vec<Note> {
    notes
        .iter()
        .map(|note| Note {
            length: length.max(MIN_TICKS),
            ..*note
        })
        .collect()
}

/// Insert `ticks` of silence at `at`: the notes that start at or after it
/// move later. A negative value deletes time: the notes in the deleted range
/// are removed, the later notes move earlier.
pub fn shift_time(notes: &[Note], at: f64, ticks: f64) -> Vec<Note> {
    let deleted = at..at - ticks;
    notes
        .iter()
        .filter(|note| ticks >= 0.0 || !deleted.contains(&note.start))
        .map(|note| {
            if note.start >= at {
                Note {
                    start: note.start + ticks,
                    ..*note
                }
            } else {
                *note
            }
        })
        .collect()
}

/// The names of the chord kinds that [`chord_name`] finds, with their
/// intervals from the root as a 12-bit mask.
const CHORD_KINDS: [(&str, u16); 12] = [
    ("", 0b1001_0001),          // major: 0 4 7
    ("m", 0b1000_1001),         // minor: 0 3 7
    ("dim", 0b0100_1001),       // 0 3 6
    ("aug", 0b1_0001_0001),     // 0 4 8
    ("sus2", 0b1000_0101),      // 0 2 7
    ("sus4", 0b1010_0001),      // 0 5 7
    ("7", 0b100_1001_0001),     // 0 4 7 10
    ("maj7", 0b1000_1001_0001), // 0 4 7 11
    ("m7", 0b100_1000_1001),    // 0 3 7 10
    ("m7b5", 0b100_0100_1001),  // 0 3 6 10
    ("dim7", 0b10_0100_1001),   // 0 3 6 9
    ("6", 0b10_1001_0001),      // 0 4 7 9
];

/// Give the name of the chord of the pitches, for example "Am7" or "C/E",
/// or `None` if the notes are not a known chord.
pub fn chord_name(pitches: &[u8]) -> Option<String> {
    let mask = pitches.iter().fold(0u16, |m, p| m | 1 << (p % 12));
    let bass = pitches.iter().min()? % 12;
    // The bass note as the root first: A C E G is "Am7", not "C6/A".
    for root in std::iter::once(bass).chain((0..12u8).filter(|r| *r != bass)) {
        let relative = (mask >> root | mask << (12 - root)) & 0xfff;
        if let Some((kind, _)) = CHORD_KINDS.iter().find(|(_, m)| *m == relative) {
            let name = format!(
                "{}{kind}",
                sounder_core::midi::NOTE_NAMES[usize::from(root)]
            );
            return Some(if bass == root {
                name
            } else {
                format!(
                    "{name}/{}",
                    sounder_core::midi::NOTE_NAMES[usize::from(bass)]
                )
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use sounder_core::midi::Scale;

    fn note(start: f64, length: f64, pitch: u8) -> Note {
        Note::new(start, length, pitch, 100)
    }

    fn pitches(notes: &[Note]) -> Vec<u8> {
        notes.iter().map(|n| n.pitch).collect()
    }

    const C_MAJOR: ProjectScale = ProjectScale {
        root: 0,
        scale: Scale::Major,
    };

    #[test]
    fn transpose_in_scale_moves_by_scale_steps() {
        let notes = [
            note(0.0, 10.0, 60),
            note(0.0, 10.0, 64),
            note(0.0, 10.0, 61),
        ];
        // C E C# → E G E (C# snaps to C first).
        assert_eq!(
            pitches(&transpose_in_scale(&notes, 2, C_MAJOR)),
            [64, 67, 64]
        );
        assert_eq!(
            pitches(&transpose_in_scale(&notes, -1, C_MAJOR)),
            [59, 62, 59]
        );
    }

    #[test]
    fn invert_mirrors_the_pitches() {
        let notes = [
            note(0.0, 10.0, 60),
            note(10.0, 10.0, 67),
            note(20.0, 10.0, 64),
        ];
        assert_eq!(pitches(&invert(&notes)), [67, 60, 63]);
    }

    #[test]
    fn reverse_keeps_the_range() {
        let notes = [note(0.0, 100.0, 60), note(200.0, 50.0, 62)];
        let reversed = reverse(&notes);
        assert_eq!(reversed[0].start, 150.0);
        assert_eq!(reversed[1].start, 0.0);
        assert_eq!(span(&reversed), span(&notes));
    }

    #[test]
    fn stretch_scales_from_the_first_start() {
        let notes = [note(100.0, 50.0, 60), note(200.0, 50.0, 62)];
        let slow = stretch(&notes, 2.0);
        assert_eq!((slow[0].start, slow[0].length), (100.0, 100.0));
        assert_eq!((slow[1].start, slow[1].length), (300.0, 100.0));
        let fast = stretch(&notes, 0.5);
        assert_eq!((fast[1].start, fast[1].length), (150.0, 25.0));
    }

    #[test]
    fn humanize_is_repeatable_and_in_limits() {
        let notes: Vec<Note> = (0..20)
            .map(|i| note(f64::from(i) * 100.0 + 50.0, 80.0, 60))
            .collect();
        let a = humanize(&notes, 10.0, 8, 0.25, 7);
        assert_eq!(a, humanize(&notes, 10.0, 8, 0.25, 7));
        for (old, new) in notes.iter().zip(&a) {
            assert!((new.start - old.start).abs() <= 10.0);
            assert!(new.velocity.abs_diff(old.velocity) <= 8);
            assert!((new.length - old.length).abs() <= 20.0);
        }
    }

    #[test]
    fn strum_delays_chord_notes_in_order() {
        let chord = [
            note(0.0, 480.0, 64),
            note(0.0, 480.0, 60),
            note(0.0, 480.0, 67),
        ];
        let up = strum(&chord, 20.0);
        assert_eq!(pitches(&up), [60, 64, 67]);
        assert_eq!(
            up.iter().map(|n| n.start).collect::<Vec<_>>(),
            [0.0, 20.0, 40.0]
        );
        assert!(up.iter().all(|n| n.end() == 480.0), "the ends stay");
        assert_eq!(pitches(&strum(&chord, -20.0)), [67, 64, 60]);
    }

    #[test]
    fn arpeggiate_plays_the_chord_in_steps() {
        let chord = [
            note(0.0, 960.0, 60),
            note(0.0, 960.0, 64),
            note(0.0, 960.0, 67),
        ];
        let up = arpeggiate(&chord, 240.0, ArpOrder::Up);
        assert_eq!(pitches(&up), [60, 64, 67, 60]);
        assert_eq!(up[3].start, 720.0);
        assert_eq!(
            pitches(&arpeggiate(&chord, 240.0, ArpOrder::Down)),
            [67, 64, 60, 67]
        );
        assert_eq!(
            pitches(&arpeggiate(&chord, 160.0, ArpOrder::UpDown)),
            [60, 64, 67, 64, 60, 64]
        );
        let random = arpeggiate(&chord, 240.0, ArpOrder::Random(3));
        assert_eq!(random, arpeggiate(&chord, 240.0, ArpOrder::Random(3)));
        let mut first: Vec<u8> = pitches(&random[..3]);
        first.sort_unstable();
        assert_eq!(first, [60, 64, 67], "each cycle has each note");
    }

    #[test]
    fn chop_and_join_are_opposites() {
        let notes = [note(0.0, 400.0, 60)];
        let parts = chop(&notes, 4);
        assert_eq!(parts.len(), 4);
        assert_eq!(parts[3].start, 300.0);
        assert_eq!(join(&parts), notes);
        // Notes with a gap or another pitch stay apart.
        let apart = [
            note(0.0, 10.0, 60),
            note(50.0, 10.0, 60),
            note(10.0, 10.0, 62),
        ];
        assert_eq!(join(&apart).len(), 3);
    }

    #[test]
    fn velocity_ramp_and_spread() {
        let notes = [
            note(0.0, 10.0, 60),
            note(100.0, 10.0, 60),
            note(200.0, 10.0, 60),
        ];
        let ramp = velocity_ramp(&notes, 40, 120);
        assert_eq!(
            ramp.iter().map(|n| n.velocity).collect::<Vec<_>>(),
            [40, 80, 120]
        );
        let compressed = velocity_spread(&ramp, 0.5);
        assert_eq!(
            compressed.iter().map(|n| n.velocity).collect::<Vec<_>>(),
            [60, 80, 100]
        );
        let expanded = velocity_spread(&ramp, 2.0);
        assert_eq!(
            expanded.iter().map(|n| n.velocity).collect::<Vec<_>>(),
            [1, 80, 127]
        );
    }

    #[test]
    fn shift_time_inserts_and_deletes() {
        let notes = [
            note(0.0, 10.0, 60),
            note(100.0, 10.0, 62),
            note(200.0, 10.0, 64),
        ];
        let inserted = shift_time(&notes, 100.0, 50.0);
        assert_eq!(
            inserted.iter().map(|n| n.start).collect::<Vec<_>>(),
            [0.0, 150.0, 250.0]
        );
        let deleted = shift_time(&notes, 100.0, -50.0);
        assert_eq!(
            deleted.iter().map(|n| n.start).collect::<Vec<_>>(),
            [0.0, 150.0]
        );
    }

    #[test]
    fn chord_names() {
        assert_eq!(chord_name(&[60, 64, 67]).as_deref(), Some("C"));
        assert_eq!(chord_name(&[57, 60, 64, 67]).as_deref(), Some("Am7"));
        assert_eq!(chord_name(&[64, 67, 72]).as_deref(), Some("C/E"));
        assert_eq!(chord_name(&[62, 65, 69]).as_deref(), Some("Dm"));
        assert_eq!(chord_name(&[60, 61]), None);
        assert_eq!(chord_name(&[]), None);
    }
}
