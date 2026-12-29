//! From the text of a file to the project.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;
use sounder_core::buffer::AudioBuffer;

use crate::clip::{ClipModel, ClipSource};
use crate::mapping::{KeyMapping, MidiMapping};
use crate::midi::{InstrumentModel, SamplerSample};
use crate::notes::{LastEdits, MAX_LAST_EDITS, ProjectNote, checked_notes};
use crate::project::{Project, ProjectParts, TrackId, TrackModel, clamp_track_height};
use crate::session::{SlotClip, SlotModel};
use crate::takes::TakeLane;
use crate::timeline::{AudioTimelineClip, TimelineClip, TimelineContent};

use super::file_types::{
    AudioRef, ClipContentFile, ClipFile, InstrumentFile, ProjectFile, SlotContentFile, SlotFile,
    TrackFile, TransportFile,
};
use super::id::ProjectId;
use super::migrate::migrate;
use super::paths::{change_impulse_files, change_rack_files, plugin_paths, resolve_path};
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
    /// The ID of the project, or `None` for a file from before the IDs.
    pub id: Option<ProjectId>,
    /// The project. Its audio clips and sampler samples have placeholder audio.
    pub project: Project,
    /// The number of new scenes at the bottom, for clips that the file keeps after its last
    /// scene (see [`Project::from_parts`]).
    pub added_scenes: usize,
    /// The number of paths that the search of [`ProjectFile::into_project_with`] changed.
    pub moved_files: usize,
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
        self.into_project_with(base, &Path::to_path_buf)
    }

    /// Make the project like [`Self::into_project`]. `find` gets the full path of each audio
    /// file and gives the path to use: the same path, or the new place of a file that moved.
    pub fn into_project_with(
        mut self,
        base: Option<&Path>,
        find: &dyn Fn(&Path) -> PathBuf,
    ) -> LoadedProject {
        let mut reader = Reader {
            base,
            find,
            moved: Cell::new(0),
            files: Vec::new(),
            samples: Vec::new(),
        };
        let mut tracks = reader.tracks(self.tracks);
        // The samples of the originals load at an unfreeze: the frozen track with the
        // same ID has no sampler.
        let sample_count = reader.samples.len();
        let mut frozen = reader.tracks(self.frozen);
        reader.samples.truncate(sample_count);
        // Each table of the file loads on its own: equal tables share one copy.
        sounder_core::wave::share_tables(
            (tracks.iter_mut().chain(&mut frozen))
                .filter_map(|t| t.instrument.as_mut())
                .map(|i| &mut i.waves),
        );
        let find = |file: &Path| reader.path(file);
        for item in &mut self.returns {
            change_impulse_files(&mut item.devices, &find);
        }
        change_impulse_files(&mut self.master_devices, &find);
        let scene_count = self.scenes.len();
        let mut project = Project::from_parts(ProjectParts {
            tracks,
            frozen,
            returns: self.returns,
            scenes: self.scenes,
            master: self.master,
            master_devices: self.master_devices,
        });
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
            id: self.id,
            added_scenes: project.scenes().len() - scene_count,
            project,
            moved_files: reader.moved.get(),
            transport: self.transport,
            files: reader.files,
            samples: reader.samples,
            midi_map: self.midi_map,
            key_map: self.key_map,
            notes,
            last_edits,
        }
    }
}

/// Makes the tracks of a project from the file data, and collects the files to import.
struct Reader<'a> {
    /// The project folder.
    base: Option<&'a Path>,
    /// Gives the path to use for a full path.
    find: &'a dyn Fn(&Path) -> PathBuf,
    /// The number of paths that `find` changed.
    moved: Cell<usize>,
    /// See [`LoadedProject::files`].
    files: Vec<PathBuf>,
    /// See [`LoadedProject::samples`].
    samples: Vec<(TrackId, usize, PathBuf)>,
}

impl Reader<'_> {
    /// Give the path to use for a path of the file.
    fn path(&self, file: &Path) -> PathBuf {
        let file = resolve_path(file, self.base);
        let found = (self.find)(&file);
        if found != file {
            self.moved.set(self.moved.get() + 1);
        }
        found
    }

    fn tracks(&mut self, tracks: Vec<TrackFile>) -> Vec<TrackModel> {
        tracks.into_iter().map(|track| self.track(track)).collect()
    }

    fn track(&mut self, mut track: TrackFile) -> TrackModel {
        change_impulse_files(&mut track.devices, &|file| self.path(file));
        let clips = self.clips(track.clips);
        let takes = track.takes.into_iter().map(|lane| TakeLane {
            name: lane.name,
            clips: self.clips(lane.clips),
        });
        let takes = takes.collect();
        let slots = track.slots.into_iter();
        let slots = slots.map(|slot| Some(self.slot(slot?))).collect();
        let instrument = track.instrument.map(|i| self.instrument(i, track.id));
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
            height: track.height.and_then(clamp_track_height),
            lanes_folded: track.lanes_folded,
        }
    }

    fn clips(&mut self, clips: Vec<ClipFile>) -> Vec<TimelineClip> {
        clips.into_iter().map(|clip| self.clip(clip)).collect()
    }

    fn clip(&mut self, clip: ClipFile) -> TimelineClip {
        let (file, content) = match clip.content {
            ClipContentFile::Midi(midi) => (None, TimelineContent::Midi(midi)),
            ClipContentFile::Audio {
                audio,
                warp,
                warp_mode,
                markers,
                transpose,
            } => {
                let (file, model) = self.audio(audio);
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
    }

    fn slot(&mut self, slot: SlotFile) -> SlotModel {
        let (file, clip) = match slot.content {
            SlotContentFile::Midi(clip) => (None, SlotClip::Midi(Arc::new(clip))),
            SlotContentFile::Audio(audio) => {
                let (file, model) = self.audio(audio);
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
    }

    /// Give the source file and a clip with placeholder audio.
    fn audio(&mut self, audio: AudioRef) -> (PathBuf, ClipModel) {
        let file = self.path(&audio.file);
        if !self.files.contains(&file) {
            self.files.push(file.clone());
        }
        let clip = ClipModel {
            source: ClipSource::placeholder(audio.sample_rate),
            sample_rate: audio.sample_rate,
            params: audio.params,
        };
        (file, clip)
    }

    /// Give the instrument of `track`. Its samples have placeholder audio.
    fn instrument(&mut self, mut instrument: InstrumentFile, track: TrackId) -> InstrumentModel {
        let mut samples = Vec::with_capacity(instrument.samples.len());
        for (index, file) in instrument.samples.into_iter().enumerate() {
            samples.push(file.map(|file| {
                let file = self.path(&file);
                self.samples.push((track, index, file.clone()));
                let audio = Arc::new(AudioBuffer::new(PLACEHOLDER_RATE, Vec::new()));
                SamplerSample {
                    warp: instrument.sample_warps.get(index).copied().flatten(),
                    ..SamplerSample::new(audio, Some(file))
                }
            }));
        }
        let path = |file: &Path| self.path(file);
        for devices in &mut instrument.pad_chains {
            change_impulse_files(devices, &path);
        }
        let mut rack = instrument.rack;
        if let Some(rack) = &mut rack {
            change_rack_files(rack, &path);
            rack.normalize_patches();
        }
        InstrumentModel {
            kind: instrument.kind,
            params: instrument.params,
            samples,
            plugin: plugin_paths(instrument.plugin, path),
            rack,
            pad_chains: instrument.pad_chains,
            zones: instrument.zones,
            mods: instrument.mods.normalized(),
            waves: instrument.waves.normalized(),
            route: instrument.route.normalized(),
            patch: instrument.patch.map(|p| Box::new(p.normalized())),
            compare: instrument.compare.map(|c| c.with_paths(path)),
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
