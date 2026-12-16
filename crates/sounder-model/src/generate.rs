//! Note generators: they fill a range of a clip with new notes.
//!
//! The piano roll ("Generate…"), the console and the agents use them. The
//! same settings and the same seed give the same notes.

use crate::midi::{Note, Random};
use crate::song::ProjectScale;

/// The velocity of generated notes.
const VELOCITY: u8 = 100;

/// Give the pulses of a Euclidean rhythm: `pulses` hits spread as evenly as
/// possible on `steps` steps, moved `rotation` steps to the right.
pub fn euclid_pattern(steps: usize, pulses: usize, rotation: usize) -> Vec<bool> {
    let pulses = pulses.min(steps);
    (0..steps)
        .map(|i| {
            let i = (i + steps - rotation % steps.max(1)) % steps.max(1);
            // A pulse where the line of slope pulses / steps passes a whole number.
            (i * pulses) % steps < pulses
        })
        .collect()
}

/// The settings of a Euclidean rhythm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Euclid {
    /// The number of steps of one cycle.
    pub steps: usize,
    /// The number of hits in one cycle.
    pub pulses: usize,
    /// The rotation of the cycle in steps.
    pub rotation: usize,
    /// The note number of the hits.
    pub pitch: u8,
    /// The length of one step in ticks.
    pub step: f64,
}

/// Fill the range from `start` to `end` ticks with a Euclidean rhythm.
/// The notes are one step long.
pub fn euclid(settings: Euclid, start: f64, end: f64) -> Vec<Note> {
    let pattern = euclid_pattern(settings.steps.max(1), settings.pulses, settings.rotation);
    let step = settings.step.max(1.0);
    let mut notes = Vec::new();
    let mut index = 0;
    let mut at = start;
    while at < end - 0.5 {
        if pattern[index % pattern.len()] {
            notes.push(Note::new(at, step.min(end - at), settings.pitch, VELOCITY));
        }
        index += 1;
        at += step;
    }
    notes
}

/// The kind of chord that [`chords`] makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChordKind {
    /// Three notes: root, third and fifth of the scale.
    Triad,
    /// Four notes: a triad and the seventh of the scale.
    Seventh,
}

/// The settings of a chord progression.
#[derive(Debug, Clone, PartialEq)]
pub struct Chords {
    /// The scale degrees of the chords from 1 (the root of the scale).
    pub degrees: Vec<u8>,
    /// The kind of the chords.
    pub kind: ChordKind,
    /// The inversion: 0 is the root position, 1 puts the lowest note an
    /// octave up, and so on.
    pub inversion: u8,
    /// The octave of the root of the scale (4 is the octave of C4).
    pub octave: u8,
    /// The length of each chord in ticks.
    pub length: f64,
}

/// Give the note number of a scale degree (0 is the root of the scale) in
/// the octave `octave`. Degrees past the scale continue in the next octaves.
fn degree_pitch(scale: ProjectScale, octave: u8, degree: i32) -> i32 {
    let steps: Vec<i32> = (0..12)
        .filter(|s| scale.scale.mask() & (1 << s) != 0)
        .collect();
    let size = steps.len() as i32;
    let base = (i32::from(octave) + 1) * 12 + i32::from(scale.root);
    base + degree.div_euclid(size) * 12 + steps[degree.rem_euclid(size) as usize]
}

/// Make a chord progression from `start` ticks: one chord for each degree,
/// built of every second note of the scale.
pub fn chords(settings: &Chords, scale: ProjectScale, start: f64) -> Vec<Note> {
    let count = match settings.kind {
        ChordKind::Triad => 3,
        ChordKind::Seventh => 4,
    };
    let mut notes = Vec::new();
    for (index, degree) in settings.degrees.iter().enumerate() {
        let root = i32::from(degree.max(&1) - 1);
        let mut pitches: Vec<i32> = (0..count)
            .map(|i| degree_pitch(scale, settings.octave, root + 2 * i))
            .collect();
        for i in 0..usize::from(settings.inversion) {
            pitches[i % count as usize] += 12;
        }
        let at = start + index as f64 * settings.length;
        notes.extend(
            pitches
                .into_iter()
                .filter(|p| (0..=127).contains(p))
                .map(|p| Note::new(at, settings.length, p as u8, VELOCITY)),
        );
    }
    notes
}

/// The settings of a melody.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Melody {
    /// The length of one note in ticks.
    pub step: f64,
    /// The lowest and the highest note number.
    pub low: u8,
    /// The highest note number.
    pub high: u8,
    /// The part of the steps that get no note, from 0 to 1.
    pub rests: f64,
    /// The seed of the random numbers.
    pub seed: u64,
}

/// Make a melody in the scale from `start` to `end` ticks: a random walk of
/// small steps of the scale between the lowest and the highest note.
pub fn melody(settings: Melody, scale: ProjectScale, start: f64, end: f64) -> Vec<Note> {
    let pitches: Vec<u8> = (settings.low..=settings.high.max(settings.low))
        .filter(|p| scale.scale.contains(scale.root, *p))
        .collect();
    if pitches.is_empty() {
        return Vec::new();
    }
    let mut random = Random::new(settings.seed);
    let mut index = pitches.len() / 2;
    let step = settings.step.max(1.0);
    let mut notes = Vec::new();
    let mut at = start;
    while at < end - 0.5 {
        if random.next_f64() >= settings.rests {
            notes.push(Note::new(at, step.min(end - at), pitches[index], VELOCITY));
        }
        // Steps of -2 to +2 notes of the scale, more often small.
        let jump = [-2, -1, -1, 0, 1, 1, 2][(random.next_f64() * 7.0) as usize % 7];
        index = (index as i32 + jump).clamp(0, pitches.len() as i32 - 1) as usize;
        at += step;
    }
    notes
}

/// Make a bass line for the chords of `chords`: for each chord, notes of
/// `step` ticks on its lowest note, `octaves` octaves lower, for the length
/// of the chord. Notes that start less than half a step after the first
/// note of a chord belong to it (a strummed chord is one chord).
pub fn bass(chords: &[Note], step: f64, octaves: u8) -> Vec<Note> {
    let step = step.max(1.0);
    let mut sorted = chords.to_vec();
    sorted.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut groups: Vec<Vec<Note>> = Vec::new();
    for note in sorted {
        match groups.last_mut() {
            Some(group) if note.start - group[0].start < step / 2.0 => group.push(note),
            _ => groups.push(vec![note]),
        }
    }
    let mut notes = Vec::new();
    for group in groups {
        let start = group[0].start;
        let root = group.iter().map(|n| n.pitch).min().unwrap_or(0);
        let end = group.iter().map(Note::end).fold(start, f64::max);
        let pitch = i32::from(root) - 12 * i32::from(octaves);
        if pitch < 0 {
            continue;
        }
        let mut at = start;
        while at < end - 0.5 {
            notes.push(Note::new(at, step.min(end - at), pitch as u8, VELOCITY));
            at += step;
        }
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use sounder_core::midi::Scale;

    const A_MINOR: ProjectScale = ProjectScale {
        root: 9,
        scale: Scale::Minor,
    };

    #[test]
    fn euclid_spreads_the_pulses() {
        let text = |p: Vec<bool>| {
            p.iter()
                .map(|b| if *b { 'x' } else { '.' })
                .collect::<String>()
        };
        assert_eq!(text(euclid_pattern(8, 3, 0)), "x..x..x.");
        assert_eq!(text(euclid_pattern(8, 3, 1)), ".x..x..x");
        assert_eq!(text(euclid_pattern(4, 4, 0)), "xxxx");
        assert_eq!(text(euclid_pattern(5, 0, 0)), ".....");
        let settings = Euclid {
            steps: 8,
            pulses: 3,
            rotation: 0,
            pitch: 36,
            step: 240.0,
        };
        let notes = euclid(settings, 0.0, 3_840.0);
        assert_eq!(notes.len(), 6, "two cycles of 8 steps");
        assert_eq!(notes[1].start, 720.0);
    }

    #[test]
    fn chords_follow_the_scale() {
        let settings = Chords {
            degrees: vec![1, 4, 5],
            kind: ChordKind::Triad,
            inversion: 0,
            octave: 3,
            length: 960.0,
        };
        let notes = chords(&settings, A_MINOR, 0.0);
        let first: Vec<u8> = notes[..3].iter().map(|n| n.pitch).collect();
        assert_eq!(first, [57, 60, 64], "A minor: A3 C4 E4");
        let fourth: Vec<u8> = notes[3..6].iter().map(|n| n.pitch).collect();
        assert_eq!(fourth, [62, 65, 69], "D minor");
        assert_eq!(notes[6].start, 1_920.0);
        let seventh = Chords {
            kind: ChordKind::Seventh,
            inversion: 1,
            ..settings
        };
        let notes = chords(&seventh, A_MINOR, 0.0);
        let mut first: Vec<u8> = notes[..4].iter().map(|n| n.pitch).collect();
        first.sort_unstable();
        assert_eq!(first, [60, 64, 67, 69], "Am7 in the first inversion");
    }

    #[test]
    fn melody_stays_in_scale_and_range() {
        let settings = Melody {
            step: 240.0,
            low: 60,
            high: 72,
            rests: 0.2,
            seed: 5,
        };
        let notes = melody(settings, A_MINOR, 0.0, 3_840.0);
        assert!(!notes.is_empty());
        assert!(notes.len() <= 16);
        assert!(notes.iter().all(|n| (60..=72).contains(&n.pitch)));
        assert!(notes.iter().all(|n| Scale::Minor.contains(9, n.pitch)));
        assert_eq!(notes, melody(settings, A_MINOR, 0.0, 3_840.0));
    }

    #[test]
    fn bass_plays_the_lowest_chord_note() {
        let chords = [
            Note::new(0.0, 960.0, 64, 100),
            Note::new(0.0, 960.0, 57, 100),
            Note::new(960.0, 960.0, 62, 100),
        ];
        let notes = bass(&chords, 480.0, 1);
        let pitches: Vec<u8> = notes.iter().map(|n| n.pitch).collect();
        assert_eq!(pitches, [45, 45, 50, 50]);
        assert_eq!(notes[2].start, 960.0);
        // A strummed chord is one chord.
        let strummed = [
            Note::new(0.0, 960.0, 60, 100),
            Note::new(40.0, 920.0, 55, 100),
        ];
        let notes = bass(&strummed, 480.0, 1);
        assert_eq!(notes.iter().map(|n| n.pitch).collect::<Vec<_>>(), [43, 43]);
    }
}
