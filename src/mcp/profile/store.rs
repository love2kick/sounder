//! The tool `profile_build`: the numbers of the references and the profile file.

use crate::mcp::numbers::r1;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sounder_dsp::onset;

use super::Kind;
use super::measure::{Measured, Numbers, measure, reference_clock};
use crate::controller::Controller;
use crate::mcp::analysis;
use crate::mcp::ears::{Pictures, Task, rate_of};
use crate::mcp::paths::{agent_dir, unix_seconds};

/// The folder of the profiles in the agent folder of Sounder.
const PROFILE_FOLDER: &str = "Profiles";

/// The format version of a profile file.
const FORMAT: u32 = 1;

/// The fewest and the most reference files of a profile.
const REFERENCES: (usize, usize) = (3, 10);

/// The longest profile name in characters.
const MAX_NAME: usize = 64;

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
    pub(super) fn section(&self, kind: Kind) -> Option<&SectionProfile> {
        self.sections.iter().find(|s| s.kind == kind)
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
pub(super) fn build(name: &str, files: &[(String, Option<f64>, Measured)]) -> Option<Profile> {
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
pub(super) fn profile_folder() -> PathBuf {
    agent_dir().join(PROFILE_FOLDER)
}

/// Check a profile name.
///
/// # Errors
///
/// Gives a message for an empty, long or incorrect name.
pub(super) fn check_name(name: &str) -> Result<&str, String> {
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
pub(super) fn load(dir: &Path, name: &str) -> Result<Profile, String> {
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
