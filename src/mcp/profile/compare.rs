//! The tool `profile_compare`: the song against a profile.

use crate::mcp::numbers::r1;
use serde_json::{Value, json};

use super::Kind;
use super::measure::{Measured, measure};
use super::picture::picture;
use super::store::{Profile, Stat, load, profile_folder};
use crate::controller::Controller;
use crate::mcp::analysis;
use crate::mcp::ears::request::check_render_length;
use crate::mcp::ears::{
    Pictures, Task, cache_folder, cached_export, clock_at, range_of, rate_of, size_of,
};
use crate::mcp::hearing::BarClock;
use crate::mcp::tools::references::ProfileCompareArgs;
use crate::project_io::{ExportContent, range_ticks};

/// The weight of the score of a value of the whole song against a value of a section.
const GLOBAL_WEIGHT: f64 = 0.8;

/// The scores of a section that the song does not have and of a section
/// that most references do not have: the form comes before the values.
const MISSING_SCORE: f64 = 1_000.0;

const EXTRA_SCORE: f64 = 500.0;

/// What one measure is: the words and the hints for a higher and a lower
/// song value, the units and the smallest difference that counts.
struct Measure {
    name: String,
    unit: &'static str,
    diff_unit: &'static str,
    floor: f64,
    more: String,
    less: String,
    hint_more: String,
    hint_less: String,
    /// The value under which the sound is too quiet to hear, or `None`: a
    /// value under it in the song and in all references is no difference.
    quiet_below: Option<f64>,
}

impl Measure {
    /// Make a measure. `units` has the unit of the value and of a difference. `words` tells a
    /// song that has more and one that has less than the references, `hints` what to do then.
    fn new(
        name: &str,
        units: (&'static str, &'static str),
        floor: f64,
        words: (&str, &str),
        hints: (&str, &str),
    ) -> Self {
        Self {
            name: name.to_owned(),
            unit: units.0,
            diff_unit: units.1,
            floor,
            more: words.0.to_owned(),
            less: words.1.to_owned(),
            hint_more: hints.0.to_owned(),
            hint_less: hints.1.to_owned(),
            quiet_below: None,
        }
    }

    fn loudness() -> Self {
        Self::new(
            "loudness",
            ("LUFS", "LU"),
            1.0,
            ("louder", "quieter"),
            (
                "lower the level (the master limiter gain for the whole song, the track volumes for one section)",
                "raise the level (the master limiter gain for the whole song, the track volumes for one section)",
            ),
        )
    }

    fn range() -> Self {
        Self::new(
            "loudness range",
            ("LU", "LU"),
            1.0,
            ("more loudness range", "less loudness range"),
            (
                "compress more, or make the quiet and the loud bars closer",
                "compress and limit less, or give the bars more contrast",
            ),
        )
    }

    fn true_peak() -> Self {
        Self::new(
            "true peak",
            ("dBTP", "dB"),
            2.0,
            ("a higher true peak", "a lower true peak"),
            (
                "lower the ceiling of the master limiter",
                "the master limiter can let more peak through",
            ),
        )
    }

    fn tempo() -> Self {
        Self::new(
            "tempo",
            ("BPM", "BPM"),
            3.0,
            ("faster", "slower"),
            ("a slower tempo", "a faster tempo"),
        )
    }

    fn share() -> Self {
        Self::new(
            "share of the length",
            ("%", "points"),
            10.0,
            ("longer", "shorter"),
            ("make this section shorter", "make this section longer"),
        )
    }

    fn punch() -> Self {
        Self::new(
            "punch",
            ("dB", "dB"),
            1.0,
            ("more punch", "less punch"),
            (
                "softer drum attacks, or more compression of the drums",
                "a slower compressor attack or a transient shaper on the drums, less limiting of the mix",
            ),
        )
    }

    fn events() -> Self {
        Self::new(
            "events per second",
            ("/s", "/s"),
            0.5,
            ("busier", "sparser"),
            (
                "fewer hits and notes (hats, percussion, fast patterns)",
                "more hits and notes (hats, percussion, a faster pattern)",
            ),
        )
    }

    fn width(band: &str) -> Self {
        let narrow = if band.starts_with("low") {
            "make the bass and the kick mono under 150 Hz".to_owned()
        } else {
            format!("less stereo spread at {band} (unison spread, chorus, width)")
        };
        Self {
            hint_more: narrow,
            ..Self::new(
                &format!("width {band}"),
                ("%", "points"),
                3.0,
                (&format!("wider at {band}"), &format!("narrower at {band}")),
                (
                    "",
                    &format!(
                        "more stereo spread at {band} (unison spread, chorus, width, panning)"
                    ),
                ),
            )
        }
    }

    fn tone(band: &str) -> Self {
        Self {
            // A band 30 dB under the middle of the spectrum is masked by it.
            quiet_below: Some(-30.0),
            ..Self::new(
                &format!("tone {band}"),
                ("dB", "dB"),
                1.5,
                (&format!("more {band}"), &format!("less {band}")),
                (
                    &format!("cut {band} with an EQ, or a darker or thinner sound there"),
                    &format!("boost {band} with an EQ, or a sound with more energy there"),
                ),
            )
        }
    }
}

/// One value of the song against the references.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Row {
    /// The section, or `None` for the whole song.
    pub(super) section: Option<Kind>,
    pub(super) measure: String,
    unit: &'static str,
    song: Option<f64>,
    stat: Option<Stat>,
    /// The size of the difference: the distance to the mean of the
    /// references in their half range (at least the floor of the measure),
    /// times the share of the references with the section.
    pub(super) score: f64,
    /// Tells if the value is a difference to report.
    pub(super) differs: bool,
    pub(super) text: String,
    hint: String,
}

impl Row {
    /// Give the row of a value of the song against the stat of the references.
    fn of(section: Option<Kind>, m: &Measure, song: f64, stat: Stat) -> Self {
        let difference = song - stat.mean;
        let outside = song < stat.min || song > stat.max;
        let heard = m.quiet_below.is_none_or(|q| song.max(stat.max) >= q);
        let differs = outside && heard && difference.abs() >= m.floor;
        let higher = difference > 0.0;
        let place = section.map_or("Song", Kind::title);
        let references = if stat.min == stat.max {
            format!("the reference {}", stat.min)
        } else {
            format!("the references {} to {}", stat.min, stat.max)
        };
        let text = format!(
            "{place}: {} by {} {} than the mean of the references (the song {song} {}, {references} {}).",
            if higher { &m.more } else { &m.less },
            r1(difference.abs()),
            m.diff_unit,
            m.unit,
            m.unit
        );
        Self {
            section,
            measure: m.name.clone(),
            unit: m.unit,
            song: Some(song),
            stat: Some(stat),
            // A value of a section also says where: it comes before the same
            // difference of the whole song.
            score: difference.abs() / m.floor.max((stat.max - stat.min) / 2.0)
                * if section.is_some() {
                    1.0
                } else {
                    GLOBAL_WEIGHT
                },
            differs,
            text,
            hint: (if higher { &m.hint_more } else { &m.hint_less }).clone(),
        }
    }

    /// Give the row of a section that only the song or only most references have.
    fn missing(kind: Kind, references: usize, total: usize, in_song: bool) -> Self {
        let (text, hint, score) = if in_song {
            (
                format!(
                    "{}: the song has one, only {references} of {total} references have one.",
                    kind.title()
                ),
                "most references do not have this kind of section".to_owned(),
                EXTRA_SCORE,
            )
        } else {
            (
                format!(
                    "{}: the song has none, {references} of {total} references have one.",
                    kind.title()
                ),
                kind.add_hint().to_owned(),
                MISSING_SCORE,
            )
        };
        Self {
            section: Some(kind),
            measure: "section".to_owned(),
            unit: "",
            song: None,
            stat: None,
            score,
            differs: true,
            text,
            hint,
        }
    }

    /// Give the row as JSON.
    fn json(&self) -> Value {
        json!({
            "section": self.section.map_or(json!("song"), |k| json!(k)),
            "measure": self.measure,
            "song": self.song,
            "references_mean": self.stat.map(|s| s.mean),
            "references_min": self.stat.map(|s| s.min),
            "references_max": self.stat.map(|s| s.max),
            "difference": self.song.zip(self.stat).map(|(v, s)| r1(v - s.mean)),
            "unit": self.unit,
            "text": self.text,
            "hint": self.hint,
        })
    }
}

/// Give the rows of a song against a profile. `tempo` is the tempo of the
/// song in BPM: its half or double counts when it is nearer to the
/// references (a detected tempo can be a half or a double).
pub(super) fn compare(profile: &Profile, song: &Measured, tempo: f64) -> Vec<Row> {
    let mut rows = vec![
        Row::of(
            None,
            &Measure::loudness(),
            song.loudness_lufs,
            profile.loudness_lufs,
        ),
        Row::of(
            None,
            &Measure::range(),
            song.loudness_range_lu,
            profile.loudness_range_lu,
        ),
        Row::of(
            None,
            &Measure::true_peak(),
            song.true_peak_dbtp,
            profile.true_peak_dbtp,
        ),
    ];
    if let Some(stat) = profile.tempo_bpm {
        let nearest = [tempo, tempo / 2.0, tempo * 2.0]
            .into_iter()
            .min_by(|a, b| (a - stat.mean).abs().total_cmp(&(b - stat.mean).abs()))
            .unwrap_or(tempo);
        rows.push(Row::of(None, &Measure::tempo(), r1(nearest), stat));
    }
    let total = profile.references.len();
    for kind in Kind::ALL {
        let section = profile.section(kind);
        let common = section.is_some_and(|s| 2 * s.references >= total);
        let (Some(s), Some(n)) = (section, song.numbers(kind)) else {
            match (song.numbers(kind).is_some(), common) {
                (true, false) => rows.push(Row::missing(kind, 0, total, true)),
                (false, true) => rows.push(Row::missing(
                    kind,
                    section.map_or(0, |s| s.references),
                    total,
                    false,
                )),
                _ => {}
            }
            continue;
        };
        if !common {
            rows.push(Row::missing(kind, s.references, total, true));
        }
        let (k, from) = (Some(kind), rows.len());
        rows.push(Row::of(
            k,
            &Measure::loudness(),
            n.loudness_lufs,
            s.loudness_lufs,
        ));
        rows.push(Row::of(
            k,
            &Measure::range(),
            n.loudness_range_lu,
            s.loudness_range_lu,
        ));
        rows.push(Row::of(
            k,
            &Measure::share(),
            n.share_percent,
            s.share_percent,
        ));
        if let (Some(value), Some(stat)) = (n.punch_db, s.punch_db) {
            rows.push(Row::of(k, &Measure::punch(), value, stat));
        }
        rows.push(Row::of(
            k,
            &Measure::events(),
            n.events_per_second,
            s.events_per_second,
        ));
        for named in &s.width_percent {
            if let Some((_, value)) = n.width_percent.iter().find(|(b, _)| *b == named.name) {
                rows.push(Row::of(k, &Measure::width(&named.name), *value, named.stat));
            }
        }
        for named in &s.bands_db {
            if let Some((_, value)) = n.bands_db.iter().find(|(b, _)| *b == named.name) {
                rows.push(Row::of(k, &Measure::tone(&named.name), *value, named.stat));
            }
        }
        // A value of fewer references says less about the style.
        let weight = s.references as f64 / total as f64;
        for row in &mut rows[from..] {
            row.score *= weight;
        }
    }
    rows
}

/// Prepare `profile_compare`: render the song (from the render cache), measure
/// it like the references and compare it with the profile.
///
/// # Errors
///
/// Gives a message for an unknown profile, an incorrect range or a render
/// that is too long.
pub fn profile_compare(c: &mut Controller, args: &ProfileCompareArgs) -> Result<Task, String> {
    let profile = load(&profile_folder(), &args.profile)?;
    let (range, range_name) = range_of(args.range.as_deref())?;
    check_render_length(c, range, ExportContent::Mix, 0.0)?;
    let (start, end) = range_ticks(c.project(), c.settings(), range);
    if end <= start {
        return Err("The range is empty: the arrangement has no clips.".into());
    }
    c.store_plugin_states();
    let dir = cache_folder(c)?;
    let export = cached_export(c, &dir, c.project().clone(), *c.settings(), range, 0.0);
    let options = c.import_options(rate_of(c));
    let clock = clock_at(c, start);
    let tempo = c.settings().tempo;
    let image = args.image.unwrap_or(true);
    let (width, _) = size_of(args.image_width, None);
    Ok(Box::new(move || {
        let summary = export()?;
        let file = summary.files.first().ok_or("The render gave no file.")?;
        let buffer = analysis::read_file(file, &options)?;
        let song = measure(&buffer, &clock);
        if song.runs.is_empty() {
            return Err(format!(
                "The song is silent in {range_name}: nothing to compare."
            ));
        }
        let rows = compare(&profile, &song, tempo);
        let mut pictures = Pictures::new();
        if image {
            pictures.push(("profile".to_owned(), picture(&profile, &song, width).png()?));
        }
        Ok((
            compare_answer(&profile, &song, &clock, &rows, tempo, &range_name),
            pictures,
        ))
    }))
}

/// Give the answer of `profile_compare`.
fn compare_answer(
    profile: &Profile,
    song: &Measured,
    clock: &BarClock,
    rows: &[Row],
    tempo: f64,
    range: &str,
) -> Value {
    let mut differences: Vec<&Row> = rows.iter().filter(|r| r.differs).collect();
    differences.sort_by(|a, b| b.score.total_cmp(&a.score));
    let n = profile.references.len();
    let summary = if differences.is_empty() {
        format!(
            "The song is in the range of the {n} references of `{}` in all measured values.",
            profile.name
        )
    } else {
        let first: Vec<&str> = differences
            .iter()
            .take(3)
            .map(|r| r.text.trim_end_matches('.'))
            .collect();
        format!(
            "Against `{}` ({n} references) the song has {} differences, the biggest first: {}.",
            profile.name,
            differences.len(),
            first.join("; ")
        )
    };
    let mut table = String::from("section | measure | song | references | difference\n");
    for row in rows.iter().filter(|r| r.song.is_some()) {
        let (Some(value), Some(stat)) = (row.song, row.stat) else {
            continue;
        };
        table.push_str(&format!(
            "{} | {} | {value} {} | {} to {} | {:+}{}\n",
            row.section.map_or("song", |k| k.title()),
            row.measure,
            row.unit,
            stat.min,
            stat.max,
            r1(value - stat.mean),
            if row.differs { " *" } else { "" },
        ));
    }
    let sections: Vec<Value> = song
        .runs
        .iter()
        .map(|(kind, a, b)| {
            let (from, to) = song.span(*a, *b);
            let mut locators: Vec<&str> = Vec::new();
            for bar in &song.bars[*a..=*b] {
                if let Some(name) = clock.section(bar.1)
                    && !locators.contains(&name)
                {
                    locators.push(name);
                }
            }
            json!({
                "kind": kind,
                "bars": format!("{}-{}", song.bars[*a].0, song.bars[*b].0),
                "from_seconds": r1(from),
                "to_seconds": r1(to),
                "locators": locators,
            })
        })
        .collect();
    json!({
        "summary": summary,
        "profile": profile.name,
        "references": n,
        "range": range,
        "song": {
            "seconds": r1(song.seconds),
            "tempo_bpm": tempo,
            "loudness_lufs": song.loudness_lufs,
            "loudness_range_lu": song.loudness_range_lu,
            "true_peak_dbtp": song.true_peak_dbtp,
            "sections": sections,
        },
        "differences": differences.iter().map(|r| r.json()).collect::<Vec<_>>(),
        "table": table,
        "note": "The sections come from the loudness of the bars, in the same way for the song \
                 and the references: the loud bars (at most 3 LU under the 90th percentile) are \
                 the drops, the quiet bars before the first drop are the intro, after the last \
                 drop the outro, and between two drops a break. A run of fewer than 4 bars joins \
                 the bars around it. A difference is a value outside the range of the references \
                 and at least a small step (1 LU, 1.5 dB of tone, 3 points of width) from their \
                 mean. The tone values have their mean from 250 Hz to 4 kHz at 0 dB, so they \
                 compare the balance, not the loudness. A band more than 30 dB under that mean \
                 in the song and in all references is too quiet to hear and is no difference. \
                 The missing sections come first. A value of a section comes before the same \
                 difference of the whole song, and a section of few references counts less. The rows with * in the table are the \
                 differences.",
    })
}
