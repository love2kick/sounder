//! From the project to the text of its file.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use crate::clip::ClipModel;
use crate::device::DeviceModel;
use crate::midi::{InstrumentModel, MidiClip};
use crate::project::{ChannelTarget, Project, ReturnModel, TrackId, TrackModel};
use crate::session::{SlotClip, SlotModel};
use crate::timeline::{TimelineClip, TimelineContent};

use super::file_types::{
    AudioRef, ClipContentFile, ClipFile, InstrumentFile, ProjectFile, SlotContentFile, SlotFile,
    TakeLaneFile, TrackFile, TransportFile,
};
use super::paths::{change_impulse_files, plugin_paths, rack_paths, relative_path};
use super::{FORMAT_NAME, FORMAT_VERSION, ProjectFileError};

/// The depth of the values that the text puts on separate lines.
const TEXT_DEPTH: usize = 5;

impl ProjectFile {
    /// Make the file data of a project.
    ///
    /// `base` is the project folder: paths of files in it become relative.
    /// Gives also a message for each part that the file cannot keep (an audio
    /// clip without a source file).
    pub fn new(
        project: &Project,
        transport: TransportFile,
        base: Option<&Path>,
    ) -> (Self, Vec<String>) {
        let mut writer = Writer {
            base,
            warnings: Vec::new(),
        };
        let tracks = writer.tracks(project.tracks());
        let frozen = writer.tracks(project.frozen_originals());
        let master_devices = project.devices(ChannelTarget::Master).unwrap_or_default();
        let master_devices = writer.devices(master_devices);
        let returns = project.returns().iter().map(|item| ReturnModel {
            devices: writer.devices(&item.devices),
            ..item.clone()
        });
        let returns = returns.collect();
        let song = project.song();
        let file = Self {
            format: FORMAT_NAME.to_owned(),
            version: FORMAT_VERSION,
            saved_by: Some(format!("Sounder {}", env!("CARGO_PKG_VERSION"))),
            id: None,
            transport,
            master: *project.master(),
            master_devices,
            returns,
            scenes: project.scenes().to_vec(),
            tracks,
            midi_map: Vec::new(),
            key_map: Vec::new(),
            crossfader: project.crossfader(),
            locators: song.locators.clone(),
            tempo_points: song.tempo.clone(),
            signature_changes: song.signatures.clone(),
            grooves: song.grooves.clone(),
            master_automation: song.master_automation.clone(),
            master_lanes_folded: song.master_lanes_folded,
            scale: song.scale,
            last_pass_only: song.last_pass_only,
            captures: song.captures,
            collapsed: song.collapsed.clone(),
            frozen,
            notes: Vec::new(),
            last_edits: None,
        };
        (file, writer.warnings)
    }

    /// Give the file as RON text.
    ///
    /// # Errors
    ///
    /// Gives an error if a value cannot be written, for example a number that is not finite.
    pub fn to_text(&self) -> Result<String, ProjectFileError> {
        // Deeper values (parameter lists, notes, points) stay on one line: the file is shorter.
        // The same line ends on each system.
        let config = ron::ser::PrettyConfig::new()
            .new_line("\n")
            .indentor("  ".to_owned())
            .depth_limit(TEXT_DEPTH);
        ron::ser::to_string_pretty(self, config).map_err(|e| ProjectFileError::Parse(e.to_string()))
    }
}

/// Makes the file data of the tracks.
struct Writer<'a> {
    /// The project folder.
    base: Option<&'a Path>,
    /// A message for each part that the file cannot keep.
    warnings: Vec<String>,
}

impl Writer<'_> {
    fn tracks(&mut self, tracks: &[TrackModel]) -> Vec<TrackFile> {
        tracks.iter().map(|track| self.track(track)).collect()
    }

    fn track(&mut self, track: &TrackModel) -> TrackFile {
        let clips = self.clips(&track.clips);
        let takes = track.takes.iter().map(|lane| TakeLaneFile {
            name: lane.name.clone(),
            clips: self.clips(&lane.clips),
        });
        let takes = takes.collect();
        let slots = track.slots.iter();
        let slots = slots
            .map(|slot| self.slot(slot.as_ref()?, track.id))
            .collect();
        TrackFile {
            id: track.id,
            name: track.name.clone(),
            color: track.color,
            midi: track.midi,
            instrument: track.instrument.as_ref().map(|i| self.instrument(i)),
            armed: track.armed,
            midi_out: false,
            midi_input: track.midi_input.clone(),
            monitor: track.monitor,
            midi_output: track.midi_output.clone(),
            channel: track.channel,
            sends: track.sends.clone(),
            devices: self.devices(&track.devices),
            automation: track.automation.clone(),
            clips,
            slots,
            routing: track.routing.clone(),
            takes,
            height: track.height,
            lanes_folded: track.lanes_folded,
        }
    }

    fn clips(&mut self, clips: &[TimelineClip]) -> Vec<ClipFile> {
        clips.iter().filter_map(|clip| self.clip(clip)).collect()
    }

    /// Give the file data of a timeline clip, or `None` with a warning for an
    /// audio clip without a source file.
    fn clip(&mut self, clip: &TimelineClip) -> Option<ClipFile> {
        let content = match (&clip.content, &clip.file) {
            (TimelineContent::Midi(midi), _) => ClipContentFile::Midi(midi.clone()),
            (TimelineContent::Audio(audio), Some(file)) => ClipContentFile::Audio {
                audio: self.audio(file, &audio.clip),
                warp: audio.warp,
                warp_mode: audio.warp_mode,
                markers: audio.markers.clone(),
                transpose: audio.transpose,
            },
            (TimelineContent::Audio(_), None) => {
                self.warnings.push(format!(
                    "Clip {} ({}) has no source file. The project file does not keep it.",
                    clip.id, clip.name
                ));
                return None;
            }
        };
        Some(ClipFile {
            id: clip.id,
            name: clip.name.clone(),
            color: clip.color,
            content,
            envelopes: clip.envelopes.clone(),
        })
    }

    /// Give the file data of a clip slot of `track`, or `None` with a warning for an
    /// audio clip without a source file.
    fn slot(&mut self, slot: &SlotModel, track: TrackId) -> Option<SlotFile> {
        let content = match (&slot.clip, &slot.file) {
            (SlotClip::Midi(clip), _) => SlotContentFile::Midi(MidiClip::clone(clip)),
            (SlotClip::Audio(audio), Some(file)) => {
                SlotContentFile::Audio(self.audio(file, &audio.clip))
            }
            (SlotClip::Audio(_), None) => {
                self.warnings.push(format!(
                    "Slot {} of track {track} has no source file. The project file does not keep it.",
                    slot.name
                ));
                return None;
            }
        };
        let audio = slot.clip.audio();
        Some(SlotFile {
            name: slot.name.clone(),
            mode: slot.mode,
            envelopes: slot.envelopes.clone(),
            launch: slot.launch,
            line: slot.line,
            color: slot.color,
            content,
            warp: audio.and_then(|a| a.warp),
            warp_mode: audio.map(|a| a.warp_mode).unwrap_or_default(),
            markers: audio.map(|a| a.markers.clone()).unwrap_or_default(),
            transpose: audio.map_or(0.0, |a| a.transpose),
        })
    }

    /// Give the devices with the paths of their impulse files for the project folder.
    fn devices(&self, devices: &[DeviceModel]) -> Vec<DeviceModel> {
        let mut devices = devices.to_vec();
        change_impulse_files(&mut devices, &|file| relative_path(file, self.base));
        devices
    }

    fn audio(&self, file: &Path, clip: &ClipModel) -> AudioRef {
        AudioRef {
            file: relative_path(file, self.base),
            sample_rate: clip.sample_rate,
            params: clip.params,
        }
    }

    fn instrument(&self, instrument: &InstrumentModel) -> InstrumentFile {
        let path = |file: &Path| relative_path(file, self.base);
        let samples = instrument.samples.iter().map(Option::as_ref);
        let has_warp = samples.clone().flatten().any(|s| s.warp.is_some());
        let sample_warps = if has_warp {
            samples.clone().map(|s| s.and_then(|s| s.warp)).collect()
        } else {
            Vec::new()
        };
        InstrumentFile {
            kind: instrument.kind,
            params: instrument.params.clone(),
            sample: None,
            samples: samples
                .map(|sample| sample.and_then(|s| s.file.as_deref()).map(path))
                .collect(),
            plugin: plugin_paths(instrument.plugin.clone(), path),
            rack: rack_paths(instrument.rack.clone(), path),
            pad_chains: (instrument.pad_chains.iter())
                .map(|devices| self.devices(devices))
                .collect(),
            zones: instrument.zones.clone(),
            sample_warps,
            mods: instrument.mods.clone(),
            waves: instrument.waves.clone(),
            route: instrument.route.clone(),
            patch: instrument.patch.clone(),
            compare: instrument.compare.clone().map(|c| c.with_paths(path)),
        }
    }
}

/// Write `text` to `path` atomically: into a temporary file in the same
/// folder first, then a rename. A crash during the write never leaves a
/// half-written file at `path`.
///
/// # Errors
///
/// Gives an error if the folder does not exist or a file operation fails.
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the path has no file name"))?;
    let mut temp_name = std::ffi::OsString::from(".");
    temp_name.push(name);
    temp_name.push(format!(".{}.tmp", std::process::id()));
    let temp = path.with_file_name(temp_name);
    let result = (|| {
        let mut file = File::create(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
