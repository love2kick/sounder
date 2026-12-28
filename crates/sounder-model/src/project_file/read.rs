//! From the text of a file to the project.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;
use sounder_core::buffer::AudioBuffer;

use crate::clip::{ClipModel, ClipSource};
use crate::mapping::{KeyMapping, MidiMapping};
use crate::midi::{InstrumentModel, SamplerSample};
use crate::notes::{LastEdits, MAX_LAST_EDITS, ProjectNote, checked_notes};
use crate::project::{Project, TrackId, TrackModel};
use crate::session::{SlotClip, SlotModel};
use crate::takes::TakeLane;
use crate::timeline::{AudioTimelineClip, TimelineClip, TimelineContent};

use super::file_types::{
    AudioRef, ClipContentFile, ClipFile, ProjectFile, SlotContentFile, TransportFile,
};
use super::migrate::migrate;
use super::paths::{plugin_paths, rack_paths, resolve_path};
use super::{FORMAT_NAME, FORMAT_VERSION, ProjectFileError};

/// The sample rate of a placeholder sampler sample. A load replaces the sample.
const PLACEHOLDER_RATE: u32 = 48_000;

/// The format name and the version: the first fields of each project file.
#[derive(Deserialize)]
struct Header {
    format: String,
    version: u32,
}

/// A project from a file, with the audio files to import.
#[derive(Debug, Clone)]
pub struct LoadedProject {
    /// The project. Its audio clips and sampler samples have placeholder audio.
    pub project: Project,
    /// The transport settings.
    pub transport: TransportFile,
    /// The audio files of the timeline clips and the clip slots, each one time.
    pub files: Vec<PathBuf>,
    /// The sample files of the samplers and drum machines: the track, the
    /// sample index (the pad) and the file.
    pub samples: Vec<(TrackId, usize, PathBuf)>,
    /// The MIDI learn connections.
    pub midi_map: Vec<MidiMapping>,
    /// The key mappings.
    pub key_map: Vec<KeyMapping>,
    /// The notes of the project.
    pub notes: Vec<ProjectNote>,
    /// The names of the last edits before the save, or `None`.
    pub last_edits: Option<LastEdits>,
}

impl ProjectFile {
    /// Read a file from RON text.
    ///
    /// # Errors
    ///
    /// Gives an error if the text is not a Sounder project, or if a newer
    /// version of Sounder wrote it.
    pub fn from_text(text: &str) -> Result<Self, ProjectFileError> {
        // A value that is not finite can stop the audio engine or the window.
        if let Some(line) = non_finite_line(text) {
            return Err(ProjectFileError::NotFinite(line));
        }
        let header: Header =
            ron::from_str(text).map_err(|e| ProjectFileError::Parse(e.to_string()))?;
        if header.format != FORMAT_NAME {
            return Err(ProjectFileError::Format);
        }
        if header.version > FORMAT_VERSION {
            return Err(ProjectFileError::Version {
                found: header.version,
                supported: FORMAT_VERSION,
            });
        }
        let mut file: Self =
            ron::from_str(text).map_err(|e| ProjectFileError::Parse(e.to_string()))?;
        migrate(&mut file)?;
        Ok(file)
    }

    /// Make the project. `base` is the project folder for the relative paths.
    ///
    /// The audio clips and the sampler samples get placeholder audio. The
    /// result lists the files to import.
    pub fn into_project(self, base: Option<&Path>) -> LoadedProject {
        let mut files: Vec<PathBuf> = Vec::new();
        let mut samples = Vec::new();
        let mut audio_clip = |audio: AudioRef| {
            let file = resolve_path(&audio.file, base);
            if !files.contains(&file) {
                files.push(file.clone());
            }
            let clip = ClipModel {
                source: ClipSource::placeholder(audio.sample_rate),
                sample_rate: audio.sample_rate,
                params: audio.params,
            };
            (file, clip)
        };
        let track_count = self.tracks.len();
        let mut tracks: Vec<TrackModel> = self
            .tracks
            .into_iter()
            .chain(self.frozen)
            .map(|track| {
                let mut clip_model = |clip: ClipFile| {
                    let (file, content) = match clip.content {
                        ClipContentFile::Midi(midi) => (None, TimelineContent::Midi(midi)),
                        ClipContentFile::Audio {
                            audio,
                            warp,
                            warp_mode,
                            markers,
                            transpose,
                        } => {
                            let (file, model) = audio_clip(audio);
                            let content = TimelineContent::Audio(AudioTimelineClip {
                                warp,
                                warp_mode,
                                markers,
                                transpose,
                                ..AudioTimelineClip::new(model)
                            });
                            (Some(file), content)
                        }
                    };
                    TimelineClip {
                        id: clip.id,
                        name: clip.name,
                        file,
                        content,
                        color: clip.color,
                        envelopes: clip.envelopes,
                    }
                };
                let clips = track.clips.into_iter().map(&mut clip_model).collect();
                let takes = track
                    .takes
                    .into_iter()
                    .map(|lane| TakeLane {
                        name: lane.name,
                        clips: lane.clips.into_iter().map(&mut clip_model).collect(),
                    })
                    .collect();
                let slots = track
                    .slots
                    .into_iter()
                    .map(|slot| {
                        slot.map(|slot| {
                            let (file, clip) = match slot.content {
                                SlotContentFile::Midi(clip) => {
                                    (None, SlotClip::Midi(Arc::new(clip)))
                                }
                                SlotContentFile::Audio(audio) => {
                                    let (file, model) = audio_clip(audio);
                                    let audio = AudioTimelineClip {
                                        warp: slot.warp,
                                        warp_mode: slot.warp_mode,
                                        markers: slot.markers,
                                        transpose: slot.transpose,
                                        ..AudioTimelineClip::new(model)
                                    };
                                    (Some(file), SlotClip::Audio(audio))
                                }
                            };
                            SlotModel {
                                name: slot.name,
                                file,
                                clip,
                                mode: slot.mode,
                                envelopes: slot.envelopes,
                                launch: slot.launch,
                                line: slot.line,
                                color: slot.color,
                            }
                        })
                    })
                    .collect();
                let instrument = track.instrument.map(|instrument| {
                    let warps = &instrument.sample_warps;
                    let samples_of_track = instrument
                        .samples
                        .into_iter()
                        .enumerate()
                        .map(|(index, file)| {
                            file.map(|file| {
                                let file = resolve_path(&file, base);
                                samples.push((track.id, index, file.clone()));
                                SamplerSample {
                                    warp: warps.get(index).copied().flatten(),
                                    ..SamplerSample::new(
                                        Arc::new(AudioBuffer::new(PLACEHOLDER_RATE, Vec::new())),
                                        Some(file),
                                    )
                                }
                            })
                        })
                        .collect();
                    InstrumentModel {
                        kind: instrument.kind,
                        params: instrument.params,
                        samples: samples_of_track,
                        plugin: plugin_paths(instrument.plugin, |f| resolve_path(f, base)),
                        rack: rack_paths(instrument.rack, |f| resolve_path(f, base)).map(
                            |mut rack| {
                                rack.normalize_patches();
                                rack
                            },
                        ),
                        pad_chains: instrument.pad_chains,
                        zones: instrument.zones,
                        mods: instrument.mods.normalized(),
                        waves: instrument.waves.normalized(),
                        route: instrument.route.normalized(),
                        patch: instrument.patch.map(|p| Box::new(p.normalized())),
                        compare: (instrument.compare)
                            .map(|c| c.with_paths(|f| resolve_path(f, base))),
                    }
                });
                TrackModel {
                    id: track.id,
                    name: track.name,
                    color: track.color,
                    clips,
                    midi: track.midi,
                    instrument,
                    armed: track.armed,
                    midi_input: track.midi_input,
                    monitor: track.monitor,
                    midi_output: track.midi_output,
                    slots,
                    channel: track.channel,
                    sends: track.sends,
                    devices: track.devices,
                    automation: track.automation,
                    routing: track.routing,
                    takes,
                    height: track.height.and_then(crate::project::clamp_track_height),
                    lanes_folded: track.lanes_folded,
                }
            })
            .collect();
        // Each table of the file loads on its own: equal tables share one copy.
        sounder_core::wave::share_tables(
            tracks
                .iter_mut()
                .filter_map(|t| t.instrument.as_mut())
                .map(|i| &mut i.waves),
        );
        let frozen = tracks.split_off(track_count);
        // The originals were mapped last. Their samples load at an unfreeze:
        // the frozen track with the same ID has no sampler.
        let frozen_samples: usize = frozen
            .iter()
            .filter_map(|t| t.instrument.as_ref())
            .map(|i| i.samples.iter().flatten().count())
            .sum();
        samples.truncate(samples.len() - frozen_samples);
        let mut project = Project::from_parts_with_frozen(
            tracks,
            frozen,
            self.returns,
            self.scenes,
            self.master,
            self.master_devices,
        );
        project.set_crossfader(self.crossfader);
        let song = project.song_mut();
        song.locators = self.locators;
        song.tempo = self.tempo_points;
        song.signatures = self.signature_changes;
        song.grooves = self.grooves;
        song.master_automation = self.master_automation;
        song.master_lanes_folded = self.master_lanes_folded;
        song.last_pass_only = self.last_pass_only;
        song.captures = self.captures;
        song.collapsed = self.collapsed;
        song.scale = self.scale;
        song.sort();
        let notes = checked_notes(self.notes, |id| project.track(id).is_some());
        let last_edits = self.last_edits.map(|mut last| {
            last.names.truncate(MAX_LAST_EDITS);
            last
        });
        LoadedProject {
            project,
            transport: self.transport,
            files,
            samples,
            midi_map: self.midi_map,
            key_map: self.key_map,
            notes,
            last_edits,
        }
    }
}

/// Give the line (from 1) of the first `NaN` or `inf` outside the strings of
/// a RON text, or `None`.
fn non_finite_line(text: &str) -> Option<usize> {
    let mut line = 1;
    let mut in_string = false;
    let mut escape = false;
    let mut word = String::new();
    for c in text.chars().chain(std::iter::once('\n')) {
        if c == '\n' {
            line += 1;
        }
        if in_string {
            in_string = escape || c != '"';
            escape = !escape && c == '\\';
            continue;
        }
        if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        if word == "NaN" || word == "inf" {
            return Some(line - usize::from(c == '\n'));
        }
        word.clear();
        in_string = c == '"';
    }
    None
}
