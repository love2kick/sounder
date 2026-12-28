//! From the project to the text of its file.

use std::fs;
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;

use crate::clip::ClipModel;
use crate::midi::MidiClip;
use crate::project::Project;
use crate::session::SlotClip;
use crate::timeline::{TimelineClip, TimelineContent};

use super::file_types::{
    AudioRef, ClipContentFile, ClipFile, InstrumentFile, ProjectFile, SlotContentFile, SlotFile,
    TakeLaneFile, TrackFile, TransportFile,
};
use super::paths::{plugin_paths, rack_paths, relative_path};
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
        let mut warnings = Vec::new();
        let audio_ref = |file: &Path, clip: &ClipModel| AudioRef {
            file: relative_path(file, base),
            sample_rate: clip.sample_rate,
            params: clip.params,
        };
        let mut tracks: Vec<TrackFile> = project
            .tracks()
            .iter()
            .chain(project.frozen_originals())
            .map(|track| {
                let clips = track
                    .clips
                    .iter()
                    .filter_map(|clip| clip_file(clip, base, &mut warnings))
                    .collect();
                let takes = track
                    .takes
                    .iter()
                    .map(|lane| TakeLaneFile {
                        name: lane.name.clone(),
                        clips: lane
                            .clips
                            .iter()
                            .filter_map(|clip| clip_file(clip, base, &mut warnings))
                            .collect(),
                    })
                    .collect();
                let slots = track
                    .slots
                    .iter()
                    .map(|slot| {
                        let slot = slot.as_ref()?;
                        let content = match (&slot.clip, &slot.file) {
                            (SlotClip::Midi(clip), _) => SlotContentFile::Midi(MidiClip::clone(clip)),
                            (SlotClip::Audio(audio), Some(file)) => SlotContentFile::Audio(audio_ref(file, &audio.clip)),
                            (SlotClip::Audio(_), None) => {
                                warnings.push(format!(
                                    "Slot {} of track {} has no source file. The project file does not keep it.",
                                    slot.name, track.id
                                ));
                                return None;
                            }
                        };
                        Some(SlotFile {
                            name: slot.name.clone(),
                            mode: slot.mode,
                            envelopes: slot.envelopes.clone(),
                            launch: slot.launch,
                            line: slot.line,
                            color: slot.color,
                            content,
                            warp: slot.clip.audio().and_then(|a| a.warp),
                            warp_mode: slot.clip.audio().map(|a| a.warp_mode).unwrap_or_default(),
                            markers: slot.clip.audio().map(|a| a.markers.clone()).unwrap_or_default(),
                            transpose: slot.clip.audio().map_or(0.0, |a| a.transpose),
                        })
                    })
                    .collect();
                TrackFile {
                    id: track.id,
                    name: track.name.clone(),
                    color: track.color,
                    midi: track.midi,
                    instrument: track.instrument.as_ref().map(|instrument| InstrumentFile {
                        kind: instrument.kind,
                        params: instrument.params.clone(),
                        sample: None,
                        samples: instrument
                            .samples
                            .iter()
                            .map(|sample| {
                                sample
                                    .as_ref()
                                    .and_then(|s| s.file.as_deref())
                                    .map(|file| relative_path(file, base))
                            })
                            .collect(),
                        plugin: plugin_paths(instrument.plugin.clone(), |f| relative_path(f, base)),
                        rack: rack_paths(instrument.rack.clone(), |f| relative_path(f, base)),
                        pad_chains: instrument.pad_chains.clone(),
                        zones: instrument.zones.clone(),
                        sample_warps: if instrument.samples.iter().flatten().any(|s| s.warp.is_some())
                        {
                            instrument
                                .samples
                                .iter()
                                .map(|s| s.as_ref().and_then(|s| s.warp))
                                .collect()
                        } else {
                            Vec::new()
                        },
                        mods: instrument.mods.clone(),
                        waves: instrument.waves.clone(),
                        route: instrument.route.clone(),
                        patch: instrument.patch.clone(),
                        compare: (instrument.compare.clone())
                            .map(|c| c.with_paths(|f| relative_path(f, base))),
                    }),
                    armed: track.armed,
                    midi_out: false,
                    midi_input: track.midi_input.clone(),
                    monitor: track.monitor,
                    midi_output: track.midi_output.clone(),
                    channel: track.channel,
                    sends: track.sends.clone(),
                    devices: track.devices.clone(),
                    automation: track.automation.clone(),
                    clips,
                    slots,
                    routing: track.routing.clone(),
                    takes,
                    height: track.height,
                    lanes_folded: track.lanes_folded,
                }
            })
            .collect();
        let frozen = tracks.split_off(project.tracks().len());
        let file = Self {
            format: FORMAT_NAME.to_owned(),
            version: FORMAT_VERSION,
            saved_by: Some(format!("Sounder {}", env!("CARGO_PKG_VERSION"))),
            transport,
            master: *project.master(),
            master_devices: project
                .devices(crate::project::ChannelTarget::Master)
                .unwrap_or_default()
                .to_vec(),
            returns: project.returns().to_vec(),
            scenes: project.scenes().to_vec(),
            tracks,
            midi_map: Vec::new(),
            key_map: Vec::new(),
            crossfader: project.crossfader(),
            locators: project.song().locators.clone(),
            tempo_points: project.song().tempo.clone(),
            signature_changes: project.song().signatures.clone(),
            grooves: project.song().grooves.clone(),
            master_automation: project.song().master_automation.clone(),
            master_lanes_folded: project.song().master_lanes_folded,
            scale: project.song().scale,
            last_pass_only: project.song().last_pass_only,
            captures: project.song().captures,
            collapsed: project.song().collapsed.clone(),
            frozen,
            notes: Vec::new(),
            last_edits: None,
        };
        (file, warnings)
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

/// Give the file data of a timeline clip, or `None` with a warning for an
/// audio clip without a source file.
fn clip_file(
    clip: &TimelineClip,
    base: Option<&Path>,
    warnings: &mut Vec<String>,
) -> Option<ClipFile> {
    let content = match &clip.content {
        TimelineContent::Midi(midi) => ClipContentFile::Midi(midi.clone()),
        TimelineContent::Audio(audio) => {
            let Some(file) = &clip.file else {
                warnings.push(format!(
                    "Clip {} ({}) has no source file. The project file does not keep it.",
                    clip.id, clip.name
                ));
                return None;
            };
            ClipContentFile::Audio {
                audio: AudioRef {
                    file: relative_path(file, base),
                    sample_rate: audio.clip.sample_rate,
                    params: audio.clip.params,
                },
                warp: audio.warp,
                warp_mode: audio.warp_mode,
                markers: audio.markers.clone(),
                transpose: audio.transpose,
            }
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
