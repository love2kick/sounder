//! Genre profiles from the reference tracks of the user: `profile_build` and
//! `profile_compare`.
//!
//! "Make it sound more like the references" needs numbers. `profile_build`
//! measures 3 to 10 audio files of the user section by section and keeps
//! the ranges of the values in a small JSON file in the agent folder of
//! Sounder. The audio is not copied and does not leave the computer.
//! `profile_compare` renders the song, measures it in the same way and gives
//! the values outside the ranges of the references, the biggest first.
//!
//! The sections come from the loudness of the bars, in the same way for the
//! references and for the song: the loud parts are the drops, the quiet part
//! before the first drop is the intro, the quiet part after the last drop is
//! the outro, and a quiet part between two drops is a break.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sounder_core::buffer::AudioBuffer;
use sounder_core::time::TimeSignature;
use sounder_dsp::analysis::integrated_loudness;
use sounder_dsp::loudness::LoudnessMeter;
use sounder_dsp::onset;
use sounder_model::SongModel;

use super::agent::{check_render_length, unix_seconds};
use super::analysis;
use super::checks::{self, broad_bands, mono, tilt};
use super::ears::{
    Pictures, Task, cache_folder, cached_export, clock_at, range_of, rate_of, size_of,
};
use super::hearing::{self, BarClock};
use super::paths::agent_dir;
use super::pictures::{Canvas, GRID, Rgb, TEXT};
use super::rhythm;
use super::tools::ProfileCompareArgs;
use crate::controller::Controller;
use crate::project_io::{ExportContent, range_ticks};

/// The folder of the profiles in the agent folder of Sounder.
const PROFILE_FOLDER: &str = "Profiles";
/// The format version of a profile file.
const FORMAT: u32 = 1;
/// The fewest and the most reference files of a profile.
const REFERENCES: (usize, usize) = (3, 10);
/// The longest profile name in characters.
const MAX_NAME: usize = 64;
/// A bar under this loudness in LUFS is silent.
const SILENT_LUFS: f64 = -50.0;
/// A bar at most this many LU under the loud bars (the 90th percentile) is loud.
const LOUD_GAP_LU: f64 = 3.0;
/// The shortest section in bars: a shorter run of loud or quiet bars joins
/// the bars around it.
const MIN_RUN_BARS: usize = 4;
/// The tempo of the bar grid of a reference without a clear beat.
const DEFAULT_BPM: f64 = 120.0;
/// The level of silence in dB.
const SILENCE_DB: f64 = -120.0;
/// The height of each panel of the picture in pixels.
const PANEL_HEIGHT: usize = 300;
/// The weight of the score of a value of the whole song against a value of a section.
const GLOBAL_WEIGHT: f64 = 0.8;
/// The scores of a section that the song does not have and of a section
/// that most references do not have: the form comes before the values.
const MISSING_SCORE: f64 = 1_000.0;
const EXTRA_SCORE: f64 = 500.0;
/// The color of the song in the picture.
const SONG_COLOR: Rgb = [255, 150, 40];

/// The kind of a section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// The quiet part before the first loud part.
    Intro,
    /// A loud part (a drop or a chorus).
    Drop,
    /// A quiet part between two loud parts.
    Break,
    /// The quiet part after the last loud part.
    Outro,
}

impl Kind {
    /// All kinds in the order of the answers.
    const ALL: [Self; 4] = [Self::Intro, Self::Drop, Self::Break, Self::Outro];

    /// The name with a capital letter, for the texts.
    fn title(self) -> &'static str {
        match self {
            Self::Intro => "Intro",
            Self::Drop => "Drop",
            Self::Break => "Break",
            Self::Outro => "Outro",
        }
    }

    /// The color of the boxes of the section in the picture.
    fn color(self) -> Rgb {
        match self {
            Self::Intro => [40, 60, 95],
            Self::Drop => [95, 45, 45],
            Self::Break => [40, 85, 60],
            Self::Outro => [75, 60, 95],
        }
    }

    /// What a song without this section can do.
    fn add_hint(self) -> &'static str {
        match self {
            Self::Intro => "start with a quieter part before the first loud part",
            Self::Drop => "make one part clearly louder than the rest (drums and bass in)",
            Self::Break => "add a quieter part between two loud parts",
            Self::Outro => "end with a quieter part after the last loud part",
        }
    }
}

/// The lowest, the mean and the highest value of the references.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Stat {
    /// The mean value.
    pub mean: f64,
    /// The lowest value.
    pub min: f64,
    /// The highest value.
    pub max: f64,
}

impl Stat {
    /// Give the stat of values, or `None` for no value.
    fn of(values: impl IntoIterator<Item = f64>) -> Option<Self> {
        let values: Vec<f64> = values.into_iter().collect();
        if values.is_empty() {
            return None;
        }
        let (min, max) = values
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        Some(Self {
            mean: r1(values.iter().sum::<f64>() / values.len() as f64),
            min: r1(min),
            max: r1(max),
        })
    }
}

/// A stat with a name, for example of one band.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Named {
    /// The name of the band.
    pub name: String,
    /// The values of the references.
    #[serde(flatten)]
    pub stat: Stat,
}

/// The stat of one third-octave band of the tone curve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tone {
    /// The center frequency in Hz.
    pub hz: f64,
    /// The level in dB without the loudness (see [`tilt`]).
    #[serde(flatten)]
    pub stat: Stat,
}

/// The values of one kind of section over the references that have it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionProfile {
    /// The kind of the section.
    pub kind: Kind,
    /// The number of references with this kind of section.
    pub references: usize,
    /// The share of the length of the sound in percent.
    pub share_percent: Stat,
    /// The integrated loudness in LUFS.
    pub loudness_lufs: Stat,
    /// The loudness range in LU.
    pub loudness_range_lu: Stat,
    /// The mean punch of the hits in dB (the first 30 ms against the body),
    /// or `None` without hits.
    pub punch_db: Option<Stat>,
    /// The hits (transients) per second.
    pub events_per_second: Stat,
    /// The side energy in percent in 3 bands.
    pub width_percent: Vec<Named>,
    /// The tone balance in 7 bands in dB, without the loudness.
    pub bands_db: Vec<Named>,
    /// The tone balance in 31 third-octave bands in dB, without the loudness.
    pub tone_db: Vec<Tone>,
}

/// One reference file of a profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reference {
    /// The file name (not the full path).
    pub file: String,
    /// The length in seconds.
    pub seconds: f64,
    /// The detected tempo in BPM, or `None` without a clear beat.
    pub tempo_bpm: Option<f64>,
    /// The integrated loudness in LUFS.
    pub loudness_lufs: f64,
    /// The sections with their times, for example `drop 32-64 s`.
    pub sections: Vec<String>,
}

/// A genre profile: the ranges of the values of the references.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    /// The format version of the file.
    pub format: u32,
    /// The name of the profile.
    pub name: String,
    /// The time of the build in Unix seconds.
    pub made: u64,
    /// The reference files.
    pub references: Vec<Reference>,
    /// The detected tempo in BPM, or `None` if no reference has a clear beat.
    pub tempo_bpm: Option<Stat>,
    /// The integrated loudness of the whole files in LUFS.
    pub loudness_lufs: Stat,
    /// The loudness range of the whole files in LU.
    pub loudness_range_lu: Stat,
    /// The true peak of the whole files in dBTP.
    pub true_peak_dbtp: Stat,
    /// The kinds of sections that the references have.
    pub sections: Vec<SectionProfile>,
}

impl Profile {
    /// Give the section profile of a kind, or `None`.
    fn section(&self, kind: Kind) -> Option<&SectionProfile> {
        self.sections.iter().find(|s| s.kind == kind)
    }
}

/// The numbers of one kind of section in one file.
#[derive(Debug, Clone, PartialEq)]
struct Numbers {
    kind: Kind,
    share_percent: f64,
    loudness_lufs: f64,
    loudness_range_lu: f64,
    punch_db: Option<f64>,
    events_per_second: f64,
    width_percent: Vec<(String, f64)>,
    bands_db: Vec<(String, f64)>,
    tone_db: Vec<(f64, f64)>,
}

/// One file measured section by section.
#[derive(Debug, Clone)]
struct Measured {
    seconds: f64,
    loudness_lufs: f64,
    loudness_range_lu: f64,
    true_peak_dbtp: f64,
    /// The bars: the bar number, the start in seconds and the loudness in LUFS.
    bars: Vec<(u64, f64, f64)>,
    /// The sections in time order: the kind and the first and the last bar index.
    runs: Vec<(Kind, usize, usize)>,
    /// The numbers of each kind of section that the file has.
    numbers: Vec<Numbers>,
}

impl Measured {
    /// Give the start and the end of the bars `first` to `last` in seconds.
    fn span(&self, first: usize, last: usize) -> (f64, f64) {
        let end = self.bars.get(last + 1).map_or(self.seconds, |b| b.1);
        (self.bars[first].1, end)
    }

    /// Give the numbers of a kind of section, or `None`.
    fn numbers(&self, kind: Kind) -> Option<&Numbers> {
        self.numbers.iter().find(|n| n.kind == kind)
    }
}

/// Give a value rounded to one decimal place, without a negative zero.
fn r1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0 + 0.0
}

/// Give a level of the loudness meter in dB, with [`SILENCE_DB`] for silence.
fn level(value: f32) -> f64 {
    if value.is_finite() {
        r1(f64::from(value).max(SILENCE_DB))
    } else {
        SILENCE_DB
    }
}

/// Give the runs of equal items: the first index and the length of each run.
fn runs<T: PartialEq>(items: &[T]) -> Vec<(usize, usize)> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        match runs.last_mut() {
            Some((start, length)) if items[*start] == *item => *length += 1,
            _ => runs.push((i, 1)),
        }
    }
    runs
}

/// Give the kind of each bar from the loudness of the bars in LUFS. The
/// silent bars at the start and at the end have no kind.
fn classify(loudness: &[f64]) -> Vec<Option<Kind>> {
    let sounding = |l: &f64| *l > SILENT_LUFS;
    let (Some(first), Some(last)) = (
        loudness.iter().position(sounding),
        loudness.iter().rposition(sounding),
    ) else {
        return vec![None; loudness.len()];
    };
    let body = &loudness[first..=last];
    let mut sorted = body.to_vec();
    sorted.sort_by(f64::total_cmp);
    let top = sorted[(sorted.len() - 1) * 9 / 10];
    let mut loud: Vec<bool> = body.iter().map(|l| *l >= top - LOUD_GAP_LU).collect();
    // Flip the shortest run under the limit until no run is too short: each
    // flip joins a run with the runs around it.
    loop {
        let all = runs(&loud);
        let short = all
            .iter()
            .filter(|(_, length)| *length < MIN_RUN_BARS)
            .min_by_key(|(_, length)| *length);
        match short {
            Some((start, length)) if all.len() > 1 => {
                for flag in &mut loud[*start..start + length] {
                    *flag = !*flag;
                }
            }
            _ => break,
        }
    }
    let first_loud = loud.iter().position(|l| *l).unwrap_or(0);
    let last_loud = loud.iter().rposition(|l| *l).unwrap_or(loud.len() - 1);
    let mut kinds = vec![None; first];
    kinds.extend(loud.iter().enumerate().map(|(i, l)| {
        Some(if *l || !loud.contains(&true) {
            Kind::Drop
        } else if i < first_loud {
            Kind::Intro
        } else if i > last_loud {
            Kind::Outro
        } else {
            Kind::Break
        })
    }));
    kinds.resize(loudness.len(), None);
    kinds
}

/// Give the bar grid of a reference file: 4/4 bars at its tempo.
fn reference_clock(rate: f64, tempo: Option<f64>) -> BarClock {
    let timeline =
        SongModel::default().timeline(rate, tempo.unwrap_or(DEFAULT_BPM), TimeSignature::default());
    BarClock::new(timeline, rate, 0.0, &[])
}

/// Measure a file: the whole sound, the kind of each bar, and the numbers
/// of each kind of section. `clock` is the bar grid of the file.
fn measure(buffer: &AudioBuffer, clock: &BarClock) -> Measured {
    let rate = f64::from(buffer.sample_rate());
    let (left, right) = hearing::stereo(buffer);
    let frames = left.len().min(right.len());
    let (left, right) = (&left[..frames], &right[..frames]);
    let seconds = frames as f64 / rate;
    let index = |t: f64| ((t.max(0.0) * rate) as usize).min(frames);
    let grid = clock.bars(seconds);
    let bars: Vec<(u64, f64, f64)> = grid
        .iter()
        .enumerate()
        .map(|(i, (bar, at))| {
            let end = grid.get(i + 1).map_or(seconds, |b| b.1);
            let (a, b) = (index(*at), index(end));
            let lufs = integrated_loudness(&[&left[a..b], &right[a..b]], rate as f32);
            (*bar, at.max(0.0), r1(lufs.max(SILENCE_DB)))
        })
        .collect();
    let kinds = classify(&bars.iter().map(|b| b.2).collect::<Vec<_>>());
    let runs: Vec<(Kind, usize, usize)> = runs(&kinds)
        .into_iter()
        .filter_map(|(start, length)| kinds[start].map(|k| (k, start, start + length - 1)))
        .collect();
    let mut measured = Measured {
        seconds,
        loudness_lufs: SILENCE_DB,
        loudness_range_lu: 0.0,
        true_peak_dbtp: SILENCE_DB,
        bars,
        runs,
        numbers: Vec::new(),
    };
    let whole = LoudnessMeter::measure(left, right, rate as f32);
    measured.loudness_lufs = level(whole.integrated);
    measured.loudness_range_lu = r1(f64::from(whole.range));
    measured.true_peak_dbtp = level(whole.true_peak);
    let sounding: f64 = measured
        .runs
        .iter()
        .map(|(_, a, b)| measured.span(*a, *b))
        .map(|(a, b)| b - a)
        .sum();
    for kind in Kind::ALL {
        // The bars of one kind play one after the other in one buffer.
        let (mut l, mut r) = (Vec::new(), Vec::new());
        for (_, a, b) in measured.runs.iter().filter(|run| run.0 == kind) {
            let (from, to) = measured.span(*a, *b);
            l.extend_from_slice(&left[index(from)..index(to)]);
            r.extend_from_slice(&right[index(from)..index(to)]);
        }
        if l.is_empty() {
            continue;
        }
        let part = AudioBuffer::new(buffer.sample_rate(), vec![l, r]);
        let share = 100.0 * part.frames() as f64 / rate / sounding.max(1e-9);
        measured
            .numbers
            .push(section_numbers(kind, &part, clock.clone(), share));
    }
    measured
}

/// Give the numbers of the sound of one kind of section. `share` is its
/// share of the length in percent.
fn section_numbers(kind: Kind, buffer: &AudioBuffer, clock: BarClock, share: f64) -> Numbers {
    let rate = f64::from(buffer.sample_rate());
    let (left, right) = hearing::stereo(buffer);
    let meter = LoudnessMeter::measure(left, right, rate as f32);
    let hearing = hearing::listen(buffer, clock);
    let signal = mono(buffer);
    let hits = rhythm::hits(buffer, &signal);
    let punches: Vec<f64> = hits
        .iter()
        .enumerate()
        .filter_map(|(k, at)| rhythm::punch(&signal, rate, *at, hits.get(k + 1).copied()))
        .map(|p| p.head_db)
        .collect();
    let seconds = buffer.frames() as f64 / rate;
    let tone = tilt(&hearing);
    Numbers {
        kind,
        share_percent: r1(share),
        loudness_lufs: level(meter.integrated),
        loudness_range_lu: r1(f64::from(meter.range)),
        punch_db: (!punches.is_empty())
            .then(|| r1(punches.iter().sum::<f64>() / punches.len() as f64)),
        events_per_second: r1(hits.len() as f64 / seconds.max(1e-9)),
        width_percent: hearing
            .detail
            .stereo
            .iter()
            .map(|s| (s.band.clone(), s.width_percent))
            .collect(),
        bands_db: broad_bands(&tone),
        tone_db: tone.iter().map(|(hz, db)| (*hz, r1(*db))).collect(),
    }
}

/// Give the stats of named values over several lists, in the order of the
/// first list that has each name.
fn named_stats(lists: &[&[(String, f64)]]) -> Vec<Named> {
    let mut names: Vec<&str> = Vec::new();
    for (name, _) in lists.iter().flat_map(|l| l.iter()) {
        if !names.contains(&name.as_str()) {
            names.push(name);
        }
    }
    names
        .into_iter()
        .filter_map(|name| {
            let values = lists
                .iter()
                .flat_map(|l| l.iter())
                .filter(|(n, _)| n == name)
                .map(|(_, v)| *v);
            Stat::of(values).map(|stat| Named {
                name: name.to_owned(),
                stat,
            })
        })
        .collect()
}

/// Give the profile of the sections of one kind, or `None` if no file has one.
fn section_profile(kind: Kind, files: &[Measured]) -> Option<SectionProfile> {
    let numbers: Vec<&Numbers> = files.iter().filter_map(|f| f.numbers(kind)).collect();
    let stat = |value: fn(&Numbers) -> f64| Stat::of(numbers.iter().map(|n| value(n)));
    let lists = |value: fn(&Numbers) -> &[(String, f64)]| -> Vec<&[(String, f64)]> {
        numbers.iter().map(|n| value(n)).collect()
    };
    let first = numbers.first()?;
    let tone_db = first
        .tone_db
        .iter()
        .enumerate()
        .filter_map(|(i, (hz, _))| {
            Stat::of(numbers.iter().filter_map(|n| n.tone_db.get(i).map(|t| t.1)))
                .map(|stat| Tone { hz: *hz, stat })
        })
        .collect();
    Some(SectionProfile {
        kind,
        references: numbers.len(),
        share_percent: stat(|n| n.share_percent)?,
        loudness_lufs: stat(|n| n.loudness_lufs)?,
        loudness_range_lu: stat(|n| n.loudness_range_lu)?,
        punch_db: Stat::of(numbers.iter().filter_map(|n| n.punch_db)),
        events_per_second: stat(|n| n.events_per_second)?,
        width_percent: named_stats(&lists(|n| &n.width_percent)),
        bands_db: named_stats(&lists(|n| &n.bands_db)),
        tone_db,
    })
}

/// Make a profile from the measured references: the file name, the
/// detected tempo and the measure of each file.
fn build(name: &str, files: &[(String, Option<f64>, Measured)]) -> Option<Profile> {
    let measured: Vec<Measured> = files.iter().map(|f| f.2.clone()).collect();
    let stat = |value: fn(&Measured) -> f64| Stat::of(measured.iter().map(value));
    let references = files
        .iter()
        .map(|(file, tempo, m)| Reference {
            file: file.clone(),
            seconds: r1(m.seconds),
            tempo_bpm: *tempo,
            loudness_lufs: m.loudness_lufs,
            sections: m
                .runs
                .iter()
                .map(|(kind, a, b)| {
                    let (from, to) = m.span(*a, *b);
                    format!(
                        "{} {}-{} s",
                        kind.title().to_lowercase(),
                        from.round(),
                        to.round()
                    )
                })
                .collect(),
        })
        .collect();
    Some(Profile {
        format: FORMAT,
        name: name.to_owned(),
        made: unix_seconds(),
        references,
        tempo_bpm: Stat::of(files.iter().filter_map(|f| f.1)),
        loudness_lufs: stat(|m| m.loudness_lufs)?,
        loudness_range_lu: stat(|m| m.loudness_range_lu)?,
        true_peak_dbtp: stat(|m| m.true_peak_dbtp)?,
        sections: Kind::ALL
            .iter()
            .filter_map(|kind| section_profile(*kind, &measured))
            .collect(),
    })
}

/// Give the folder of the profiles.
fn profile_folder() -> PathBuf {
    agent_dir().join(PROFILE_FOLDER)
}

/// Check a profile name.
///
/// # Errors
///
/// Gives a message for an empty, long or incorrect name.
fn check_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    let fits = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_');
    if name.is_empty() || name.chars().count() > MAX_NAME || !name.chars().all(fits) {
        return Err(format!(
            "`{name}` is not a profile name: use 1 to {MAX_NAME} letters, digits, spaces, `-` or `_`."
        ));
    }
    sounder_core::file_name::check(name, cfg!(windows))?;
    Ok(name)
}

/// Give the profile file of a name in the folder `dir`.
fn profile_file(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.json"))
}

/// Give the audio files directly in `folder`, sorted by name.
///
/// # Errors
///
/// Gives a message if the folder cannot be read.
pub fn audio_files(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(folder)
        .map_err(|e| format!("Cannot read the folder {}: {e}", folder.display()))?;
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && crate::browser::is_audio_file(p))
        .collect();
    files.sort();
    Ok(files)
}

/// Give the file name of a path for people.
fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// Prepare `profile_build`: measure the reference files `files` (checked
/// paths in allowed folders) on a worker thread and write the profile file.
///
/// # Errors
///
/// Gives a message for an incorrect name, a wrong number of files, or a
/// file that is missing or too large.
pub fn profile_build(c: &Controller, name: &str, mut files: Vec<PathBuf>) -> Result<Task, String> {
    let name = check_name(name)?.to_owned();
    files.sort();
    files.dedup();
    let (fewest, most) = REFERENCES;
    if !(fewest..=most).contains(&files.len()) {
        return Err(format!(
            "Give {fewest} to {most} different reference files ({} now).",
            files.len()
        ));
    }
    for file in &files {
        analysis::check_size(file)?;
    }
    let dir = profile_folder();
    let options = c.import_options(rate_of(c));
    Ok(Box::new(move || {
        let mut measured = Vec::new();
        // One file at a time: only one reference is in memory.
        for file in &files {
            let buffer = analysis::read_file(file, &options)?;
            let rate = f64::from(buffer.sample_rate());
            let tempo = onset::tempo(&buffer).map(r1);
            let m = measure(&buffer, &reference_clock(rate, tempo));
            if m.runs.is_empty() {
                return Err(format!(
                    "{} is silent: it cannot be a reference.",
                    file.display()
                ));
            }
            measured.push((file_name(file), tempo, m));
        }
        let profile = build(&name, &measured).ok_or("The references gave no values.")?;
        std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot make {}: {e}", dir.display()))?;
        let path = profile_file(&dir, &name);
        let text = serde_json::to_string_pretty(&profile).map_err(|e| e.to_string())?;
        std::fs::write(&path, &text)
            .map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
        Ok((build_answer(&profile, &path, text.len()), Pictures::new()))
    }))
}

/// Give a stat as `mean (min to max)`.
fn stat_text(stat: Option<&Stat>) -> String {
    stat.map_or("-".to_owned(), |s| {
        format!("{} ({} to {})", s.mean, s.min, s.max)
    })
}

/// Give the answer of `profile_build`.
fn build_answer(profile: &Profile, path: &Path, bytes: usize) -> Value {
    let n = profile.references.len();
    let mut table =
        String::from("section | references | share % | LUFS | LRA LU | punch dB | events/s\n");
    for s in &profile.sections {
        table.push_str(&format!(
            "{} | {} of {n} | {} | {} | {} | {} | {}\n",
            s.kind.title().to_lowercase(),
            s.references,
            stat_text(Some(&s.share_percent)),
            stat_text(Some(&s.loudness_lufs)),
            stat_text(Some(&s.loudness_range_lu)),
            stat_text(s.punch_db.as_ref()),
            stat_text(Some(&s.events_per_second)),
        ));
    }
    let sections: Vec<String> = profile
        .sections
        .iter()
        .map(|s| {
            format!(
                "{} ({} of {n})",
                s.kind.title().to_lowercase(),
                s.references
            )
        })
        .collect();
    let tempo = profile.tempo_bpm.map_or("no clear tempo".to_owned(), |t| {
        format!("tempo {} to {} BPM", t.min, t.max)
    });
    json!({
        "summary": format!(
            "The profile `{}` has {n} references: {tempo}, loudness {} to {} LUFS, sections {}. \
             The file is {} ({} KB). Compare a song with profile_compare.",
            profile.name,
            profile.loudness_lufs.min,
            profile.loudness_lufs.max,
            sections.join(", "),
            path.display(),
            bytes.div_ceil(1024)
        ),
        "profile": profile.name,
        "file": path,
        "bytes": bytes,
        "references": profile.references,
        "table": table,
    })
}

/// Read a profile by its name.
///
/// # Errors
///
/// Gives a message with the names of the profiles if the profile does not exist.
fn load(dir: &Path, name: &str) -> Result<Profile, String> {
    let name = check_name(name)?;
    let path = profile_file(dir, name);
    let Ok(text) = std::fs::read_to_string(&path) else {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .flatten()
                    .filter_map(|e| {
                        let file = e.file_name().to_string_lossy().into_owned();
                        file.strip_suffix(".json").map(str::to_owned)
                    })
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        return Err(if names.is_empty() {
            format!("No profile `{name}`. Make one with profile_build.")
        } else {
            format!("No profile `{name}`. The profiles: {}.", names.join(", "))
        });
    };
    let profile: Profile = serde_json::from_str(&text)
        .map_err(|e| format!("Cannot read the profile {}: {e}", path.display()))?;
    if profile.format != FORMAT {
        return Err(format!(
            "The profile `{name}` has the format {}: make it again with profile_build.",
            profile.format
        ));
    }
    Ok(profile)
}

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
    /// Make a measure.
    #[expect(clippy::too_many_arguments, reason = "one line of a table")]
    fn new(
        name: &str,
        unit: &'static str,
        diff_unit: &'static str,
        floor: f64,
        more: &str,
        less: &str,
        hint_more: &str,
        hint_less: &str,
    ) -> Self {
        Self {
            name: name.to_owned(),
            unit,
            diff_unit,
            floor,
            more: more.to_owned(),
            less: less.to_owned(),
            hint_more: hint_more.to_owned(),
            hint_less: hint_less.to_owned(),
            quiet_below: None,
        }
    }

    fn loudness() -> Self {
        Self::new(
            "loudness",
            "LUFS",
            "LU",
            1.0,
            "louder",
            "quieter",
            "lower the level (the master limiter gain for the whole song, the track volumes for one section)",
            "raise the level (the master limiter gain for the whole song, the track volumes for one section)",
        )
    }

    fn range() -> Self {
        Self::new(
            "loudness range",
            "LU",
            "LU",
            1.0,
            "more loudness range",
            "less loudness range",
            "compress more, or make the quiet and the loud bars closer",
            "compress and limit less, or give the bars more contrast",
        )
    }

    fn true_peak() -> Self {
        Self::new(
            "true peak",
            "dBTP",
            "dB",
            2.0,
            "a higher true peak",
            "a lower true peak",
            "lower the ceiling of the master limiter",
            "the master limiter can let more peak through",
        )
    }

    fn tempo() -> Self {
        Self::new(
            "tempo",
            "BPM",
            "BPM",
            3.0,
            "faster",
            "slower",
            "a slower tempo",
            "a faster tempo",
        )
    }

    fn share() -> Self {
        Self::new(
            "share of the length",
            "%",
            "points",
            10.0,
            "longer",
            "shorter",
            "make this section shorter",
            "make this section longer",
        )
    }

    fn punch() -> Self {
        Self::new(
            "punch",
            "dB",
            "dB",
            1.0,
            "more punch",
            "less punch",
            "softer drum attacks, or more compression of the drums",
            "a slower compressor attack or a transient shaper on the drums, less limiting of the mix",
        )
    }

    fn events() -> Self {
        Self::new(
            "events per second",
            "/s",
            "/s",
            0.5,
            "busier",
            "sparser",
            "fewer hits and notes (hats, percussion, fast patterns)",
            "more hits and notes (hats, percussion, a faster pattern)",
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
                "%",
                "points",
                3.0,
                &format!("wider at {band}"),
                &format!("narrower at {band}"),
                "",
                &format!("more stereo spread at {band} (unison spread, chorus, width, panning)"),
            )
        }
    }

    fn tone(band: &str) -> Self {
        Self {
            // A band 30 dB under the middle of the spectrum is masked by it.
            quiet_below: Some(-30.0),
            ..Self::new(
                &format!("tone {band}"),
                "dB",
                "dB",
                1.5,
                &format!("more {band}"),
                &format!("less {band}"),
                &format!("cut {band} with an EQ, or a darker or thinner sound there"),
                &format!("boost {band} with an EQ, or a sound with more energy there"),
            )
        }
    }
}

/// One value of the song against the references.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    /// The section, or `None` for the whole song.
    section: Option<Kind>,
    measure: String,
    unit: &'static str,
    song: Option<f64>,
    stat: Option<Stat>,
    /// The size of the difference: the distance to the mean of the
    /// references in their half range (at least the floor of the measure),
    /// times the share of the references with the section.
    score: f64,
    /// Tells if the value is a difference to report.
    differs: bool,
    text: String,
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
fn compare(profile: &Profile, song: &Measured, tempo: f64) -> Vec<Row> {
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

/// Draw the loudness of each bar of the song on the boxes of the loudness
/// range of the references in each section, then one panel of tone curves
/// for each kind of section.
fn picture(profile: &Profile, song: &Measured, width: usize) -> Canvas {
    let mut panels = vec![loudness_panel(profile, song, width)];
    for kind in Kind::ALL {
        let section = profile.section(kind);
        let numbers = song.numbers(kind);
        if section.is_none() && numbers.is_none() {
            continue;
        }
        let tone = section.map_or_else(Vec::new, |s| s.tone_db.clone());
        let mean: Vec<(f64, f64)> = tone.iter().map(|t| (t.hz, t.stat.mean)).collect();
        let range: Vec<(f64, f64, f64)> = tone
            .iter()
            .map(|t| (t.hz, t.stat.min, t.stat.max))
            .collect();
        let title = match (section, numbers) {
            (Some(_), Some(_)) => format!(
                "{} - tone of the references (grey: mean, box: range) and the song (orange)",
                kind.title()
            ),
            (Some(_), None) => format!(
                "{} - tone of the references (grey: mean, box: range) - the song has none",
                kind.title()
            ),
            _ => format!(
                "{} - tone of the song (orange) - the references have none",
                kind.title()
            ),
        };
        panels.push(checks::curves_picture(
            &title,
            &mean,
            numbers.map_or(&[][..], |n| &n.tone_db),
            &range,
            width,
            PANEL_HEIGHT,
        ));
    }
    Canvas::stack(&panels)
}

/// Draw the loudness of each bar of the song (orange) on a box for each
/// section with the loudness range of the references in that kind of section.
fn loudness_panel(profile: &Profile, song: &Measured, width: usize) -> Canvas {
    let mut canvas = Canvas::new(width, PANEL_HEIGHT);
    let (left, top, right, bottom) = (70_i64, 50_i64, width as i64 - 20, PANEL_HEIGHT as i64 - 40);
    let count = song.bars.len().max(1);
    let x = |bar: usize| left + (bar as f64 / count as f64 * (right - left) as f64) as i64;
    let sounding: Vec<f64> = song
        .bars
        .iter()
        .map(|b| b.2)
        .filter(|l| *l > SILENT_LUFS)
        .chain(
            profile
                .sections
                .iter()
                .flat_map(|s| [s.loudness_lufs.min, s.loudness_lufs.max]),
        )
        .collect();
    let high = (sounding.iter().copied().fold(f64::MIN, f64::max) / 3.0).ceil() * 3.0 + 3.0;
    let low = (sounding.iter().copied().fold(f64::MAX, f64::min) / 3.0).floor() * 3.0 - 3.0;
    let y = |lufs: f64| {
        let v = ((lufs - low) / (high - low).max(1.0)).clamp(0.0, 1.0);
        bottom - (v * (bottom - top) as f64) as i64
    };
    canvas.text(
        10,
        12,
        "Loudness of each bar in LUFS - song (orange), range of the references in each section (box)",
        2,
        TEXT,
    );
    for (kind, a, b) in &song.runs {
        let (x0, x1) = (x(*a), x(*b + 1));
        if let Some(s) = profile.section(*kind) {
            let (y0, y1) = (y(s.loudness_lufs.max), y(s.loudness_lufs.min));
            canvas.fill(x0, y0, x1 - x0, (y1 - y0).max(2), kind.color());
        }
        canvas.vline(x0, top, bottom, GRID);
        canvas.text(x0 + 4, top + 4, &kind.title().to_lowercase(), 2, TEXT);
    }
    let mut lufs = (low / 6.0).ceil() * 6.0;
    while lufs <= high {
        canvas.hline(left, right, y(lufs), GRID);
        canvas.text(8, y(lufs) - 7, &format!("{lufs}"), 2, TEXT);
        lufs += 6.0;
    }
    let step = (count * 48)
        .div_ceil((right - left).max(1) as usize)
        .next_power_of_two();
    for (i, bar) in song.bars.iter().enumerate().step_by(step) {
        canvas.text(x(i), bottom + 10, &bar.0.to_string(), 2, TEXT);
    }
    let mut previous: Option<i64> = None;
    for (i, bar) in song.bars.iter().enumerate() {
        if bar.2 <= SILENT_LUFS {
            previous = None;
            continue;
        }
        let level = y(bar.2);
        for dy in 0..2 {
            canvas.hline(x(i), x(i + 1), level + dy, SONG_COLOR);
        }
        if let Some(p) = previous {
            canvas.vline(x(i), p, level, SONG_COLOR);
        }
        previous = Some(level);
    }
    canvas
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    /// A song of 4/4 bars at 240 BPM (1 s each) with the level of each bar in
    /// dB: a hit of noise on each beat over a pad.
    fn song(levels: &[f64]) -> AudioBuffer {
        let rate = f64::from(RATE);
        let mut seed = 1_u32;
        let mut noise = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(seed >> 8) / f64::from(1_u32 << 24) * 2.0 - 1.0
        };
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for db in levels {
            let gain = 10f64.powf(db / 20.0);
            for i in 0..rate as usize {
                let t = i as f64 / rate;
                let beat = t % 0.25;
                let hit = (-beat * 40.0).exp() * noise();
                let pad = 0.3 * (std::f64::consts::TAU * 220.0 * t).sin();
                left.push((gain * (hit + pad)) as f32);
                right.push((gain * (hit + 0.8 * pad)) as f32);
            }
        }
        AudioBuffer::new(RATE, vec![left, right])
    }

    fn clock() -> BarClock {
        reference_clock(f64::from(RATE), Some(240.0))
    }

    #[test]
    fn the_loudness_of_the_bars_gives_the_sections() {
        let mut levels = vec![-30.0; 8];
        levels.extend([-8.0; 16]);
        levels.extend([-16.0; 8]);
        levels.extend([-8.0; 16]);
        levels.extend([-25.0; 8]);
        // One quiet bar in a drop and two silent bars at the end.
        levels[40] = -20.0;
        levels.extend([-120.0; 2]);
        let kinds = classify(&levels);
        let names: Vec<(Option<Kind>, usize, usize)> = runs(&kinds)
            .into_iter()
            .map(|(start, length)| (kinds[start], start, length))
            .collect();
        assert_eq!(
            names,
            [
                (Some(Kind::Intro), 0, 8),
                (Some(Kind::Drop), 8, 16),
                (Some(Kind::Break), 24, 8),
                (Some(Kind::Drop), 32, 16),
                (Some(Kind::Outro), 48, 8),
                (None, 56, 2),
            ]
        );
        // A song with one level is one drop.
        assert_eq!(classify(&[-10.0; 6]), vec![Some(Kind::Drop); 6]);
        assert_eq!(classify(&[-120.0; 3]), vec![None; 3]);
    }

    #[test]
    fn a_song_like_its_references_has_no_difference_and_a_quieter_one_has() {
        let levels = |drop: f64| {
            let mut l = vec![-24.0; 4];
            l.extend([drop; 8]);
            l.extend([-20.0; 4]);
            l.extend([drop; 8]);
            l
        };
        let reference = measure(&song(&levels(-6.0)), &clock());
        let kinds: Vec<Kind> = reference.runs.iter().map(|r| r.0).collect();
        assert_eq!(kinds, [Kind::Intro, Kind::Drop, Kind::Break, Kind::Drop]);
        let drop = reference.numbers(Kind::Drop).unwrap();
        assert!(drop.events_per_second > 3.0, "{drop:?}");
        assert!(drop.punch_db.unwrap() > 2.0, "{drop:?}");
        let files: Vec<(String, Option<f64>, Measured)> = (0..3)
            .map(|k| (format!("ref{k}.wav"), Some(240.0), reference.clone()))
            .collect();
        let profile = build("test", &files).unwrap();
        assert_eq!(profile.sections.len(), 3);
        // The profile is small and reads back.
        let text = serde_json::to_string_pretty(&profile).unwrap();
        assert!(text.len() < 32_000, "{}", text.len());
        assert_eq!(serde_json::from_str::<Profile>(&text).unwrap(), profile);
        let same = compare(&profile, &reference, 240.0);
        assert!(same.iter().all(|r| !r.differs), "{same:?}");
        // The drops 6 dB quieter: the drop loudness is the first difference.
        let quiet = measure(&song(&levels(-12.0)), &clock());
        let mut rows: Vec<Row> = compare(&profile, &quiet, 240.0)
            .into_iter()
            .filter(|r| r.differs)
            .collect();
        rows.sort_by(|a, b| b.score.total_cmp(&a.score));
        let first = &rows[0];
        assert_eq!(
            (first.section, first.measure.as_str()),
            (Some(Kind::Drop), "loudness")
        );
        assert!(
            first.text.starts_with("Drop: quieter by 6"),
            "{}",
            first.text
        );
        // A half tempo counts as the tempo of the references.
        assert!(
            !compare(&profile, &reference, 120.0)
                .iter()
                .any(|r| r.differs)
        );
        // The picture has the loudness panel and one panel for each kind.
        assert_eq!(picture(&profile, &quiet, 800).height(), 4 * PANEL_HEIGHT);
    }

    #[test]
    fn a_song_without_a_break_gets_the_missing_section_first() {
        let mut with_break = vec![-24.0; 4];
        with_break.extend([-6.0; 8]);
        with_break.extend([-20.0; 4]);
        with_break.extend([-6.0; 8]);
        let reference = measure(&song(&with_break), &clock());
        let files: Vec<(String, Option<f64>, Measured)> = (0..3)
            .map(|k| (format!("ref{k}.wav"), None, reference.clone()))
            .collect();
        let profile = build("test", &files).unwrap();
        let mut plain = vec![-24.0; 4];
        plain.extend([-6.0; 20]);
        let rows = compare(&profile, &measure(&song(&plain), &clock()), 128.0);
        let best = rows
            .iter()
            .filter(|r| r.differs)
            .max_by(|a, b| a.score.total_cmp(&b.score))
            .unwrap();
        assert_eq!(best.section, Some(Kind::Break), "{best:?}");
        assert!(
            best.text.contains("the song has none, 3 of 3"),
            "{}",
            best.text
        );
        // No reference has a clear tempo: the tempo is not compared.
        assert!(!rows.iter().any(|r| r.measure == "tempo"));
    }

    #[test]
    fn profile_names_are_checked() {
        assert_eq!(check_name(" Dark techno_2 "), Ok("Dark techno_2"));
        for name in ["", "../x", "a/b", &"x".repeat(65)] {
            assert!(check_name(name).is_err(), "{name}");
        }
    }
}
