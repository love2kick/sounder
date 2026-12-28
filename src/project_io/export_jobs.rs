//! The files of an export: the project to render, the range and the name of each file.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use sounder_engine::{ChannelTarget, EngineSettings};
use sounder_model::{
    AudioTimelineClip, ClipId, MidiArrangementClip, Project, SlotClip, TimelineClip,
    TimelineContent,
};

use super::export::EXPORT_RATE;
use super::export_request::{ExportContent, ExportRange, ExportRequest};

/// One file of an export: the path, the project to render and the range in ticks.
pub(super) struct ExportJob {
    pub(super) path: PathBuf,
    pub(super) project: Project,
    pub(super) start: f64,
    pub(super) end: f64,
    /// Tells if the output limiter is on: for the mix only.
    pub(super) limiter: bool,
}

/// Give the range of an export in ticks.
pub fn range_ticks(project: &Project, settings: &EngineSettings, range: ExportRange) -> (f64, f64) {
    match range {
        ExportRange::Arrangement => (0.0, project.arrangement_end(settings.tempo)),
        ExportRange::Loop => (settings.loop_range.start(), settings.loop_range.end()),
        ExportRange::Bars(first, last) => {
            let timeline = project.song().timeline(
                f64::from(EXPORT_RATE),
                settings.tempo,
                settings.time_signature,
            );
            (timeline.bar_tick(first), timeline.bar_tick(last + 1))
        }
        ExportRange::Ticks(start, end) => (start, end),
    }
}

/// Give the files of an export.
pub(super) fn export_jobs(
    project: &Project,
    settings: &EngineSettings,
    request: &ExportRequest,
) -> Result<Vec<ExportJob>, String> {
    let extension = request.file_type.extension();
    let path = request.path.with_extension(extension);
    let (start, end) = range_ticks(project, settings, request.range);
    let jobs: Vec<ExportJob> = match request.content {
        ExportContent::Mix | ExportContent::Track => {
            vec![ExportJob {
                path,
                project: project.clone(),
                start,
                end,
                limiter: request.content == ExportContent::Mix,
            }]
        }
        ExportContent::Stems => project
            .tracks()
            .iter()
            .enumerate()
            .map(|(index, track)| ExportJob {
                path: stem_path(&path, &format!("{:02}-{}", index + 1, track.name)),
                project: stem_project(project, track.id),
                start,
                end,
                limiter: false,
            })
            .collect(),
        ExportContent::SessionClips => session_jobs(project, settings.tempo, &path),
    };
    if request.content != ExportContent::SessionClips && end <= start {
        return Err("The range is empty: there is nothing to export.".into());
    }
    if jobs.is_empty() {
        return Err(match request.content {
            ExportContent::SessionClips => "The Session view has no clips.".into(),
            _ => "The project has no tracks: there are no stems.".into(),
        });
    }
    Ok(jobs)
}

/// Give the timeline content for the export of a slot clip: one pass from tick 0.
pub(crate) fn slot_content(clip: &SlotClip) -> TimelineContent {
    match clip {
        SlotClip::Audio(audio) => {
            // The warp settings stay: the export renders the clip for its tempo.
            let mut audio = AudioTimelineClip {
                stretched: None,
                ..audio.clone()
            };
            audio.clip.params.start = 0.0;
            audio.clip.params.looped = false;
            TimelineContent::Audio(audio)
        }
        SlotClip::Midi(clip) => TimelineContent::Midi(MidiArrangementClip {
            clip: Arc::clone(clip),
            start: 0.0,
            length: clip.length(),
            offset: 0.0,
        }),
    }
}

/// Give the sum of the lengths of all session clips in ticks at `tempo`, as
/// an export of the session clips renders them.
pub fn session_clips_ticks(project: &Project, tempo: f64) -> f64 {
    project
        .tracks()
        .iter()
        .flat_map(|track| track.slots.iter().flatten())
        .map(|slot| {
            let clip = TimelineClip {
                id: ClipId(0),
                name: String::new(),
                file: None,
                content: slot_content(&slot.clip),
                color: None,
                envelopes: Vec::new(),
            };
            clip.length(tempo).max(0.0)
        })
        .sum()
}

/// Give one export job for each clip of the Session view: the stem project of
/// its track, with only that clip on the timeline from tick 0, for one pass.
pub(super) fn session_jobs(project: &Project, tempo: f64, mix: &Path) -> Vec<ExportJob> {
    let mut jobs = Vec::new();
    for track in project.tracks() {
        for (scene, slot) in track.slots.iter().enumerate() {
            let Some(slot) = slot else {
                continue;
            };
            let mut job = stem_project(project, track.id);
            if let Some(model) = job.track_mut(track.id) {
                model.clips.clear();
                model.automation.clear();
            }
            let content = slot_content(&slot.clip);
            let Some(id) = job.add_clip(track.id, slot.name.clone(), slot.file.clone(), content)
            else {
                continue;
            };
            let end = job.clip(id).map_or(0.0, |(_, c)| c.end(tempo));
            if end <= 0.0 {
                continue;
            }
            jobs.push(ExportJob {
                path: stem_path(mix, &format!("{}-S{}-{}", track.name, scene + 1, slot.name)),
                project: job,
                start: 0.0,
                end,
                limiter: false,
            });
        }
    }
    jobs
}

/// Give the project of the stem of one track: only that track, without master effects.
fn stem_project(project: &Project, keep: sounder_engine::TrackId) -> Project {
    let mut stem = project.clone();
    let others: Vec<_> = stem
        .tracks()
        .iter()
        .map(|t| t.id)
        .filter(|id| *id != keep)
        .collect();
    for id in others {
        stem.remove_track(id);
    }
    let master: Vec<_> = stem
        .devices(ChannelTarget::Master)
        .unwrap_or_default()
        .iter()
        .map(|d| d.id)
        .collect();
    for id in master {
        stem.remove_device(id);
    }
    stem
}

/// Give the file of a part of an export: `<dir>/<name>-<part>.<ext>` for the
/// mix file `<dir>/<name>.<ext>`. Characters other than letters, digits and
/// `-` in `part` become `_`.
pub(super) fn stem_path(mix: &Path, part: &str) -> PathBuf {
    let stem = mix
        .file_stem()
        .map_or_else(|| "export".to_owned(), |s| s.to_string_lossy().into_owned());
    let part: String = part
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let extension = mix
        .extension()
        .map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
    mix.with_file_name(format!("{stem}-{part}{extension}"))
}
