//! The check of the notes of `music_check`: the scale, the clashes, the bass and the ranges.

use serde_json::{Value, json};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::param::note_name;
use sounder_model::{Note, ProjectScale};

use super::{Bar, Chord, Part, bar_chord, find_key_near};

/// The shortest overlap of two notes that counts as "at the same time": a 1/32 note.
const MIN_OVERLAP: f64 = TICKS_PER_QUARTER as f64 / 8.0;

/// The most examples of one kind of finding in an answer.
const MAX_EXAMPLES: usize = 24;

/// A part with a mean pitch under this note counts as the bass (G3).
const BASS_MEAN: f64 = 55.0;

/// The findings of one kind: their count and the first [`MAX_EXAMPLES`] as examples.
#[derive(Default)]
struct Findings {
    count: usize,
    examples: Vec<Value>,
}

impl Findings {
    /// Count a finding. `example` makes its example.
    fn add(&mut self, example: impl FnOnce() -> Value) {
        self.count += 1;
        if self.examples.len() < MAX_EXAMPLES {
            self.examples.push(example());
        }
    }

    fn json(self) -> Value {
        json!({ "count": self.count, "examples": self.examples })
    }
}

/// The pitched parts of a range with the chord of each bar.
struct Score<'a> {
    pitched: Vec<&'a Part>,
    bars: &'a [Bar],
    /// The chord of each bar, or `None` for a bar without a clear chord.
    chords: Vec<Option<Chord>>,
    /// Gives `bar.beat` for a tick from the range start.
    place: &'a dyn Fn(f64) -> String,
}

/// Check the MIDI parts of a range. `place` gives `bar.beat` for a tick
/// from the range start. `scale` is the project scale, or `None`: then the
/// check uses the key that it finds.
pub fn music_check(
    parts: &[Part],
    bars: &[Bar],
    scale: Option<ProjectScale>,
    place: &dyn Fn(f64) -> String,
) -> Value {
    let score = Score::new(parts, bars, place);
    let key = find_key_near(&score.weights(), scale);
    let used_scale = scale.or(key.map(|k| k.key));
    let bass = score.bass();
    let (table, bar_rows) = bar_table(parts, bars, &score.chords);
    let out_of_scale = used_scale.map_or_else(Findings::default, |s| score.out_of_scale(s));
    let (clashes, unisons) = score.clashes();
    let bass_outside = bass.map_or_else(Findings::default, |part| score.bass_outside(part));

    let mut summary = Vec::new();
    if let Some(key) = key {
        summary.push(format!("The notes fit {}.", key.text()));
    }
    if let Some(s) = scale {
        summary.push(format!("The project scale is {}.", s.name()));
    }
    summary.push(match out_of_scale.count {
        0 => "No note is out of the scale.".to_owned(),
        k => format!("{k} notes are out of the scale."),
    });
    summary.push(match clashes.count {
        0 => "No clashes between parts.".to_owned(),
        k => format!(
            "{k} clashes between parts (minor second, minor ninth or a tritone outside the chord)."
        ),
    });
    if let Some(Part { name, .. }) = bass {
        summary.push(match bass_outside.count {
            0 => format!("Each bass note of {name} on a beat is in the chord of its bar."),
            k => format!("{k} bass notes of {name} on a beat are not in the chord of their bar."),
        });
    }
    if unisons.count > 0 {
        summary.push(format!(
            "{} times two parts play the same pitch: they can mask each other.",
            unisons.count
        ));
    }
    json!({
        "summary": summary.join(" "),
        "key": key.map(|k| k.json()),
        "scale": used_scale.map(ProjectScale::name),
        "bass_part": bass.map(|part| &part.name),
        "table": table,
        "bars": bar_rows,
        "out_of_scale": out_of_scale.json(),
        "clashes": clashes.json(),
        "bass_outside_chord": bass_outside.json(),
        "unisons": unisons.json(),
        "ranges": ranges(parts),
    })
}

/// Give the table and the rows of the bars: the chord and the number of notes of each part.
fn bar_table(parts: &[Part], bars: &[Bar], chords: &[Option<Chord>]) -> (String, Vec<Value>) {
    let mut table = String::from("bar | chord | notes of each part\n");
    let mut rows = Vec::new();
    for ((bar, from, to), chord) in bars.iter().zip(chords) {
        let counts: Vec<(&str, usize)> = parts
            .iter()
            .map(|p| {
                let inside = p.notes.iter().filter(|n| n.start >= *from && n.start < *to);
                (p.name.as_str(), inside.count())
            })
            .collect();
        let density: Vec<String> = counts.iter().map(|(p, k)| format!("{p} {k}")).collect();
        let name = chord.map_or_else(|| "-".to_owned(), Chord::name);
        table.push_str(&format!("{bar} | {name} | {}\n", density.join(", ")));
        rows.push(json!({
            "bar": bar,
            "chord": chord.map(Chord::name),
            "notes": counts
                .iter()
                .map(|(part, notes)| json!({ "part": part, "notes": notes }))
                .collect::<Vec<_>>(),
        }));
    }
    (table, rows)
}

/// Give the range of each part.
fn ranges(parts: &[Part]) -> Vec<Value> {
    parts
        .iter()
        .filter(|p| !p.notes.is_empty())
        .map(|p| {
            let low = p.notes.iter().map(|n| n.pitch).min().unwrap_or(0);
            let high = p.notes.iter().map(|n| n.pitch).max().unwrap_or(0);
            json!({
                "part": p.name,
                "drums": p.drums,
                "notes": p.notes.len(),
                "lowest": note_name(low),
                "highest": note_name(high),
            })
        })
        .collect()
}

/// Give the overlap in ticks of two notes.
fn overlap(a: &Note, b: &Note) -> f64 {
    (a.start + a.length).min(b.start + b.length) - a.start.max(b.start)
}

impl<'a> Score<'a> {
    fn new(parts: &'a [Part], bars: &'a [Bar], place: &'a dyn Fn(f64) -> String) -> Self {
        let pitched: Vec<&Part> = parts
            .iter()
            .filter(|p| !p.drums && !p.notes.is_empty())
            .collect();
        let chords = bars
            .iter()
            .map(|(_, from, to)| bar_chord(&pitched, *from, *to))
            .collect();
        Self {
            pitched,
            bars,
            chords,
            place,
        }
    }

    /// Give the weight of each pitch class of the whole range, for the key.
    fn weights(&self) -> [f64; 12] {
        let mut all = [0.0; 12];
        for n in self.pitched.iter().flat_map(|part| &part.notes) {
            all[usize::from(n.pitch % 12)] += n.length;
        }
        all
    }

    /// Give the bass part: the pitched part with the lowest mean pitch under G3.
    fn bass(&self) -> Option<&'a Part> {
        let lowest = self
            .pitched
            .iter()
            .map(|p| {
                let sum: f64 = p.notes.iter().map(|n| f64::from(n.pitch)).sum();
                (*p, sum / p.notes.len() as f64)
            })
            .filter(|(_, mean)| *mean < BASS_MEAN)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(part, _)| part)?;
        // The answer names a part by its name: the first part with the name counts.
        self.pitched.iter().find(|p| p.name == lowest.name).copied()
    }

    /// Give the chord of the bar at `tick`, or `None`.
    fn chord_at(&self, tick: f64) -> Option<Chord> {
        let bar = self
            .bars
            .iter()
            .position(|(_, from, to)| tick >= *from && tick < *to)?;
        self.chords[bar]
    }

    /// Find the notes out of the scale.
    fn out_of_scale(&self, scale: ProjectScale) -> Findings {
        let mut found = Findings::default();
        for part in &self.pitched {
            for n in &part.notes {
                if !scale.scale.contains(scale.root, n.pitch) {
                    found.add(|| {
                        json!({
                            "part": part.name,
                            "note": note_name(n.pitch),
                            "at": (self.place)(n.start),
                        })
                    });
                }
            }
        }
        found
    }

    /// Find the clashes and the unisons between two parts.
    fn clashes(&self) -> (Findings, Findings) {
        let (mut clashes, mut unisons) = (Findings::default(), Findings::default());
        for (i, a) in self.pitched.iter().enumerate() {
            for b in &self.pitched[i + 1..] {
                for (na, nb) in a
                    .notes
                    .iter()
                    .flat_map(|n| b.notes.iter().map(move |m| (n, m)))
                {
                    if overlap(na, nb) < MIN_OVERLAP {
                        continue;
                    }
                    let at = na.start.max(nb.start);
                    if na.pitch == nb.pitch {
                        unisons.add(|| {
                            json!({
                                "parts": [a.name, b.name],
                                "note": note_name(na.pitch),
                                "at": (self.place)(at),
                            })
                        });
                    } else if let Some(kind) = clash(na.pitch, nb.pitch, || self.chord_at(at)) {
                        clashes.add(|| {
                            json!({
                                "kind": kind,
                                "at": (self.place)(at),
                                "notes": [
                                    format!("{} {}", a.name, note_name(na.pitch)),
                                    format!("{} {}", b.name, note_name(nb.pitch)),
                                ],
                            })
                        });
                    }
                }
            }
        }
        (clashes, unisons)
    }

    /// Find the notes of the bass on a beat that are not in the chord of the bar.
    fn bass_outside(&self, bass: &Part) -> Findings {
        let beat = f64::from(TICKS_PER_QUARTER);
        let mut found = Findings::default();
        for n in &bass.notes {
            let on_beat = (n.start % beat) < 1.0 || beat - (n.start % beat) < 1.0;
            if on_beat
                && let Some(chord) = self.chord_at(n.start)
                && !chord.has(n.pitch % 12)
            {
                found.add(|| {
                    json!({
                        "note": note_name(n.pitch),
                        "at": (self.place)(n.start),
                        "chord": chord.name(),
                    })
                });
            }
        }
        found
    }
}

/// Give the kind of the clash of two pitches, or `None`. `chord` gives the chord of the bar.
fn clash(a: u8, b: u8, chord: impl Fn() -> Option<Chord>) -> Option<&'static str> {
    match a.abs_diff(b) {
        1 => Some("minor second"),
        13 => Some("minor ninth"),
        // A tritone is part of a diminished or a seventh chord: only
        // a tritone outside the chord of the bar is a clash.
        6 | 18 if !chord().is_some_and(|c| c.has(a) && c.has(b)) => Some("tritone"),
        _ => None,
    }
}
