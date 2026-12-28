//! The variety of a song: `repetition_check`, and the novelty row of the
//! song map.
//!
//! Each bar gets an audio print from a render of the mix: the level of 24
//! critical bands in 16 time steps. Two bars are similar when their prints
//! are close (a mean difference of 24 dB or more is 0 %) and when their MIDI
//! notes are the same (the share of the notes with the same track, pitch and
//! 1/16 step that both bars have). The similarity is the mean of both, or
//! the audio alone for bars without notes. The novelty of a bar is 100 %
//! minus its similarity to the most similar of the 8 bars before it.
//!
//! A change is a part that comes in or stops, or plays a new note pattern,
//! when the part did not play so in one of the 8 bars before (a part that
//! plays every other bar does not change), an automation that moves, or
//! else a novelty of 40 % or more ("the sound changes"). Only the cells of
//! the audio prints in the 50 dB under the loudest cell of both bars count.

use serde_json::{Value, json};
use sounder_core::buffer::AudioBuffer;
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_model::{AutomationLane, Project, TimelineContent};

use super::analysis;
use super::audit::{FRAME, HOP, band_power};
use super::ears::{
    Pictures, Task, cache_folder, cached_export, clock_at, range_of, rate_of, size_of,
};
use super::hearing::{Activity, BarClock, Row, Span, TrackBars, bar_picture};
use super::tools::checks::RepetitionArgs;
use crate::audio_edit::merge_midi;
use crate::controller::Controller;
use crate::project_io::{ExportContent, range_ticks};

/// The time steps of the audio print of a bar.
const STEPS: usize = 16;
/// The lowest level of the audio print in dB (a full-scale sine is 0 dB).
const FLOOR_DB: f64 = -80.0;
/// The mean difference of two audio prints in dB that gives 0 % similarity.
const SCALE_DB: f64 = 24.0;
/// The range under the loudest cell of two audio prints that counts, in dB.
const RANGE_DB: f64 = 50.0;
/// The bars before a bar that its novelty and its new patterns look at.
const MEMORY: usize = 8;
/// The similarity from which two bars repeat.
const REPEAT: f64 = 0.8;
/// The repeat periods in bars.
const PERIODS: [usize; 4] = [1, 2, 4, 8];
/// The novelty in percent from which a bar without another change is a change.
const SOUND_CHANGE: f64 = 40.0;
/// The shortest stretch without a change in the answer, in bars.
const LONG_STRETCH: usize = 8;
/// The most moments in the answer.
const MAX_MOMENTS: usize = 40;

/// The audio print of a bar: the level of each critical band in each step,
/// in dB over [`FLOOR_DB`], or `None` for a silent bar.
pub(super) type Print = Option<Vec<f64>>;

/// Give the audio print of each bar of a buffer. `spans` has the start and
/// the end of each bar in seconds.
pub(super) fn prints(buffer: &AudioBuffer, spans: &[(f64, f64)]) -> Vec<Print> {
    let frames = band_power(buffer);
    if frames.is_empty() {
        return vec![None; spans.len()];
    }
    let rate = f64::from(buffer.sample_rate());
    // The frame whose center is nearest to a time in seconds.
    let frame_at = |t: f64| {
        let k = ((t * rate - FRAME as f64 / 2.0) / HOP as f64).round();
        (k.max(0.0) as usize).min(frames.len() - 1)
    };
    spans
        .iter()
        .map(|(from, to)| {
            let mut print = Vec::with_capacity(STEPS * frames[0].len());
            for s in 0..STEPS {
                let step = (to - from) / STEPS as f64;
                let (a, b) = (from + step * s as f64, from + step * (s + 1) as f64);
                let (first, last) = (frame_at(a), frame_at(b).max(frame_at(a) + 1));
                let used = &frames[first..last.min(frames.len()).max(first + 1)];
                for band in 0..frames[0].len() {
                    let power = used.iter().map(|f| f[band]).sum::<f64>() / used.len() as f64;
                    let db = if power > 0.0 {
                        10.0 * power.log10()
                    } else {
                        FLOOR_DB
                    };
                    print.push(db.max(FLOOR_DB) - FLOOR_DB);
                }
            }
            print.iter().any(|v| *v > 0.0).then_some(print)
        })
        .collect()
}

/// Give the similarity of two audio prints from 0 to 1. Cells more than
/// [`RANGE_DB`] under the loudest cell of both prints do not count: there
/// the leakage of the analysis moves with the phase of the sound.
fn audio_similarity(a: &Print, b: &Print) -> f64 {
    match (a, b) {
        (None, None) => 1.0,
        (Some(_), None) | (None, Some(_)) => 0.0,
        (Some(x), Some(y)) => {
            let top = x.iter().chain(y).fold(0.0_f64, |m, v| m.max(*v));
            let floor = top - RANGE_DB;
            let (sum, n) = x
                .iter()
                .zip(y)
                .filter(|(p, q)| **p > floor || **q > floor)
                .fold((0.0, 0_usize), |(s, n), (p, q)| {
                    (s + (p.max(floor) - q.max(floor)).abs().min(SCALE_DB), n + 1)
                });
            if n == 0 {
                1.0
            } else {
                1.0 - sum / n as f64 / SCALE_DB
            }
        }
    }
}

/// The notes of a bar: the track, the pitch and the 1/16 step of each note
/// start, sorted.
type BarNotes = Vec<(usize, u8, u16)>;

/// Give the share of the notes of two bars that both bars have, or `None`
/// if both bars have no notes.
fn midi_similarity(a: &BarNotes, b: &BarNotes) -> Option<f64> {
    if a.is_empty() && b.is_empty() {
        return None;
    }
    let both = a.iter().filter(|n| b.binary_search(n).is_ok()).count();
    Some(both as f64 / (a.len() + b.len() - both) as f64)
}

/// The bars of a range with the data of their similarity.
pub(super) struct Bars {
    prints: Vec<Print>,
    notes: Vec<BarNotes>,
}

impl Bars {
    /// Make the bars from their audio prints and the tracks of the range.
    /// Muted tracks do not count.
    pub fn new(prints: Vec<Print>, tracks: &[TrackBars]) -> Self {
        let notes = (0..prints.len())
            .map(|i| {
                let mut notes: BarNotes = tracks
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| !t.muted)
                    .flat_map(|(t, track)| {
                        track
                            .patterns
                            .get(i)
                            .into_iter()
                            .flatten()
                            .map(move |(pitch, step)| (t, *pitch, *step))
                    })
                    .collect();
                notes.sort_unstable();
                notes
            })
            .collect();
        Self { prints, notes }
    }

    /// Give the similarity of bars `i` and `j` from 0 to 1.
    fn similarity(&self, i: usize, j: usize) -> f64 {
        let audio = audio_similarity(&self.prints[i], &self.prints[j]);
        match midi_similarity(&self.notes[i], &self.notes[j]) {
            Some(midi) => (audio + midi) / 2.0,
            None => audio,
        }
    }

    /// Give the novelty of each bar in percent: 100 minus the similarity to
    /// the most similar of the 8 bars before it. The first bar has `None`.
    pub fn novelty(&self) -> Vec<Option<f64>> {
        (0..self.prints.len())
            .map(|i| {
                (1..=MEMORY.min(i))
                    .map(|k| self.similarity(i, i - k))
                    .max_by(f64::total_cmp)
                    .map(|best| (100.0 * (1.0 - best)).round())
            })
            .collect()
    }

    /// Give the repeats: the runs of bars that repeat with a period of 1,
    /// 2, 4 or 8 bars at a similarity of 80 % or more. A run that a shorter
    /// period explains for the most part does not count again.
    fn repeats(&self) -> Vec<Repeat> {
        let n = self.prints.len();
        let mut covered = vec![false; n];
        let mut found = Vec::new();
        for period in PERIODS {
            let mut i = period;
            while i < n {
                let holds =
                    |i: usize| self.prints[i].is_some() && self.similarity(i, i - period) >= REPEAT;
                if !holds(i) {
                    i += 1;
                    continue;
                }
                let (from, mut sum) = (i, 0.0);
                while i < n && holds(i) {
                    sum += self.similarity(i, i - period);
                    i += 1;
                }
                let (first, last) = (from - period, i - 1);
                let length = last - first + 1;
                let new = covered[first..=last].iter().filter(|c| !**c).count();
                if length >= (2 * period).max(4) && 2 * new >= length {
                    covered[first..=last].iter_mut().for_each(|c| *c = true);
                    found.push(Repeat {
                        first,
                        last,
                        period,
                        percent: (100.0 * sum / (i - from) as f64).round(),
                    });
                }
            }
        }
        found.sort_by_key(|r| r.first);
        found
    }
}

/// A run of bars that repeats with a period.
#[derive(Debug, Clone, PartialEq)]
struct Repeat {
    /// The index of the first and of the last bar.
    first: usize,
    last: usize,
    /// The period in bars.
    period: usize,
    /// The mean similarity in percent.
    percent: f64,
}

/// Give what each track plays in each bar of `bars` (the bar number and its
/// start and end in ticks of the project), with the MIDI notes from `start`
/// to `end` ticks.
pub(super) fn track_bars(
    project: &Project,
    tempo: f64,
    bars: &[(u64, f64, f64)],
    (start, end): (f64, f64),
) -> Vec<TrackBars> {
    let sixteenth = f64::from(TICKS_PER_QUARTER) / 4.0;
    project
        .tracks()
        .iter()
        .filter(|t| !t.clips.is_empty())
        .map(|t| {
            // All notes of the range as they play, in ticks from the range start.
            let played = merge_midi(&t.clips, start, end, tempo);
            let notes: Vec<_> = played.notes().iter().filter(|n| !n.muted).collect();
            let mut activity = Vec::with_capacity(bars.len());
            let mut patterns = Vec::with_capacity(bars.len());
            for (_, from, to) in bars {
                let (from_rel, to_rel) = (from - start, to - start);
                let mut pattern: Vec<(u8, u16)> = notes
                    .iter()
                    .filter(|n| n.start >= from_rel && n.start < to_rel)
                    .map(|n| (n.pitch, ((n.start - from_rel) / sixteenth).round() as u16))
                    .collect();
                pattern.sort_unstable();
                pattern.dedup();
                let count = notes
                    .iter()
                    .filter(|n| n.start >= from_rel && n.start < to_rel)
                    .count();
                let held = notes
                    .iter()
                    .any(|n| n.start < from_rel && n.start + n.length > from_rel);
                let audio = t.clips.iter().any(|clip| {
                    matches!(clip.content, TimelineContent::Audio(_))
                        && clip.start() < *to
                        && clip.end(tempo) > *from
                });
                activity.push(if count > 0 {
                    Activity::Notes(count)
                } else if audio {
                    Activity::Audio
                } else if held {
                    Activity::Held
                } else {
                    Activity::Rest
                });
                patterns.push(pattern);
            }
            let name = if t.channel.mute {
                format!("{} (muted)", t.name)
            } else {
                t.name.clone()
            };
            TrackBars {
                name,
                muted: t.channel.mute,
                activity,
                patterns,
            }
        })
        .collect()
}

/// Give the bars of a range: the bar number and its start and end in ticks.
pub(super) fn bars_of(c: &Controller, (start, end): (f64, f64)) -> Vec<(u64, f64, f64)> {
    let timeline = c.tempo_timeline(f64::from(rate_of(c)));
    let mut bars = Vec::new();
    let mut bar = timeline.position(start).bar;
    while timeline.bar_tick(bar) < end && bars.len() < 10_000 {
        bars.push((bar, timeline.bar_tick(bar), timeline.bar_tick(bar + 1)));
        bar += 1;
    }
    bars
}

/// Give the start and the end of each bar in the file of `clock`, in seconds.
pub(super) fn spans_of(bars: &[(u64, f64, f64)], clock: &BarClock) -> Vec<(f64, f64)> {
    bars.iter()
        .map(|(_, from, to)| (clock.seconds_at(*from), clock.seconds_at(*to)))
        .collect()
}

/// Tell if an automation lane moves from `from` to `to` ticks.
fn moves(lane: &AutomationLane, from: f64, to: f64) -> bool {
    let envelope = &lane.envelope;
    let values = [envelope.value_at(from, false), envelope.value_at(to, false)]
        .into_iter()
        .flatten()
        .chain(
            envelope
                .points()
                .iter()
                .filter(|p| p.tick > from && p.tick < to)
                .map(|p| p.value),
        );
    let (low, high) = values.fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
    high > low && high - low > 1e-4 * high.abs().max(low.abs()).max(1.0)
}

/// Give the names of the channels with an automation that moves in each bar.
fn automation_by_bar(project: &Project, bars: &[(u64, f64, f64)]) -> Vec<Vec<String>> {
    let mut owners: Vec<(&str, &[AutomationLane])> = project
        .tracks()
        .iter()
        .map(|t| (t.name.as_str(), t.automation.as_slice()))
        .collect();
    owners.extend(
        project
            .returns()
            .iter()
            .map(|r| (r.name.as_str(), r.automation.as_slice())),
    );
    owners.push(("Master", project.song().master_automation.as_slice()));
    bars.iter()
        .map(|(_, from, to)| {
            owners
                .iter()
                .filter(|(_, lanes)| lanes.iter().any(|l| moves(l, *from, *to)))
                .map(|(name, _)| (*name).to_owned())
                .collect()
        })
        .collect()
}

/// Give the changes of each bar for people. The first bar has none.
fn changes(
    tracks: &[TrackBars],
    automation: &[Vec<String>],
    novelty: &[Option<f64>],
) -> Vec<Vec<String>> {
    (0..novelty.len())
        .map(|i| {
            if i == 0 {
                return Vec::new();
            }
            let mut what = Vec::new();
            for track in tracks.iter().filter(|t| !t.muted) {
                let state = |k: usize| (track.activity[k] != Activity::Rest, &track.patterns[k]);
                // A state of the bars before (a part that plays every other
                // bar, a fill every 8 bars) is a repeat, not a change.
                let (now, before) = (state(i), state(i - 1));
                if now == before || (i.saturating_sub(MEMORY)..i - 1).any(|k| state(k) == now) {
                    continue;
                }
                what.push(match (now.0, before.0) {
                    (true, false) => format!("{} comes in", track.name),
                    (false, _) => format!("{} stops", track.name),
                    (true, true) => format!("{}: new pattern", track.name),
                });
            }
            if !automation[i].is_empty() {
                what.push(format!("automation of {}", automation[i].join(", ")));
            }
            if what.is_empty() && novelty[i].is_some_and(|n| n >= SOUND_CHANGE) {
                what.push("the sound changes".to_owned());
            }
            what
        })
        .collect()
}

/// Give the stretches without a change: the index of the first and of the
/// last bar of each stretch, in order.
fn stretches(changes: &[Vec<String>]) -> Vec<(usize, usize)> {
    let starts: Vec<usize> = (0..changes.len())
        .filter(|i| *i == 0 || !changes[*i].is_empty())
        .collect();
    starts
        .iter()
        .enumerate()
        .map(|(k, first)| (*first, starts.get(k + 1).map_or(changes.len(), |n| *n) - 1))
        .collect()
}

/// Give a bar range for people, for example `bars 41-56` or `bar 7`.
fn bars_text(numbers: &[u64], first: usize, last: usize) -> String {
    if first == last {
        format!("bar {}", numbers[first])
    } else {
        format!("bars {}-{}", numbers[first], numbers[last])
    }
}

/// Give the text of a repeat for people.
fn repeat_text(r: &Repeat, numbers: &[u64]) -> String {
    let every = if r.period == 1 {
        "every bar".to_owned()
    } else {
        format!("every {} bars", r.period)
    };
    format!(
        "{} repeat {every} at {} %",
        bars_text(numbers, r.first, r.last),
        r.percent
    )
}

/// Prepare `repetition_check`: render the mix and find the bars that
/// repeat, the stretches without a change, the moments that bring something
/// new and the novelty of each bar.
///
/// # Errors
///
/// Gives a message for an incorrect input or a render that is too long.
pub fn repetition_check(c: &mut Controller, args: RepetitionArgs) -> Result<Task, String> {
    let (range, range_name) = range_of(args.range.as_deref())?;
    crate::mcp::ears::request::check_render_length(c, range, ExportContent::Mix, 0.0)?;
    let (start, end) = range_ticks(c.project(), c.settings(), range);
    if end <= start {
        return Err("The range is empty: the arrangement has no clips.".into());
    }
    let bars = bars_of(c, (start, end));
    let tracks = track_bars(c.project(), c.settings().tempo, &bars, (start, end));
    let automation = automation_by_bar(c.project(), &bars);
    let clock = clock_at(c, start);
    c.store_plugin_states();
    let dir = cache_folder(c)?;
    let export = cached_export(c, &dir, c.project().clone(), *c.settings(), range, 0.0);
    let options = c.import_options(rate_of(c));
    let image = args.image.unwrap_or(true);
    let (width, _) = size_of(args.image_width, None);
    Ok(Box::new(move || {
        let summary = export()?;
        let file = summary.files.first().ok_or("The render gave no file.")?;
        let buffer = analysis::read_file(file, &options)?;
        let spans = spans_of(&bars, &clock);
        let similar = Bars::new(prints(&buffer, &spans), &tracks);
        let novelty = similar.novelty();
        let repeats = similar.repeats();
        let changes = changes(&tracks, &automation, &novelty);
        let numbers: Vec<u64> = bars.iter().map(|(b, ..)| *b).collect();
        let sections: Vec<Option<&str>> = spans
            .iter()
            .map(|(from, _)| clock.section(from.max(0.0)))
            .collect();
        let value = answer(
            &numbers,
            &sections,
            &novelty,
            &repeats,
            &changes,
            &range_name,
        );
        let mut pictures = Pictures::new();
        if image {
            let labelled: Vec<(u64, Option<&str>)> = numbers
                .iter()
                .copied()
                .zip(sections.iter().copied())
                .collect();
            pictures.push((
                "repetition".to_owned(),
                picture(&labelled, &novelty, &repeats, &changes, width, &range_name).png()?,
            ));
        }
        Ok((value, pictures))
    }))
}

/// Give the answer of `repetition_check`.
fn answer(
    numbers: &[u64],
    sections: &[Option<&str>],
    novelty: &[Option<f64>],
    repeats: &[Repeat],
    changes: &[Vec<String>],
    range: &str,
) -> Value {
    let mut table = String::from("bar | section | novelty % | changes\n");
    for (i, bar) in numbers.iter().enumerate() {
        table.push_str(&format!(
            "{bar} | {} | {} | {}\n",
            sections[i].unwrap_or("-"),
            novelty[i].map_or("-".to_owned(), |n| n.to_string()),
            changes[i].join(", ")
        ));
    }
    let stretches = stretches(changes);
    let mut long: Vec<&(usize, usize)> = stretches
        .iter()
        .filter(|(a, b)| b - a + 1 >= LONG_STRETCH)
        .collect();
    long.sort_by_key(|(a, b)| std::cmp::Reverse(b - a));
    let longest = stretches
        .iter()
        .max_by_key(|(a, b)| (b - a, std::cmp::Reverse(*a)));
    let moments: Vec<Value> = changes
        .iter()
        .enumerate()
        .filter(|(_, what)| !what.is_empty())
        .take(MAX_MOMENTS)
        .map(|(i, what)| {
            json!({
                "bar": numbers[i],
                "section": sections[i],
                "novelty_percent": novelty[i],
                "what": what,
            })
        })
        .collect();
    let mut summary = Vec::new();
    if let Some(r) = repeats.iter().max_by_key(|r| r.last - r.first) {
        summary.push(format!("{}.", capital(&repeat_text(r, numbers))));
    } else {
        summary.push("No bars repeat for long.".to_owned());
    }
    if let Some((a, b)) = longest {
        let length = b - a + 1;
        let place = bars_text(numbers, *a, *b);
        summary.push(if length >= LONG_STRETCH {
            format!("Nothing changes for {length} bars ({place}).")
        } else {
            format!("The longest stretch without a change: {length} bars ({place}).")
        });
    }
    let count = changes.iter().filter(|c| !c.is_empty()).count();
    summary.push(format!("{count} bars bring a change."));
    json!({
        "range": range,
        "summary": summary.join(" "),
        "repeats": repeats
            .iter()
            .map(|r| json!({
                "first_bar": numbers[r.first],
                "last_bar": numbers[r.last],
                "period_bars": r.period,
                "similarity_percent": r.percent,
                "text": repeat_text(r, numbers),
            }))
            .collect::<Vec<_>>(),
        "longest_stretch": longest.map(|(a, b)| json!({
            "first_bar": numbers[*a],
            "last_bar": numbers[*b],
            "bars": b - a + 1,
        })),
        "long_stretches": long
            .iter()
            .map(|(a, b)| json!({ "first_bar": numbers[*a], "last_bar": numbers[*b], "bars": b - a + 1 }))
            .collect::<Vec<_>>(),
        "moments": moments,
        "novelty": numbers
            .iter()
            .zip(novelty)
            .map(|(bar, n)| json!({ "bar": bar, "percent": n }))
            .collect::<Vec<_>>(),
        "table": table,
        "note": "The similarity of two bars is the mean of the audio similarity (the level of \
                 24 critical bands in 16 steps of the bar, a mean difference of 24 dB is 0 %) \
                 and the MIDI similarity (the share of the same notes on the same 1/16 steps). \
                 Bars without notes use the audio alone. A repeat is a run of bars with 80 % or \
                 more against the bar one period before. The novelty of a bar is 100 % minus \
                 its similarity to the most similar of the 8 bars before it. A change is a \
                 part that comes in, stops or plays a new note pattern when it did not play so \
                 in one of the 8 bars before, an automation that moves, or a novelty of 40 % \
                 or more.",
    })
}

/// Give a text with a capital first letter.
fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// The color of the novelty row.
pub(super) const NOVELTY_COLOR: [u8; 3] = [120, 200, 250];

/// Draw the picture of `repetition_check` with the columns of the song map:
/// the novelty of each bar, the repeats, the long stretches without a
/// change and the bars with a change.
fn picture(
    bars: &[(u64, Option<&str>)],
    novelty: &[Option<f64>],
    repeats: &[Repeat],
    changes: &[Vec<String>],
    width: usize,
    range: &str,
) -> super::pictures::Canvas {
    let row = Row {
        label: "New %",
        values: novelty.iter().map(|n| n.map(|n| n / 100.0)).collect(),
        color: NOVELTY_COLOR,
    };
    let repeat_spans = repeats
        .iter()
        .map(|r| Span {
            bars: (r.first, r.last),
            label: format!("x{} {}%", r.period, r.percent),
            color: [120, 220, 120],
        })
        .collect();
    let still = stretches(changes)
        .into_iter()
        .filter(|(a, b)| b - a + 1 >= LONG_STRETCH)
        .map(|(a, b)| Span {
            bars: (a, b),
            label: format!("{} bars", b - a + 1),
            color: [240, 110, 110],
        })
        .collect();
    let marks = changes
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.is_empty())
        .map(|(i, _)| Span {
            bars: (i, i),
            label: String::new(),
            color: [250, 210, 60],
        })
        .collect();
    bar_picture(
        bars,
        &[(row, 90)],
        &[
            ("Repeats", repeat_spans),
            ("No change", still),
            ("Changes", marks),
        ],
        width,
        &format!("Repetition and novelty - {range}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A print with the level `db` over the floor in all cells, or `None` for 0.
    fn flat(db: f64) -> Print {
        (db > 0.0).then(|| vec![db; STEPS * 24])
    }

    fn track(name: &str, activity: Vec<Activity>, patterns: Vec<Vec<(u8, u16)>>) -> TrackBars {
        TrackBars {
            name: name.into(),
            muted: false,
            activity,
            patterns,
        }
    }

    #[test]
    fn a_two_bar_loop_repeats_every_two_bars() {
        let a = vec![(36, 0), (36, 8)];
        let b = vec![(36, 0), (38, 4), (36, 12)];
        let patterns: Vec<Vec<(u8, u16)>> = (0..12)
            .map(|i| if i % 2 == 0 { a.clone() } else { b.clone() })
            .collect();
        let drums = track("Drums", vec![Activity::Notes(2); 12], patterns);
        let prints = (0..12)
            .map(|i| flat(if i % 2 == 0 { 50.0 } else { 30.0 }))
            .collect();
        let bars = Bars::new(prints, std::slice::from_ref(&drums));
        let repeats = bars.repeats();
        assert_eq!(repeats.len(), 1, "{repeats:?}");
        assert_eq!(
            (repeats[0].first, repeats[0].last, repeats[0].period),
            (0, 11, 2)
        );
        let numbers: Vec<u64> = (41..53).collect();
        assert_eq!(
            repeat_text(&repeats[0], &numbers),
            "bars 41-52 repeat every 2 bars at 100 %"
        );
        // Only the second bar is new: then each bar repeats one of the 8 before.
        let novelty = bars.novelty();
        assert_eq!(novelty[0], None);
        assert!(novelty[1].unwrap() > 50.0, "{novelty:?}");
        assert!(novelty[2..].iter().all(|n| *n == Some(0.0)), "{novelty:?}");
        let changes = changes(
            std::slice::from_ref(&drums),
            &vec![Vec::new(); 12],
            &novelty,
        );
        assert_eq!(changes[1], vec!["Drums: new pattern"]);
        assert!(changes[2..].iter().all(Vec::is_empty), "{changes:?}");
        assert_eq!(stretches(&changes), vec![(0, 0), (1, 11)]);
    }

    #[test]
    fn a_part_that_comes_in_is_a_change_and_ends_a_stretch() {
        let mut activity = vec![Activity::Rest; 20];
        activity[16..].iter_mut().for_each(|a| *a = Activity::Audio);
        let pad = track("Pad", activity, vec![Vec::new(); 20]);
        let prints: Vec<Print> = (0..20)
            .map(|i| flat(if i < 16 { 40.0 } else { 60.0 }))
            .collect();
        let bars = Bars::new(prints, std::slice::from_ref(&pad));
        let novelty = bars.novelty();
        assert_eq!(novelty[16], Some(83.0), "{novelty:?}");
        let mut automation = vec![Vec::new(); 20];
        automation[18] = vec!["Pad".to_owned()];
        let changes = changes(std::slice::from_ref(&pad), &automation, &novelty);
        assert_eq!(changes[16], vec!["Pad comes in"]);
        assert_eq!(changes[18], vec!["automation of Pad"]);
        let numbers: Vec<u64> = (1..21).collect();
        let value = answer(
            &numbers,
            &[None; 20],
            &novelty,
            &bars.repeats(),
            &changes,
            "all",
        );
        let summary = value["summary"].as_str().unwrap();
        assert!(summary.contains("Nothing changes for 16 bars"), "{summary}");
        assert_eq!(value["longest_stretch"]["last_bar"], 16, "{value}");
        assert_eq!(value["moments"].as_array().unwrap().len(), 2, "{value}");
    }

    #[test]
    fn audio_prints_tell_a_change_of_sound() {
        let rate = 48_000_u32;
        // Three seconds of a low tone, then three seconds of a high tone.
        let signal: Vec<f32> = (0..rate as usize * 6)
            .map(|i| {
                let t = i as f32 / rate as f32;
                let hz = if t < 3.0 { 100.0 } else { 3_000.0 };
                0.5 * (std::f32::consts::TAU * hz * t).sin()
            })
            .collect();
        let buffer = AudioBuffer::new(rate, vec![signal]);
        // The frames near the change hear both tones: the bars keep away from it.
        let p = prints(&buffer, &[(0.0, 1.0), (1.0, 2.0), (3.5, 4.5), (4.5, 5.5)]);
        assert!(audio_similarity(&p[0], &p[1]) > 0.95);
        assert!(audio_similarity(&p[1], &p[2]) < 0.5);
        assert!(audio_similarity(&p[2], &p[3]) > 0.95);
    }
}
