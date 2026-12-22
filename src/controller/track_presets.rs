//! Track presets: save a track without its clips, add it to a project, and
//! the preset for new MIDI tracks.
//!
//! A track preset file is a project file with one track (see
//! [`sounder_model::track_preset`]). The files are in `presets/tracks/` in the
//! data folder and in the factory folder. The sample files keep their place:
//! the preset has their paths, as other presets do.

use std::path::{Path, PathBuf};

use sounder_engine::{InstrumentKind, TrackId};
use sounder_model::TRACK_PRESET_EXTENSION;
use sounder_model::project_file::{LoadedProject, write_atomic};

use super::project::{read_project, transport_file};
use super::{Controller, InstrumentChoice, NewTrack, NoticeKind};
use crate::importer::ImportKind;
use crate::presets;

/// The name of a preset file for people.
fn preset_name(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Read a track preset and check that it has a track.
fn read_track_preset(path: &Path) -> Result<LoadedProject, String> {
    let loaded = read_project(path)?;
    if loaded.project.tracks().is_empty() {
        return Err(format!("{} is not a track preset.", path.display()));
    }
    Ok(loaded)
}

impl Controller {
    /// Save track `id` as the user preset `name`: the instrument, the devices,
    /// the color, the volume, the pan, the sends and the routing. The clips and the automation are
    /// not in the preset. A preset with the same name is replaced.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist, the name is empty or the
    /// file cannot be written.
    pub fn save_track_preset(&mut self, id: TrackId, name: &str) -> Result<PathBuf, String> {
        let root = presets::user_root().ok_or("The data folder is unknown.")?;
        self.write_track_preset(id, name, &root)
    }

    /// Save a track preset below the preset folder `root`.
    pub(crate) fn write_track_preset(
        &mut self,
        id: TrackId,
        name: &str,
        root: &Path,
    ) -> Result<PathBuf, String> {
        let name = name.trim();
        if name.is_empty() || name.starts_with('.') || name.contains(['/', '\\']) {
            return Err("Give the preset a name without / and \\, and no dot at the start.".into());
        }
        // The preset gets the current plugin states, not the states of the last save.
        self.store_plugin_states();
        let mut preset = self
            .project
            .track_preset(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        let first = preset.tracks()[0].id;
        if let Some(track) = preset.track_mut(first) {
            track.name = name.to_owned();
        }
        let folder = root.join(presets::TRACKS_FOLDER);
        std::fs::create_dir_all(&folder)
            .map_err(|e| format!("Cannot make the folder {}: {e}.", folder.display()))?;
        let path = folder.join(format!("{name}.{TRACK_PRESET_EXTENSION}"));
        // The transport is not a part of the preset.
        let transport = transport_file(&Default::default());
        let (file, warnings) = sounder_model::ProjectFile::new(&preset, transport, Some(&folder));
        let text = file.to_text().map_err(|e| e.to_string())?;
        write_atomic(&path, &text).map_err(|e| format!("Cannot save {}: {e}", path.display()))?;
        for warning in warnings {
            self.notice(NoticeKind::Error, warning);
        }
        self.notice(
            NoticeKind::Info,
            format!("Saved the track preset '{name}'. It is in the browser under Tracks."),
        );
        Ok(path)
    }

    /// Add the track of the preset file `path` after track `after`, or at the
    /// end, as one undo step. A notice names the sends and connections to
    /// tracks that this project does not have. Give the new track.
    ///
    /// # Errors
    ///
    /// Gives a message if the file is not a track preset or `after` does not exist.
    pub fn add_track_preset(
        &mut self,
        path: &Path,
        after: Option<TrackId>,
    ) -> Result<TrackId, String> {
        let loaded = read_track_preset(path)?;
        let index = match after {
            Some(after) => {
                self.project
                    .track_index(after)
                    .ok_or_else(|| format!("Track {after} is gone. Select another track."))?
                    + 1
            }
            None => self.project.tracks().len(),
        };
        let first = loaded.project.tracks()[0].id;
        self.checkpoint("Add track preset", None);
        let (id, left_out) = self
            .project
            .add_track_preset(index, &loaded.project)
            .ok_or_else(|| format!("{} is not a track preset.", path.display()))?;
        let mut midi = false;
        if let Some(track) = self.project.track_mut(id) {
            track.name = preset_name(path);
            midi = track.is_midi();
        }
        self.rebuild_graph();
        for (track, index, file) in loaded.samples {
            if track == first
                && let Err(message) =
                    self.start_project_import(file, ImportKind::ReloadSample(id, index))
            {
                tracing::debug!(message, "Import waits for the audio output");
            }
        }
        if midi {
            // A new MIDI track is ready to play the MIDI input.
            let _ = self.set_keys_track(id);
        }
        if !left_out.is_empty() {
            self.notice(
                NoticeKind::Info,
                format!(
                    "The track preset '{}' came without its {}: this project has no fitting track.",
                    preset_name(path),
                    left_out.join(", ")
                ),
            );
        }
        Ok(id)
    }

    /// The track preset for new MIDI tracks, or `None` for the factory default
    /// (a track with Synth).
    pub fn default_midi_track(&self) -> Option<&Path> {
        self.default_midi_track.as_deref()
    }

    /// Set the track preset for new MIDI tracks without a check, from the settings.
    pub fn set_default_midi_track(&mut self, path: Option<PathBuf>) {
        self.default_midi_track = path;
    }

    /// Check that a file is a preset of a MIDI track, for the default MIDI track.
    ///
    /// # Errors
    ///
    /// Gives a message if the file is not a track preset or its track is an audio track.
    pub fn check_midi_track_preset(path: &Path) -> Result<(), String> {
        let loaded = read_track_preset(path)?;
        if loaded.project.tracks()[0].is_midi() {
            Ok(())
        } else {
            Err(format!(
                "{} is not a preset of a MIDI track. Select another preset.",
                preset_name(path)
            ))
        }
    }

    /// Add the default MIDI track after track `after`, or at the end. A
    /// default preset that does not load gives a notice and the factory default.
    ///
    /// # Errors
    ///
    /// Gives a message if `after` does not exist.
    pub fn add_default_midi_track(&mut self, after: Option<TrackId>) -> Result<TrackId, String> {
        if let Some(path) = self.default_midi_track.clone() {
            match self.add_track_preset(&path, after) {
                Ok(id) => return Ok(id),
                Err(message) => self.notice(
                    NoticeKind::Error,
                    format!("The default MIDI track does not load: {message}"),
                ),
            }
        }
        let synth = InstrumentChoice::Builtin(InstrumentKind::Synth2);
        self.add_track(NewTrack::Midi(Some(synth)), after)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use sounder_engine::{ChannelTarget, DeviceKind};

    use super::*;
    use crate::browser::BrowserItem;
    use crate::controller::browser::Place;
    use crate::controller::{DeviceChoice, offline_controller};

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "sounder-track-preset-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// B5: a saved track comes back in another project through the browser
    /// item, with its devices and values. The missing return track is told.
    /// One undo removes the track.
    #[test]
    fn a_track_preset_moves_a_track_to_another_project() {
        let root = folder("move");
        let mut c = offline_controller();
        let synth = InstrumentChoice::Builtin(InstrumentKind::Synth2);
        let track = c.add_track(NewTrack::Midi(Some(synth)), None).unwrap();
        let device = c
            .insert_device(
                ChannelTarget::Track(track),
                None,
                &DeviceChoice::Builtin(DeviceKind::Clipper),
            )
            .unwrap();
        c.set_device_param(device, 0, 7.5).unwrap();
        let echo = c.add_return("Echo");
        c.project.track_mut(track).unwrap().sends = vec![sounder_model::SendModel {
            target: echo,
            level: 0.5,
            pre_fader: false,
        }];
        c.insert_timeline_midi_clip(track, 0.0, 3_840.0).unwrap();
        assert!(c.write_track_preset(track, " ", &root).is_err());
        assert!(c.write_track_preset(track, "a/b", &root).is_err());
        let path = c.write_track_preset(track, "Dirty lead", &root).unwrap();

        let mut other = offline_controller();
        let first = other.add_track(NewTrack::Audio, None).unwrap();
        other.add_track(NewTrack::Audio, None).unwrap();
        other.take_notices();
        let item = BrowserItem::Track(path.clone());
        let plan = other.plan_item_drop(&item, Place::Track(first)).unwrap();
        assert!(plan.doing.contains("Dirty lead"), "{plan:?}");
        other.use_item(&item, Place::Track(first)).unwrap();
        let tracks = other.project().tracks();
        assert_eq!(tracks.len(), 3);
        assert_eq!(tracks[1].name, "Dirty lead");
        assert_eq!(tracks[1].devices[0].params[0], 7.5);
        assert!(tracks[1].clips.is_empty() && tracks[1].sends.is_empty());
        let notices = other.take_notices();
        assert!(
            notices.iter().any(|n| n.text.contains("send to Echo")),
            "{notices:?}"
        );
        other.undo().unwrap();
        assert_eq!(other.project().tracks().len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// B5: a sampler track finds its sample file again: the preset has the
    /// path, and the add starts the import.
    #[test]
    fn a_track_preset_loads_its_samples() {
        let root = folder("samples");
        std::fs::create_dir_all(&root).unwrap();
        let sample = root.join("hit.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&sample, spec).unwrap();
        (0..4_800).for_each(|_| writer.write_sample(8_000_i16).unwrap());
        writer.finalize().unwrap();
        let wait = |c: &mut Controller, track: TrackId| {
            let end = Instant::now() + Duration::from_secs(20);
            loop {
                c.tick();
                let instrument = c.project().track(track).unwrap().instrument.as_ref();
                let frames = instrument
                    .and_then(|i| i.samples.first()?.as_ref())
                    .map_or(0, |s| s.buffer.frames());
                if frames == 4_800 {
                    return;
                }
                assert!(Instant::now() < end, "the sample does not load");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let mut c = offline_controller();
        let sampler = InstrumentChoice::Builtin(InstrumentKind::Sampler);
        let track = c.add_track(NewTrack::Midi(Some(sampler)), None).unwrap();
        c.load_sample(track, 0, sample).unwrap();
        wait(&mut c, track);
        let path = c.write_track_preset(track, "Hit", &root).unwrap();
        let mut other = offline_controller();
        let id = other.add_track_preset(&path, None).unwrap();
        // The test has no audio output: the import waits for its sample rate.
        other.start_waiting_imports(48_000);
        wait(&mut other, id);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// B5: the default MIDI track is the preset of the settings. A preset that
    /// is gone gives a message and the factory default.
    #[test]
    fn the_default_midi_track_is_a_preset_or_the_factory_track() {
        let root = folder("default");
        let mut c = offline_controller();
        let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
        let track = c.add_track(NewTrack::Midi(Some(drums)), None).unwrap();
        let audio = c.add_track(NewTrack::Audio, None).unwrap();
        let path = c.write_track_preset(track, "My drums", &root).unwrap();
        let audio = c.write_track_preset(audio, "My audio", &root).unwrap();
        assert!(Controller::check_midi_track_preset(&path).is_ok());
        assert!(Controller::check_midi_track_preset(&audio).is_err());
        let kind = |c: &Controller, id| {
            let track = c.project().track(id).unwrap();
            track.instrument.as_ref().unwrap().kind
        };
        let id = c.add_default_midi_track(None).unwrap();
        assert_eq!(kind(&c, id), InstrumentKind::Synth2);
        c.set_default_midi_track(Some(path));
        let id = c.add_default_midi_track(Some(track)).unwrap();
        assert_eq!(kind(&c, id), InstrumentKind::Drums);
        assert_eq!(c.project().track_index(id), Some(1));
        c.set_default_midi_track(Some(root.join("gone.soundertrack")));
        c.take_notices();
        let id = c.add_default_midi_track(None).unwrap();
        assert_eq!(kind(&c, id), InstrumentKind::Synth2);
        assert!(c.take_notices().iter().any(|n| n.kind == NoticeKind::Error));
        let _ = std::fs::remove_dir_all(&root);
    }
}
