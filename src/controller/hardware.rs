//! Instruments and hardware: sampler zones from a folder, the impulse files of
//! convolution reverbs, the latency measure of external instruments.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sounder_dsp::external;
use sounder_engine::{DeviceId, DeviceKind, impulses};
use sounder_io::import::{ImportedAudio, ImportedSource};
use sounder_model::{InstrumentKind, SampleZone, SamplerSample, TrackId};

use super::undo::Step;
use super::{Controller, NoticeKind, file_name};
use crate::importer::ImportKind;

/// The file name extensions of the audio files in a sample folder.
const AUDIO_EXTENSIONS: &[&str] = &["wav", "wave", "aif", "aiff", "flac", "mp3", "ogg"];

/// The most files that a sample folder can give.
const MAX_FOLDER_FILES: usize = 512;

/// The time after the start of a measure when the old results of the engine are gone.
const MEASURE_SETTLE: Duration = Duration::from_millis(150);

/// The longest time that a measure takes.
const MEASURE_TIMEOUT: Duration = Duration::from_secs(3);

/// The state of the hardware functions.
#[derive(Debug, Default)]
pub(super) struct HardwareState {
    /// The external instrument that measures its latency, and the start time.
    measure: Option<(TrackId, Instant)>,
    /// The impulse files that load now, with the sample rate of the import.
    loading: HashSet<(PathBuf, u32)>,
}

impl Controller {
    /// Map the audio files of `folder` to the zones of the sampler of a track
    /// by their names (see [`sounder_model::zones`]) and load them. Give the
    /// number of zones. One undo step.
    ///
    /// Without an audio output the files load when the output starts.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no sampler, the folder cannot be
    /// read, or no file name has a note.
    pub fn load_sample_folder(&mut self, track: TrackId, folder: &Path) -> Result<usize, String> {
        self.sampler_of(track)?;
        let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
            .map_err(|e| format!("Cannot read the folder {}: {e}.", folder.display()))?
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| AUDIO_EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
            })
            .collect();
        files.sort();
        files.truncate(MAX_FOLDER_FILES);
        let names: Vec<String> = files.iter().map(|f| file_name(f)).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut zones = sounder_model::zones::zones_from_names(&names);
        if zones.is_empty() {
            return Err(format!(
                "No file in {} has a note in its name. Name it piano_C3.wav.",
                folder.display()
            ));
        }
        // Only the files of the zones go into the sampler, in the order of the folder.
        let mut used: Vec<usize> = zones.iter().map(|z| z.sample).collect();
        used.sort_unstable();
        used.dedup();
        for zone in &mut zones {
            zone.sample = used.iter().position(|&i| i == zone.sample).unwrap_or(0);
        }
        let samples: Vec<PathBuf> = used.iter().map(|&i| files[i].clone()).collect();
        self.edit(Step::graph("Load sample folder"), |project| {
            if let Some(instrument) = project.track_mut(track).and_then(|t| t.instrument.as_mut()) {
                instrument.samples = samples
                    .iter()
                    .map(|file| {
                        Some(SamplerSample {
                            // A placeholder until the import: the engine plays no buffer of another rate.
                            buffer: std::sync::Arc::new(sounder_core::buffer::AudioBuffer::new(
                                1,
                                Vec::new(),
                            )),
                            file: Some(file.clone()),
                            warp: None,
                            render: None,
                        })
                    })
                    .collect();
                instrument.zones = zones.clone();
            }
        });
        for (index, file) in samples.into_iter().enumerate() {
            // Without an audio output the file waits for its start.
            let _ = self.start_project_import(file, ImportKind::ReloadSample(track, index));
        }
        let count = zones.len();
        self.notice(
            NoticeKind::Info,
            format!(
                "Sampler: {count} zones from {}. The samples load now.",
                folder.display()
            ),
        );
        Ok(count)
    }

    /// Set the zones of the sampler of a track. Each zone must name a sample
    /// of the sampler. An empty list plays sample 0 on all keys.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no sampler or a zone is not valid.
    pub fn set_sample_zones(
        &mut self,
        track: TrackId,
        zones: Vec<SampleZone>,
    ) -> Result<(), String> {
        let count = self.sampler_of(track)?;
        for (index, zone) in zones.iter().enumerate() {
            let number = index + 1;
            if zone.sample >= count {
                return Err(format!(
                    "Zone {number} has no sample. Load the sample first."
                ));
            }
            if zone.keys.0 > zone.keys.1 || zone.keys.1 > 127 || zone.root > 127 {
                return Err(format!(
                    "Zone {number}: the keys are from 0 to 127, low to high."
                ));
            }
            if zone.velocities.0 > zone.velocities.1 || zone.velocities.1 > 127 {
                return Err(format!(
                    "Zone {number}: the velocities are from 1 to 127, low to high."
                ));
            }
        }
        self.edit(
            Step::graph("Sampler zones").merge(format!("zones {track}")),
            |project| {
                if let Some(instrument) =
                    project.track_mut(track).and_then(|t| t.instrument.as_mut())
                {
                    instrument.zones = zones;
                }
            },
        );
        Ok(())
    }

    /// Give the number of samples of the sampler of a track.
    fn sampler_of(&self, track: TrackId) -> Result<usize, String> {
        match self
            .project
            .track(track)
            .and_then(|t| t.instrument.as_ref())
        {
            Some(i) if i.kind == InstrumentKind::Sampler => Ok(i.samples.len()),
            _ => Err(format!(
                "Track {track} has no sampler. Add a sampler to the track first."
            )),
        }
    }

    /// Set the impulse file of a convolution reverb, or the factory space (`None`).
    ///
    /// # Errors
    ///
    /// Gives a message if the device is not a convolution reverb, or the audio
    /// output does not run.
    pub fn set_impulse(&mut self, device: DeviceId, file: Option<PathBuf>) -> Result<(), String> {
        let kind = self.project.device(device).map(|d| d.kind);
        if kind != Some(DeviceKind::Convolution) {
            return Err("Drop the impulse file on a convolution reverb.".to_owned());
        }
        self.edit(Step::graph("Impulse"), |project| {
            if let Some(model) = project.device_mut(device) {
                model.impulse = file;
            }
        });
        Ok(())
    }

    /// Start the import of each impulse file of the project that the engine
    /// does not have and that does not load now.
    pub(super) fn load_impulses(&mut self) {
        let Some(rate) = self.sample_rate() else {
            return;
        };
        let mut files = self.project.impulse_files();
        if files.is_empty() {
            return;
        }
        files.sort();
        files.dedup();
        let missing: Vec<PathBuf> = match impulses().lock() {
            Ok(store) => files
                .into_iter()
                .filter(|f| !store.contains_key(&(f.clone(), rate)))
                .collect(),
            Err(_) => return,
        };
        for file in missing {
            if self.hardware.loading.insert((file.clone(), rate)) {
                self.importer.start(file, ImportKind::Impulse, rate);
            }
        }
    }

    /// Keep the imported audio of an impulse file, then make a new graph.
    pub(super) fn set_impulse_audio(&mut self, path: &Path, audio: ImportedAudio) {
        self.hardware
            .loading
            .retain(|(file, _)| file.as_path() != path);
        let ImportedSource::Memory(buffer) = audio.source else {
            self.notice(
                NoticeKind::Error,
                format!(
                    "{} is too long for an impulse. Use a file of 10 s or less.",
                    file_name(path)
                ),
            );
            return;
        };
        let side = |channel: usize| {
            buffer
                .channel(channel)
                .or_else(|| buffer.channel(0))
                .map(<[f32]>::to_vec)
                .unwrap_or_default()
        };
        let sides = std::sync::Arc::new([side(0), side(1)]);
        if let Ok(mut store) = impulses().lock() {
            store.insert((path.to_owned(), buffer.sample_rate()), sides);
        }
        self.rebuild_graph();
    }

    /// Use the loaded audio of the impulse files also for their copies (`copied`: the old and
    /// the new path), so a reverb does not stop until its copy loads.
    pub(super) fn copy_impulse_audio(&self, copied: &HashMap<PathBuf, PathBuf>) {
        if let Ok(mut store) = impulses().lock() {
            let copies: Vec<_> = (store.iter())
                .filter_map(|((file, rate), audio)| {
                    let new = copied.get(file)?.clone();
                    Some(((new, *rate), std::sync::Arc::clone(audio)))
                })
                .collect();
            store.extend(copies);
        }
    }

    /// Start the latency measure of the external instrument of a track. Connect
    /// the audio output to the input of the instrument with a cable first.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no external instrument.
    pub fn measure_latency(&mut self, track: TrackId) -> Result<(), String> {
        let instrument = self
            .project
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .filter(|i| i.kind == InstrumentKind::External)
            .ok_or_else(|| format!("Track {track} has no external instrument."))?;
        let count = instrument
            .params
            .get(external::MEASURE)
            .copied()
            .unwrap_or(0.0);
        self.apply_instrument_param(track, external::MEASURE, (count + 1.0) % 1_000_000.0)?;
        self.hardware.measure = Some((track, Instant::now()));
        self.notice(
            NoticeKind::Info,
            "Measure: a click goes to the output. Connect the output to the input of the \
             instrument."
                .to_owned(),
        );
        Ok(())
    }

    /// Tell if the external instrument of a track measures its latency now.
    pub fn measures_latency(&self, track: TrackId) -> bool {
        self.hardware.measure.is_some_and(|(t, _)| t == track)
    }

    /// Use a display value of an instrument: the result of a latency measure.
    pub(super) fn measured(&mut self, track: TrackId, display: f32) {
        let Some((measuring, started)) = self.hardware.measure else {
            return;
        };
        if measuring != track || started.elapsed() < MEASURE_SETTLE {
            return;
        }
        if display >= 0.0 {
            self.hardware.measure = None;
            let result = self.set_instrument_param(track, external::LATENCY, display);
            if result.is_ok() {
                self.notice(
                    NoticeKind::Info,
                    format!("Latency of the instrument: {display:.1} ms."),
                );
            }
        } else if display <= -2.0 || started.elapsed() > MEASURE_TIMEOUT {
            self.hardware.measure = None;
            self.notice(
                NoticeKind::Error,
                "No click came back. Connect the output to the input channels of the \
                 instrument, then measure again."
                    .to_owned(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use sounder_engine::ChannelTarget;

    use super::*;
    use crate::controller::{DeviceChoice, InstrumentChoice, NewTrack, offline_controller};

    fn track_with(controller: &mut Controller, kind: InstrumentKind) -> TrackId {
        controller
            .add_track(NewTrack::Midi(Some(InstrumentChoice::Builtin(kind))), None)
            .unwrap()
    }

    #[test]
    fn a_folder_of_samples_maps_the_notes_in_one_undo_step() {
        let folder = sounder_test_dir::TestDir::new("zones");
        for name in [
            "p_C3.wav",
            "p_E3_v60.wav",
            "p_E3_v127.wav",
            "p_noise.wav",
            "notes.txt",
        ] {
            std::fs::write(folder.join(name), b"").unwrap();
        }
        let mut controller = offline_controller();
        let track = track_with(&mut controller, InstrumentKind::Sampler);
        assert_eq!(controller.load_sample_folder(track, &folder), Ok(3));
        let instrument = controller
            .project()
            .track(track)
            .and_then(|t| t.instrument.clone())
            .unwrap();
        // The file without a note and the text file are not used.
        assert_eq!(instrument.samples.len(), 3);
        let file = |index: usize| {
            instrument
                .sample(index)
                .and_then(|s| s.file.as_ref())
                .and_then(|f| f.file_name())
                .map(|n| n.to_string_lossy().into_owned())
        };
        let c3 = instrument.zones.iter().find(|z| z.root == 60).unwrap();
        assert_eq!(file(c3.sample).as_deref(), Some("p_C3.wav"));
        let soft = instrument
            .zones
            .iter()
            .find(|z| z.root == 64 && z.velocities == (1, 60))
            .unwrap();
        assert_eq!(file(soft.sample).as_deref(), Some("p_E3_v60.wav"));
        controller.undo().unwrap();
        let instrument = controller
            .project()
            .track(track)
            .unwrap()
            .instrument
            .clone()
            .unwrap();
        assert!(instrument.zones.is_empty());

        // A folder without notes in the names and a track without a sampler are refused.
        std::fs::remove_file(folder.join("p_C3.wav")).unwrap();
        std::fs::remove_file(folder.join("p_E3_v60.wav")).unwrap();
        std::fs::remove_file(folder.join("p_E3_v127.wav")).unwrap();
        assert!(controller.load_sample_folder(track, &folder).is_err());
        let synth = track_with(&mut controller, InstrumentKind::Synth2);
        assert!(controller.load_sample_folder(synth, &folder).is_err());
    }

    #[test]
    fn zones_need_a_sample_and_ordered_ranges() {
        let mut controller = offline_controller();
        let track = track_with(&mut controller, InstrumentKind::Sampler);
        let zone = SampleZone {
            sample: 0,
            keys: (0, 127),
            root: 60,
            velocities: (1, 127),
            group: 0,
        };
        // The new sampler has no sample yet.
        assert!(controller.set_sample_zones(track, vec![zone]).is_err());
        assert!(controller.set_sample_zones(track, Vec::new()).is_ok());
    }

    #[test]
    fn a_measure_sets_the_latency_of_the_external_instrument() {
        let mut controller = offline_controller();
        let track = track_with(&mut controller, InstrumentKind::External);
        controller.measure_latency(track).unwrap();
        assert!(controller.measures_latency(track));
        // An old value before the settle time is not the result.
        controller.measured(track, 3.0);
        assert!(controller.measures_latency(track));
        controller.hardware.measure = Some((track, Instant::now() - Duration::from_secs(1)));
        controller.measured(track, -1.0);
        assert!(controller.measures_latency(track), "no result yet");
        controller.measured(track, 12.5);
        assert!(!controller.measures_latency(track));
        let latency = controller
            .project()
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .map(|i| i.params[external::LATENCY]);
        assert_eq!(latency, Some(12.5));
        // A synth has no measure.
        let synth = track_with(&mut controller, InstrumentKind::Synth2);
        assert!(controller.measure_latency(synth).is_err());
    }

    #[test]
    fn an_impulse_file_belongs_to_a_convolution_reverb() {
        let mut controller = offline_controller();
        let track = track_with(&mut controller, InstrumentKind::Synth2);
        let target = ChannelTarget::Track(track);
        let eq = controller
            .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::Eq))
            .unwrap();
        let reverb = controller
            .insert_device(
                target,
                None,
                &DeviceChoice::Builtin(DeviceKind::Convolution),
            )
            .unwrap();
        let file = PathBuf::from("/ir/hall.wav");
        assert!(controller.set_impulse(eq, Some(file.clone())).is_err());
        controller.set_impulse(reverb, Some(file.clone())).unwrap();
        assert_eq!(controller.project().impulse_files(), [file]);
        controller.set_impulse(reverb, None).unwrap();
        assert!(controller.project().impulse_files().is_empty());
    }
}
