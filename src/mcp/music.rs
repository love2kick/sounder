//! Musical checks of the MIDI parts for agents: `music_check` and the text
//! views of `pattern_view` and `notes_read`.
//!
//! An agent writes notes without hearing them. These functions read the
//! notes of all MIDI tracks and tell what a musician sees at once: the chord
//! of each bar, the key, the notes out of the scale, the notes of two parts
//! that clash, the bass notes outside the chord, the range of each part, the
//! notes that two parts play at the same pitch and the note density. They
//! read only the project: no render, no change.

use serde_json::{Value, json};
use sounder_core::midi::{NOTE_NAMES, Scale};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_dsp::param::note_name;
use sounder_engine::TrackId;
use sounder_model::{InstrumentKind, Note, ProjectScale, TimelineContent, TrackModel};
use sounder_modkit::{LaneDef, LaneMode};

use crate::audio_edit::merge_midi;
use crate::controller::Controller;
use crate::controller::mods::ModOwner;
use crate::project_io::{ExportRange, range_ticks};

/// The shortest overlap of two notes that counts as "at the same time": a 1/32 note.
const MIN_OVERLAP: f64 = TICKS_PER_QUARTER as f64 / 8.0;
/// The most examples of one kind of finding in an answer.
const MAX_EXAMPLES: usize = 24;
/// A part with a mean pitch under this note counts as the bass (G3).
const BASS_MEAN: f64 = 55.0;

/// The notes of one MIDI track in a range.
#[derive(Debug, Clone)]
pub struct Part {
    /// The track.
    pub track: TrackId,
    /// The track name.
    pub name: String,
    /// Tells if the track plays a drum machine: its notes are pads, not pitches.
    pub drums: bool,
    /// The notes that play, with the start in ticks from the range start.
    pub notes: Vec<Note>,
}

/// One bar of the range: the bar number and its start and end in ticks from the range start.
pub type Bar = (u64, f64, f64);

/// The qualities of the chords that the check finds, with their intervals.
const CHORDS: [(&str, &[u8]); 9] = [
    ("major", &[0, 4, 7]),
    ("minor", &[0, 3, 7]),
    ("diminished", &[0, 3, 6]),
    ("augmented", &[0, 4, 8]),
    ("sus4", &[0, 5, 7]),
    ("sus2", &[0, 2, 7]),
    ("7", &[0, 4, 7, 10]),
    ("maj7", &[0, 4, 7, 11]),
    ("m7", &[0, 3, 7, 10]),
];

/// The key profiles of Krumhansl and Kessler for major and minor keys.
const MAJOR_PROFILE: [f64; 12] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];
const MINOR_PROFILE: [f64; 12] = [
    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];

/// A chord: the root pitch class and the quality.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    /// The root from 0 (C) to 11 (B).
    pub root: u8,
    /// The index in [`CHORDS`].
    quality: usize,
}

impl Chord {
    /// The name for people, for example "F minor" or "C# m7".
    pub fn name(self) -> String {
        format!(
            "{} {}",
            NOTE_NAMES[usize::from(self.root)],
            CHORDS[self.quality].0
        )
    }

    /// Tell if the pitch class `pc` is a note of the chord.
    pub fn has(self, pc: u8) -> bool {
        CHORDS[self.quality]
            .1
            .iter()
            .any(|i| (self.root + i) % 12 == pc % 12)
    }
}

/// Give the chord that fits the weights of the 12 pitch classes best, or
/// `None` when less than two pitch classes sound. `bass` is the pitch class
/// of the lowest note: a chord with that root wins a tie.
pub fn find_chord(weights: &[f64; 12], bass: Option<u8>) -> Option<Chord> {
    let total: f64 = weights.iter().sum();
    if total <= 0.0 || weights.iter().filter(|w| **w > total * 0.05).count() < 2 {
        return None;
    }
    let mut best: Option<(f64, Chord)> = None;
    for root in 0..12u8 {
        for (quality, (_, intervals)) in CHORDS.iter().enumerate() {
            let inside: f64 = intervals
                .iter()
                .map(|i| weights[usize::from((root + i) % 12)])
                .sum();
            let mut score = (2.0 * inside - total) / total;
            // A four-note chord must earn its fourth note.
            score -= 0.04 * intervals.len() as f64;
            // The lowest note is the root of most chords in pop and dance music.
            if bass == Some(root) {
                score += 0.15;
            }
            if best.is_none_or(|(s, _)| score > s + 1e-9) {
                best = Some((score, Chord { root, quality }));
            }
        }
    }
    best.map(|(_, chord)| chord)
}

/// Give the key that fits the weights of the 12 pitch classes best (the
/// method of Krumhansl and Schmuckler) and the correlation from -1 to 1.
pub fn find_key(weights: &[f64; 12]) -> Option<(ProjectScale, f64)> {
    if weights.iter().sum::<f64>() <= 0.0 {
        return None;
    }
    (0..12u8)
        .flat_map(|root| [Scale::Major, Scale::Minor].map(|scale| ProjectScale { root, scale }))
        .filter_map(|key| Some((key, key_correlation(weights, key)?)))
        .fold(None, |best: Option<(ProjectScale, f64)>, (key, r)| {
            if best.is_none_or(|(_, b)| r > b) {
                Some((key, r))
            } else {
                best
            }
        })
        .map(|(key, r)| (key, round2(r)))
}

/// The largest correlation that the project scale can lose against the best
/// key and still be the key of the answer (see [`find_key_near`]).
const KEY_MARGIN: f64 = 0.3;

/// A key that fits the weights of the 12 pitch classes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyFit {
    /// The key.
    pub key: ProjectScale,
    /// The correlation from -1 to 1.
    pub correlation: f64,
    /// The best key and its correlation when the project scale won against it.
    pub best: Option<(ProjectScale, f64)>,
}

impl KeyFit {
    /// Give the text, for example "A major (correlation 0.62, the project
    /// scale; C# minor fits 0.86)".
    pub fn text(&self) -> String {
        let (name, r) = (self.key.name(), self.correlation);
        match self.best {
            Some((other, b)) => format!(
                "{name} (correlation {r}, the project scale; {} fits {b})",
                other.name()
            ),
            None => format!("{name} (correlation {r})"),
        }
    }

    /// Give the JSON: the name, the correlation and the best key when the
    /// project scale won against it.
    pub fn json(&self) -> Value {
        let mut value = json!({ "name": self.key.name(), "correlation": self.correlation });
        if let Some((other, b)) = self.best {
            value["best_fit"] = json!({ "name": other.name(), "correlation": b });
        }
        value
    }
}

/// Give the key like [`find_key`], but the project `scale` wins if it holds
/// at least as much of the weight as the best key and fits nearly as well.
/// Some bars of A major with many C# and G# fit C# minor better, but their
/// D is not in C# minor: a person hears them in the project key (D102).
pub fn find_key_near(weights: &[f64; 12], scale: Option<ProjectScale>) -> Option<KeyFit> {
    let (best, r) = find_key(weights)?;
    let fit = |key, correlation, best| KeyFit {
        key,
        correlation,
        best,
    };
    Some(
        match scale.and_then(|s| Some((s, round2(key_correlation(weights, s)?)))) {
            Some((project, own))
                if project != best
                    && own >= r - KEY_MARGIN
                    && weight_in(weights, project) >= weight_in(weights, best) =>
            {
                fit(project, own, Some((best, r)))
            }
            _ => fit(best, r, None),
        },
    )
}

/// Give the weight of the pitch classes in the scale of `key`.
fn weight_in(weights: &[f64; 12], key: ProjectScale) -> f64 {
    (0..12u8)
        .filter(|pc| key.scale.contains(key.root, *pc))
        .map(|pc| weights[usize::from(pc)])
        .sum()
}

/// Give the correlation of the weights with the profile of `key`, or `None`
/// for a mode that has no profile.
fn key_correlation(weights: &[f64; 12], key: ProjectScale) -> Option<f64> {
    let profile = match key.scale {
        Scale::Major => &MAJOR_PROFILE,
        Scale::Minor => &MINOR_PROFILE,
        _ => return None,
    };
    let rotated: Vec<f64> = (0..12)
        .map(|i| profile[(i + 12 - usize::from(key.root)) % 12])
        .collect();
    Some(pearson(weights, &rotated))
}

/// Round to two decimals.
fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Give the correlation of two series of the same length.
fn pearson(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len() as f64;
    let (ma, mb) = (a.iter().sum::<f64>() / n, b.iter().sum::<f64>() / n);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        ab += (x - ma) * (y - mb);
        aa += (x - ma) * (x - ma);
        bb += (y - mb) * (y - mb);
    }
    if aa <= 0.0 || bb <= 0.0 {
        0.0
    } else {
        ab / (aa * bb).sqrt()
    }
}

/// Give the weight of each pitch class in the ticks `from` to `to` (the
/// sounding length of the notes in ticks) and the lowest note, or `None`.
pub fn bar_weights(notes: &[Note], from: f64, to: f64) -> ([f64; 12], Option<u8>) {
    let mut weights = [0.0; 12];
    let mut lowest: Option<u8> = None;
    for n in notes {
        let length = (n.start + n.length).min(to) - n.start.max(from);
        if length > 0.0 {
            weights[usize::from(n.pitch % 12)] += length;
            lowest = Some(lowest.map_or(n.pitch, |l| l.min(n.pitch)));
        }
    }
    (weights, lowest)
}

/// Give the chord of the notes of `parts` in the ticks `from` to `to`, or `None`.
pub fn bar_chord(parts: &[&Part], from: f64, to: f64) -> Option<Chord> {
    let mut weights = [0.0; 12];
    let mut lowest: Option<u8> = None;
    for part in parts {
        let (w, low) = bar_weights(&part.notes, from, to);
        weights.iter_mut().zip(w).for_each(|(a, b)| *a += b);
        lowest = match (lowest, low) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }
    find_chord(&weights, lowest.map(|p| p % 12))
}

/// Give the overlap in ticks of two notes.
fn overlap(a: &Note, b: &Note) -> f64 {
    (a.start + a.length).min(b.start + b.length) - a.start.max(b.start)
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
    let pitched: Vec<&Part> = parts
        .iter()
        .filter(|p| !p.drums && !p.notes.is_empty())
        .collect();
    // The weight of each pitch class of the whole range, for the key.
    let mut all = [0.0; 12];
    for part in &pitched {
        for n in &part.notes {
            all[usize::from(n.pitch % 12)] += n.length;
        }
    }
    let key = find_key_near(&all, scale);
    let used_scale = scale.or(key.map(|k| k.key));
    // The bass part: the pitched part with the lowest mean pitch under G3.
    let bass = pitched
        .iter()
        .map(|p| {
            let mean =
                p.notes.iter().map(|n| f64::from(n.pitch)).sum::<f64>() / p.notes.len() as f64;
            (p.name.as_str(), mean)
        })
        .filter(|(_, mean)| *mean < BASS_MEAN)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(name, _)| name.to_owned());

    // The chord of each bar.
    let mut chords: Vec<Option<Chord>> = Vec::new();
    let mut bar_rows = Vec::new();
    let mut table = String::from("bar | chord | notes of each part\n");
    for (bar, from, to) in bars {
        let chord = bar_chord(&pitched, *from, *to);
        chords.push(chord);
        let density: Vec<String> = parts
            .iter()
            .map(|p| {
                let k = p
                    .notes
                    .iter()
                    .filter(|n| n.start >= *from && n.start < *to)
                    .count();
                format!("{} {k}", p.name)
            })
            .collect();
        let name = chord.map_or_else(|| "-".to_owned(), Chord::name);
        table.push_str(&format!("{bar} | {name} | {}\n", density.join(", ")));
        bar_rows.push(json!({
            "bar": bar,
            "chord": chord.map(Chord::name),
            "notes": parts.iter().map(|p| json!({
                "part": p.name,
                "notes": p.notes.iter().filter(|n| n.start >= *from && n.start < *to).count(),
            })).collect::<Vec<_>>(),
        }));
    }
    let bar_of = |tick: f64| {
        bars.iter()
            .position(|(_, from, to)| tick >= *from && tick < *to)
    };

    // Notes out of the scale.
    let mut out_of_scale = Vec::new();
    let mut out_count = 0;
    if let Some(s) = used_scale {
        for part in &pitched {
            for n in &part.notes {
                if !s.scale.contains(s.root, n.pitch) {
                    out_count += 1;
                    if out_of_scale.len() < MAX_EXAMPLES {
                        out_of_scale.push(json!({
                            "part": part.name, "note": note_name(n.pitch), "at": place(n.start),
                        }));
                    }
                }
            }
        }
    }

    // Clashes and unisons between two parts.
    let mut clashes = Vec::new();
    let (mut clash_count, mut unison_count) = (0, 0);
    let mut unisons = Vec::new();
    for (i, a) in pitched.iter().enumerate() {
        for b in &pitched[i + 1..] {
            for na in &a.notes {
                for nb in &b.notes {
                    if overlap(na, nb) < MIN_OVERLAP {
                        continue;
                    }
                    let at = na.start.max(nb.start);
                    let distance = na.pitch.abs_diff(nb.pitch);
                    let chord = bar_of(at).and_then(|k| chords[k]);
                    let kind = match distance {
                        0 => {
                            unison_count += 1;
                            if unisons.len() < MAX_EXAMPLES {
                                unisons.push(json!({
                                    "parts": [a.name, b.name], "note": note_name(na.pitch), "at": place(at),
                                }));
                            }
                            None
                        }
                        1 => Some("minor second"),
                        13 => Some("minor ninth"),
                        // A tritone is part of a diminished or a seventh chord: only
                        // a tritone outside the chord of the bar is a clash.
                        6 | 18 if !chord.is_some_and(|c| c.has(na.pitch) && c.has(nb.pitch)) => {
                            Some("tritone")
                        }
                        _ => None,
                    };
                    if let Some(kind) = kind {
                        clash_count += 1;
                        if clashes.len() < MAX_EXAMPLES {
                            clashes.push(json!({
                                "kind": kind,
                                "at": place(at),
                                "notes": [
                                    format!("{} {}", a.name, note_name(na.pitch)),
                                    format!("{} {}", b.name, note_name(nb.pitch)),
                                ],
                            }));
                        }
                    }
                }
            }
        }
    }

    // Bass notes on a beat that are not in the chord of the bar.
    let mut bass_outside = Vec::new();
    let mut bass_outside_count = 0;
    if let Some(part) = bass
        .as_ref()
        .and_then(|name| pitched.iter().find(|p| &p.name == name))
    {
        let beat = f64::from(TICKS_PER_QUARTER);
        for n in &part.notes {
            let on_beat = (n.start % beat) < 1.0 || beat - (n.start % beat) < 1.0;
            if let (true, Some(Some(chord))) = (on_beat, bar_of(n.start).map(|k| chords[k]))
                && !chord.has(n.pitch % 12)
            {
                bass_outside_count += 1;
                if bass_outside.len() < MAX_EXAMPLES {
                    bass_outside.push(json!({
                        "note": note_name(n.pitch), "at": place(n.start), "chord": chord.name(),
                    }));
                }
            }
        }
    }

    // The range of each part.
    let ranges: Vec<Value> = parts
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
        .collect();

    let mut summary = Vec::new();
    if let Some(key) = key {
        summary.push(format!("The notes fit {}.", key.text()));
    }
    if let Some(s) = scale {
        summary.push(format!("The project scale is {}.", s.name()));
    }
    summary.push(match out_count {
        0 => "No note is out of the scale.".to_owned(),
        k => format!("{k} notes are out of the scale."),
    });
    summary.push(match clash_count {
        0 => "No clashes between parts.".to_owned(),
        k => format!(
            "{k} clashes between parts (minor second, minor ninth or a tritone outside the chord)."
        ),
    });
    if let Some(name) = &bass {
        summary.push(match bass_outside_count {
            0 => format!("Each bass note of {name} on a beat is in the chord of its bar."),
            k => format!("{k} bass notes of {name} on a beat are not in the chord of their bar."),
        });
    }
    if unison_count > 0 {
        summary.push(format!(
            "{unison_count} times two parts play the same pitch: they can mask each other."
        ));
    }
    json!({
        "summary": summary.join(" "),
        "key": key.map(|k| k.json()),
        "scale": used_scale.map(ProjectScale::name),
        "bass_part": bass,
        "table": table,
        "bars": bar_rows,
        "out_of_scale": { "count": out_count, "examples": out_of_scale },
        "clashes": { "count": clash_count, "examples": clashes },
        "bass_outside_chord": { "count": bass_outside_count, "examples": bass_outside },
        "unisons": { "count": unison_count, "examples": unisons },
        "ranges": ranges,
    })
}

/// The names of the General MIDI drum notes 35 to 59.
const DRUM_NAMES: [&str; 25] = [
    "kick 2",
    "kick",
    "stick",
    "snare",
    "clap",
    "snare 2",
    "low tom",
    "closed hat",
    "tom 2",
    "pedal hat",
    "tom 3",
    "open hat",
    "tom 4",
    "tom 5",
    "crash",
    "tom 6",
    "ride",
    "china",
    "ride bell",
    "tambourine",
    "splash",
    "cowbell",
    "crash 2",
    "vibraslap",
    "ride 2",
];

/// Give the row name of a note in a grid: the drum name for a drum part, else the note name.
fn row_name(pitch: u8, drums: bool) -> String {
    match (drums, pitch.checked_sub(35)) {
        (true, Some(i)) if usize::from(i) < DRUM_NAMES.len() => {
            format!("{} {}", pitch, DRUM_NAMES[usize::from(i)])
        }
        _ => note_name(pitch),
    }
}

/// The most rows and columns of a text grid.
const MAX_ROWS: usize = 48;
const MAX_COLUMNS: usize = 256;

/// Make a text grid of notes: one row for each pitch that plays (the highest
/// first), one column for each `step` ticks, `|` at each bar line.
///
/// A cell is the velocity of a note start as a digit from 1 to 9, `-` where
/// a note holds, and `.` where nothing plays. `bar_ticks` is the length of
/// a bar, `length` the length of the range in ticks.
pub fn grid(notes: &[Note], drums: bool, length: f64, bar_ticks: f64, step: f64) -> String {
    let columns = ((length / step).ceil() as usize).clamp(1, MAX_COLUMNS);
    let per_bar = (bar_ticks / step).round().max(1.0) as usize;
    let mut pitches: Vec<u8> = notes.iter().map(|n| n.pitch).collect();
    pitches.sort_unstable_by(|a, b| b.cmp(a));
    pitches.dedup();
    let cut_rows = pitches.len() > MAX_ROWS;
    pitches.truncate(MAX_ROWS);
    let names: Vec<String> = pitches.iter().map(|p| row_name(*p, drums)).collect();
    let width = names.iter().map(String::len).max().unwrap_or(0);
    let mut text = String::new();
    // The bar numbers above the grid, from 1 at the range start.
    let mut header = format!("{:width$} ", "");
    for bar in 0..columns.div_ceil(per_bar) {
        let label = format!("|{}", bar + 1);
        header.push_str(&format!("{label:<per_bar$}"));
        if label.len() > per_bar {
            header.truncate(header.len() - (label.len() - per_bar));
        }
    }
    text.push_str(header.trim_end());
    text.push('\n');
    for (pitch, name) in pitches.iter().zip(&names) {
        let mut cells = vec![b'.'; columns];
        for n in notes.iter().filter(|n| n.pitch == *pitch && !n.muted) {
            let first = (n.start / step).round() as usize;
            let last = (((n.start + n.length) / step).round() as usize).max(first + 1);
            if first >= columns {
                continue;
            }
            for cell in cells.iter_mut().take(last.min(columns)).skip(first + 1) {
                if *cell == b'.' && !drums {
                    *cell = b'-';
                }
            }
            let digit = (u32::from(n.velocity) * 9).div_ceil(127).clamp(1, 9);
            cells[first] = b'0' + digit as u8;
        }
        text.push_str(&format!("{name:>width$} "));
        for (i, cell) in cells.iter().enumerate() {
            if i % per_bar == 0 {
                text.push('|');
            }
            text.push(char::from(*cell));
        }
        text.push('\n');
    }
    if cut_rows {
        text.push_str(&format!("(only the highest {MAX_ROWS} pitches)\n"));
    }
    if notes.is_empty() {
        text.push_str("(no notes)\n");
    }
    text
}

/// The most notes that the sequencer of one part gives.
const MAX_SEQUENCER_NOTES: usize = 100_000;

/// The notes of the MIDI tracks and the bars of a range of the project.
pub struct Range {
    /// The parts: one for each track with MIDI clips in the range.
    pub parts: Vec<Part>,
    /// The bars of the range.
    pub bars: Vec<Bar>,
    /// The start of the range in ticks of the project.
    pub start: f64,
    /// The name of the range for people.
    pub name: String,
    /// The notes for people about parts whose notes are not the MIDI notes,
    /// for example a Mono with its note sequencer, with their track.
    pub notices: Vec<(TrackId, String)>,
    /// The starts of the notes of a Mono sequencer that slide from the note
    /// before, for each track with a sequencer: their pitch glides.
    pub slides: Vec<(TrackId, Vec<f64>)>,
}

/// Read the notes of all MIDI tracks in a range: `all`, `loop` or bars such
/// as `5-8` (default `all`). Muted notes and notes of muted tracks do not count.
/// A Mono with its note sequencer gives the notes of the steps (D116).
///
/// # Errors
///
/// Gives a message for an incorrect range or an empty arrangement.
pub fn range_of(c: &Controller, text: Option<&str>) -> Result<Range, String> {
    read_range(c, text, true)
}

/// Read a range as [`range_of`]. Without `sequencer` the parts keep the
/// notes of their clips, also on a Mono with its note sequencer.
///
/// # Errors
///
/// Gives a message for an incorrect range or an empty arrangement.
fn read_range(c: &Controller, text: Option<&str>, sequencer: bool) -> Result<Range, String> {
    let text = text.unwrap_or("all");
    let range = ExportRange::parse(text)
        .ok_or_else(|| format!("`{text}` is not a range. Use all, loop or bars such as 5-8."))?;
    let (start, end) = range_ticks(c.project(), c.settings(), range);
    if end <= start {
        return Err("The range is empty: the arrangement has no clips.".into());
    }
    let timeline = c.tempo_timeline(f64::from(crate::project_io::EXPORT_RATE));
    let mut bars = Vec::new();
    let mut bar = timeline.position(start).bar;
    while timeline.bar_tick(bar) < end && bars.len() < 10_000 {
        bars.push((
            bar,
            timeline.bar_tick(bar) - start,
            timeline.bar_tick(bar + 1).min(end) - start,
        ));
        bar += 1;
    }
    let tempo = c.settings().tempo;
    let mut notices = Vec::new();
    let mut slides = Vec::new();
    let parts =
        c.project()
            .tracks()
            .iter()
            .filter(|t| !t.channel.mute)
            .filter(|t| {
                t.clips
                    .iter()
                    .any(|clip| matches!(clip.content, TimelineContent::Midi(_)))
            })
            .map(|t| {
                let held: Vec<Note> = merge_midi(&t.clips, start, end, tempo)
                    .notes()
                    .iter()
                    .filter(|n| !n.muted)
                    .copied()
                    .collect();
                let lane = if sequencer {
                    sequencer_lane(c, t)
                } else {
                    None
                };
                let notes = match lane {
                    Some(lane) => {
                        let hold = param_on(t, sounder_mono::index::SEQ_HOLD);
                        let (played, slid) = lane.as_ref().map_or_else(Default::default, |lane| {
                            sequencer_notes(&held, lane, start, end - start, tempo, hold)
                        });
                        slides.push((t.id, slid));
                        notices.push((t.id, format!(
                        "{} plays a Mono with its note sequencer: the check reads the {} notes \
                         of the sequencer steps, not the {} held notes.",
                        t.name,
                        played.len(),
                        held.len()
                    )));
                        played
                    }
                    None => held,
                };
                Part {
                    track: t.id,
                    name: t.name.clone(),
                    drums: is_drum_track(t),
                    notes,
                }
            })
            .collect();
    Ok(Range {
        parts,
        bars,
        start,
        name: text.to_owned(),
        notices,
        slides,
    })
}

/// Tell if the stepped parameter `index` of the instrument of a track is on.
fn param_on(track: &TrackModel, index: usize) -> bool {
    track
        .instrument
        .as_ref()
        .and_then(|i| i.params.get(index))
        .is_some_and(|v| *v >= 0.5)
}

/// Give the note lane of a Mono whose note sequencer is on (`Some(None)`
/// for no note lane: the Mono is silent), or `None` if the track does not
/// play a Mono with its sequencer (D116).
fn sequencer_lane(c: &Controller, track: &TrackModel) -> Option<Option<LaneDef>> {
    let mono = track
        .instrument
        .as_ref()
        .and_then(|i| i.plugin.as_ref())
        .is_some_and(|p| p.id == sounder_mono::ID);
    if !mono || !param_on(track, sounder_mono::index::SEQUENCER) {
        return None;
    }
    let place = c.mods(ModOwner::Track(track.id)).ok()?;
    Some(
        place
            .mods
            .lanes
            .iter()
            .find(|l| l.settings.mode == LaneMode::Notes)
            .cloned(),
    )
}

/// Give the notes that the note sequencer of a Mono plays for the held
/// notes `held` (as the engine does in `sounder_mono::sequencer`).
///
/// `held` and the result have their start in ticks from the range start
/// `offset` (in ticks of the project), `length` is the range length in
/// ticks. A held key gives the base key. A lane without retrigger follows
/// the song position, else it starts at step 1 with the first key. With
/// `hold` the sequence plays on to the next key. Also gives the starts of
/// the notes that slide from the note before: their pitch glides.
pub fn sequencer_notes(
    held: &[Note],
    lane: &LaneDef,
    offset: f64,
    length: f64,
    tempo: f64,
    hold: bool,
) -> (Vec<Note>, Vec<f64>) {
    let settings = lane.settings.clamped();
    let steps = usize::from(settings.length).max(1);
    let q = f64::from(TICKS_PER_QUARTER);
    let step_ticks = if settings.sync > 0.0 {
        f64::from(settings.sync) * q
    } else {
        q * tempo / 60.0 / f64::from(settings.rate).max(0.01)
    };
    let follows_song = !settings.retrigger && settings.sync > 0.0;
    let mut keys = held.to_vec();
    keys.sort_by(|a, b| a.start.total_cmp(&b.start));
    // The runs of held keys: the sequence starts again after a gap.
    let mut runs: Vec<(f64, f64)> = Vec::new();
    for n in &keys {
        match runs.last_mut() {
            Some(run) if n.start <= run.1 => run.1 = run.1.max(n.start + n.length),
            _ => runs.push((n.start, n.start + n.length)),
        }
    }
    if hold {
        for i in 0..runs.len() {
            runs[i].1 = runs.get(i + 1).map_or(length, |next| next.0);
        }
    }
    let mut played = Vec::new();
    let mut slides = Vec::new();
    for (from, to) in runs {
        // The note before slides into the next step (no new start).
        let mut sliding = false;
        let (first, mut at) = if follows_song {
            let k = ((offset + from) / step_ticks + 1e-9).floor();
            (k as usize, k * step_ticks - offset)
        } else {
            (0, from)
        };
        let mut index = first;
        while at < to && played.len() < MAX_SEQUENCER_NOTES {
            let step = lane.steps.get(index % steps).copied().unwrap_or_default();
            let begin = at.max(from);
            let end = if step.glide {
                at + step_ticks
            } else {
                at + f64::from(step.gate) * step_ticks
            }
            .min(to);
            // The key that plays the lane: the last key that started.
            let base = keys
                .iter()
                .rfind(|n| n.start <= begin + 1e-6)
                .map_or(60, |n| n.pitch);
            if step.gate > 0.0 && end > begin {
                let pitch = (i32::from(base) + i32::from(step.note)).clamp(0, 127) as u8;
                let velocity = (step.velocity * 127.0).round().clamp(1.0, 127.0) as u8;
                if sliding {
                    slides.push(begin);
                }
                played.push(Note::new(begin, end - begin, pitch, velocity));
                sliding = step.glide;
            } else {
                sliding = false;
            }
            index += 1;
            at += step_ticks;
        }
    }
    (played, slides)
}

/// Tell if a track name names a drum sound: a synth that plays a kick or a
/// snare is a drum part, its notes are not part of the harmony.
pub fn is_drum_name(name: &str) -> bool {
    let name = name.to_lowercase();
    [
        "kick", "snare", "clap", "hat", "drum", "perc", "tom", "cymbal", "ride", "crash", "rim",
        "shaker", "conga", "bongo",
    ]
    .iter()
    .any(|word| name.contains(word))
}

/// Tell if a track plays drums: a drum machine, or a drum sound by its name.
pub fn is_drum_track(track: &TrackModel) -> bool {
    track
        .instrument
        .as_ref()
        .is_some_and(|i| i.kind == InstrumentKind::Drums)
        || is_drum_name(&track.name)
}

/// Run `music_check`: the musical check of the MIDI parts of a range.
///
/// # Errors
///
/// Gives a message for an incorrect range.
pub fn check_tool(c: &Controller, range: Option<&str>) -> Result<Value, String> {
    let r = range_of(c, range)?;
    if r.parts.is_empty() {
        return Err("No MIDI track has notes in the range.".into());
    }
    let timeline = c.tempo_timeline(f64::from(crate::project_io::EXPORT_RATE));
    let start = r.start;
    let place = move |tick: f64| {
        let p = timeline.position(start + tick);
        format!("{}.{}", p.bar, p.beat)
    };
    let mut value = music_check(&r.parts, &r.bars, c.project().song().scale, &place);
    value["range"] = json!(r.name);
    let notices: Vec<String> = r.notices.into_iter().map(|(_, n)| n).collect();
    add_notices(&mut value, &notices);
    Ok(value)
}

/// Add the notes about the parts to an answer: a `notices` list and the
/// same text at the end of the `summary`.
pub fn add_notices(value: &mut Value, notices: &[String]) {
    if notices.is_empty() {
        return;
    }
    let summary = value["summary"].as_str().unwrap_or_default();
    value["summary"] = json!(format!("{summary} {}", notices.join(" ")).trim());
    value["notices"] = json!(notices);
}

/// Read a grid step: `1/4`, `1/8`, `1/16` (the default) or `1/32`.
fn step_of(text: Option<&str>) -> Result<f64, String> {
    let q = f64::from(TICKS_PER_QUARTER);
    match text.unwrap_or("1/16") {
        "1/4" => Ok(q),
        "1/8" => Ok(q / 2.0),
        "1/16" => Ok(q / 4.0),
        "1/32" => Ok(q / 8.0),
        other => Err(format!(
            "`{other}` is not a step. Use 1/4, 1/8, 1/16 or 1/32."
        )),
    }
}

/// Run `pattern_view`: a text grid of the notes of one track in a range.
/// Without a range, the grid shows 4 bars from the bar of the first note.
///
/// # Errors
///
/// Gives a message for an unknown track, a track without MIDI clips or an
/// incorrect range or step.
pub fn pattern_tool(
    c: &Controller,
    track: u32,
    range: Option<&str>,
    step: Option<&str>,
) -> Result<Value, String> {
    let step = step_of(step)?;
    let model = c
        .project()
        .track(TrackId(track))
        .ok_or_else(|| format!("Track {track} does not exist."))?;
    let first_bar = || {
        let timeline = c.tempo_timeline(f64::from(crate::project_io::EXPORT_RATE));
        let first = model
            .clips
            .iter()
            .filter(|clip| matches!(clip.content, TimelineContent::Midi(_)))
            .map(|clip| clip.start())
            .min_by(f64::total_cmp)?;
        let bar = timeline.position(first).bar;
        Some(format!("{bar}-{}", bar + 3))
    };
    let text = match range {
        Some(text) => text.to_owned(),
        None => first_bar().ok_or_else(|| format!("Track {track} has no MIDI clips."))?,
    };
    // The grid shows the notes of the clips: the notes to edit.
    let r = read_range(c, Some(&text), false)?;
    let part = r
        .parts
        .iter()
        .find(|p| p.name == model.name)
        .ok_or_else(|| format!("Track {track} has no MIDI notes in {text}."))?;
    let length = r.bars.last().map_or(0.0, |b| b.2);
    let bar_ticks = f64::from(c.settings().time_signature.ticks_per_bar());
    let first = r.bars.first().map_or(1, |b| b.0);
    Ok(json!({
        "track": track,
        "name": model.name,
        "range": text,
        "first_bar": first,
        "step": step / f64::from(TICKS_PER_QUARTER),
        "legend": "One row for each pitch (drum pads by name), one column for each step, `|` at \
                   each bar (the numbers count from first_bar). A digit 1 to 9 is a note start \
                   with its velocity, `-` a held note, `.` silence.",
        "grid": grid(&part.notes, part.drums, length, bar_ticks, step),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const Q: f64 = TICKS_PER_QUARTER as f64;

    fn note(pitch: u8, start: f64, length: f64) -> Note {
        Note::new(start * Q, length * Q, pitch, 100)
    }

    fn place(tick: f64) -> String {
        format!(
            "{}.{}",
            (tick / (4.0 * Q)) as u64 + 1,
            ((tick % (4.0 * Q)) / Q) as u64 + 1
        )
    }

    fn check(parts: &[Part], scale: Option<ProjectScale>) -> Value {
        music_check(parts, &[(1, 0.0, 4.0 * Q)], scale, &place)
    }

    fn part(name: &str, notes: Vec<Note>) -> Part {
        Part {
            track: TrackId(1),
            name: name.into(),
            drums: false,
            notes,
        }
    }

    #[test]
    fn the_mono_sequencer_gives_the_notes_of_its_steps() {
        // D116: one held C3 plays the steps, not one long note.
        use sounder_modkit::{LaneSettings, Step};
        let q = f64::from(TICKS_PER_QUARTER);
        let lane = |retrigger| LaneDef {
            settings: LaneSettings {
                length: 4,
                sync: 0.25,
                retrigger,
                mode: LaneMode::Notes,
                ..LaneSettings::default()
            },
            steps: vec![
                Step::note(0, 0.5, false, false),
                Step::note(12, 1.0, true, false),
                Step::note(7, 0.5, false, false),
                Step::new(0.0),
            ],
        };
        let held = [Note::new(0.0, 2.0 * q, 48, 100)];
        let (notes, slides) = sequencer_notes(&held, &lane(true), 0.0, 4.0 * q, 120.0, false);
        let pitches: Vec<u8> = notes.iter().map(|n| n.pitch).collect();
        assert_eq!(pitches, [48, 60, 55, 48, 60, 55]);
        assert!((notes[0].length - q / 8.0).abs() < 1e-9);
        // The slide holds step 2 to the start of step 3.
        assert!((notes[1].length - q / 4.0).abs() < 1e-9);
        assert!((notes[2].start - q / 2.0).abs() < 1e-9);
        assert_eq!(slides, [q / 2.0, 3.0 * q / 2.0]);
        // Without retrigger the lane follows the song: the range starts at step 2.
        let (notes, _) = sequencer_notes(&held, &lane(false), q / 4.0, 4.0 * q, 120.0, false);
        assert_eq!(notes[0].pitch, 60);
        // `hold` plays on after the key to the range end.
        let short = [Note::new(0.0, q / 4.0, 48, 100)];
        assert_eq!(
            sequencer_notes(&short, &lane(true), 0.0, q, 120.0, true)
                .0
                .len(),
            3
        );
        assert_eq!(
            sequencer_notes(&short, &lane(true), 0.0, q, 120.0, false)
                .0
                .len(),
            1
        );
    }

    #[test]
    fn a_c_major_triad_is_c_major_without_clashes() {
        let chords = part(
            "Keys",
            vec![note(60, 0.0, 4.0), note(64, 0.0, 4.0), note(67, 0.0, 4.0)],
        );
        let bass = part("Bass", vec![note(36, 0.0, 1.0), note(43, 2.0, 1.0)]);
        let c_major = ProjectScale {
            root: 0,
            scale: Scale::Major,
        };
        let answer = check(&[chords, bass], Some(c_major));
        assert_eq!(answer["bars"][0]["chord"], "C major");
        assert_eq!(answer["clashes"]["count"], 0);
        assert_eq!(answer["bass_outside_chord"]["count"], 0);
        assert_eq!(answer["out_of_scale"]["count"], 0);
        assert_eq!(answer["bass_part"], "Bass");
    }

    #[test]
    fn a_minor_second_between_two_parts_is_a_clash() {
        let keys = part(
            "Keys",
            vec![note(60, 0.0, 4.0), note(64, 0.0, 4.0), note(67, 0.0, 4.0)],
        );
        let lead = part("Lead", vec![note(73, 1.0, 1.0), note(72, 2.0, 1.0)]);
        let answer = check(&[keys, lead], None);
        assert!(answer["clashes"]["count"].as_u64().unwrap() >= 1);
        let first = &answer["clashes"]["examples"][0];
        assert_eq!(first["kind"], "minor ninth");
        assert_eq!(first["at"], "1.2");
    }

    #[test]
    fn a_bass_a_semitone_off_is_outside_the_chord_and_out_of_the_scale() {
        let keys = part(
            "Keys",
            vec![note(65, 0.0, 4.0), note(68, 0.0, 4.0), note(72, 0.0, 4.0)],
        );
        // F minor chord, the bass plays E instead of F.
        let bass = part("Bass", vec![note(40, 0.0, 1.0), note(40, 1.0, 1.0)]);
        let f_minor = ProjectScale {
            root: 5,
            scale: Scale::Minor,
        };
        let answer = check(&[keys, bass], Some(f_minor));
        assert_eq!(answer["bars"][0]["chord"], "F minor");
        assert_eq!(answer["bass_outside_chord"]["count"], 2);
        assert_eq!(answer["out_of_scale"]["count"], 2);
        assert_eq!(answer["out_of_scale"]["examples"][0]["note"], "E2");
    }

    #[test]
    fn the_key_of_a_minor_scale_run_is_found() {
        let run = [57u8, 59, 60, 62, 64, 65, 67, 69, 57, 60, 64, 69];
        let notes = run
            .iter()
            .enumerate()
            .map(|(i, p)| note(*p, i as f64 * 0.5, 0.5))
            .collect();
        let (key, _) = find_key(&{
            let mut w = [0.0; 12];
            for n in &part("x", notes).notes {
                w[usize::from(n.pitch % 12)] += n.length;
            }
            w
        })
        .unwrap();
        assert_eq!(key.name(), "A minor");
    }

    /// D102: the chords D, E, C# m and F# m (bars 25-40 of the J-Core demo
    /// song) in A major.
    #[test]
    fn the_project_scale_wins_a_close_key() {
        let mut w = [0.0; 12];
        for chord in [[2u8, 6, 9], [4, 8, 11], [1, 4, 8], [6, 9, 1]] {
            for pc in chord {
                w[usize::from(pc)] += 1.0;
            }
        }
        // The melody stays on C# and G#.
        w[1] += 1.5;
        w[8] += 1.0;
        let (best, r) = find_key(&w).unwrap();
        let a_major = ProjectScale {
            root: 9,
            scale: Scale::Major,
        };
        assert_ne!(best, a_major);
        let near = find_key_near(&w, Some(a_major)).unwrap();
        let (key, own, other) = (near.key, near.correlation, near.best);
        assert_eq!(key, a_major);
        assert!(own >= r - KEY_MARGIN && own < r);
        assert_eq!(other, Some((best, r)));
        assert!(near.text().contains("the project scale"), "{}", near.text());
        // A project scale that does not hold the notes loses.
        let c_minor = ProjectScale {
            root: 0,
            scale: Scale::Minor,
        };
        assert_eq!(find_key_near(&w, Some(c_minor)).unwrap().key, best);
        let g_major = ProjectScale {
            root: 7,
            scale: Scale::Major,
        };
        assert_eq!(find_key_near(&w, Some(g_major)).unwrap().key, best);
    }

    #[test]
    fn a_synth_kick_is_a_drum_part() {
        assert!(is_drum_name("Kick"));
        assert!(is_drum_name("Hi-hats 2"));
        assert!(!is_drum_name("Bass"));
    }

    #[test]
    fn the_same_pitch_in_two_parts_is_a_unison() {
        let a = part("Lead", vec![note(65, 0.0, 2.0)]);
        let b = part("Pad", vec![note(65, 1.0, 2.0)]);
        assert_eq!(check(&[a, b], None)["unisons"]["count"], 1);
    }

    #[test]
    fn a_drum_grid_shows_the_hits_with_their_velocity() {
        let mut notes = Vec::new();
        for beat in 0..4 {
            notes.push(Note::new(f64::from(beat) * Q, Q / 4.0, 36, 127));
        }
        notes.push(Note::new(Q, Q / 4.0, 38, 64));
        notes.push(Note::new(3.0 * Q, Q / 4.0, 38, 64));
        let text = grid(&notes, true, 4.0 * Q, 4.0 * Q, Q / 4.0);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0].trim(), "|1");
        assert!(lines[1].ends_with("|....5.......5..."), "{text}");
        assert!(lines[1].starts_with("38 snare"), "{text}");
        assert!(lines[2].ends_with("|9...9...9...9..."), "{text}");
    }

    #[test]
    fn a_piano_roll_shows_held_notes() {
        let notes = vec![
            Note::new(0.0, Q, 60, 100),
            Note::new(2.0 * Q, Q / 2.0, 64, 50),
        ];
        let text = grid(&notes, false, 4.0 * Q, 4.0 * Q, Q / 4.0);
        assert!(text.contains("E4 |........4-......"), "{text}");
        assert!(text.contains("C4 |8---............"), "{text}");
    }
}
