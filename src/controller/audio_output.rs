//! The audio output: its start with a new engine, the restart after a loss or a change, the
//! default device and the cue output.

use std::sync::Arc;
use std::time::{Duration, Instant};

use sounder_engine::{Command, Engine, EngineHandle, EngineSettings};
use sounder_io::audio::{self, AudioOutput, OutputDevice, OutputRequest, StreamEvent};
use sounder_model::{AudioTimelineClip, ClipModel, TimelineContent};

use super::{Controller, CpuLoad, NoticeKind};
use crate::importer::ImportKind;

/// The time between two tries to open the output again after a device loss.
const RESTART_INTERVAL: Duration = Duration::from_secs(2);

/// The time between two checks of the default output device.
pub(super) const DEFAULT_DEVICE_CHECK_INTERVAL: Duration = Duration::from_secs(2);

/// The audio callback size for plugin processes when the device does not
/// tell its block size, in frames.
const DEFAULT_PLUGIN_BLOCK: u32 = 1024;

/// The data of the running audio device, for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceInfo {
    /// The device name.
    pub name: String,
    /// The device ID.
    pub id: String,
    /// The sample rate in Hz.
    pub sample_rate: u32,
    /// The number of output channels.
    pub channels: u16,
    /// The sample format, for example `f32`.
    pub format: String,
    /// The block size in frames, or `None` if the driver does not tell it.
    pub block_size: Option<u32>,
}

pub(super) struct RunningAudio {
    pub(super) output: AudioOutput,
    pub(super) engine: EngineHandle,
}

impl Controller {
    /// Open the output device and start a new engine on it.
    ///
    /// # Errors
    ///
    /// Gives an error if the device cannot be opened or the stream cannot start.
    pub fn start_audio(&mut self) -> anyhow::Result<()> {
        let device = OutputDevice::open(&self.request)?;
        let rate = device.sample_rate();
        // A new engine plays the arrangement. The cells of a grid that plays
        // start again when the output runs.
        let resume_grid = self.is_grid_playing() && !self.timeline.recording;
        let settings = EngineSettings {
            playing: self.settings.playing && !resume_grid,
            ..self.settings
        };
        let (mut engine, mut handle) = Engine::new(rate as f32, &settings);
        engine.set_midi_clock(self.midi.clock());
        engine.set_wake(self.wake.clone());
        self.midi.connect_engine(&mut handle);
        // The processors of the old engine are gone: all plugins start new, with their saved state.
        self.plugins.retire_all();
        self.plugins.collect(&[]);
        engine.set_graph(self.compile_graph(rate));
        engine.set_worker_pool(self.pool.clone());
        // Before the first sample: a new device never plays louder than the old one.
        engine.set_monitor(self.monitor_state(rate));

        // Clips with a different sample rate need a new import. They play when it is ready.
        let wrong_rate = |clip: &ClipModel| clip.sample_rate != rate;
        let wrong_slot_rate = |audio: &AudioTimelineClip| wrong_rate(&audio.clip);
        let mut reload = Vec::new();
        for track in self.project.tracks() {
            for clip in &track.clips {
                if let TimelineContent::Audio(audio) = &clip.content
                    && wrong_rate(&audio.clip)
                    && let Some(file) = &clip.file
                    && !reload.iter().any(|(f, _)| f == file)
                {
                    reload.push((file.clone(), ImportKind::ReloadClips));
                }
            }
            for (scene, slot) in track.slots.iter().enumerate() {
                if let Some(slot) = slot
                    .as_ref()
                    .filter(|s| s.clip.audio().is_some_and(wrong_slot_rate))
                    && let Some(file) = &slot.file
                {
                    reload.push((file.clone(), ImportKind::ReloadSlot(track.id, scene)));
                }
            }
            let samples = track
                .instrument
                .iter()
                .flat_map(|i| i.samples.iter().enumerate());
            for (index, sample) in samples {
                if let Some(sample) = sample
                    && sample.buffer.sample_rate() != rate
                    && let Some(file) = &sample.file
                {
                    reload.push((file.clone(), ImportKind::ReloadSample(track.id, index)));
                }
            }
        }
        for (path, kind) in reload {
            tracing::info!(?kind, "Sample rate changed. Loading the file again");
            self.importer.start(path, kind, rate);
        }
        self.start_waiting_imports(rate);
        // The new engine starts without session clips. It reports its state.
        self.session.clear();
        // The loads of the old engine say nothing about the new one.
        self.load = CpuLoad::default();
        self.link.new_engine();

        let output = device.start(move |buffer, channels| engine.process(buffer, channels))?;

        let device = output.device();
        tracing::info!(
            device = device.name(),
            id = device.id(),
            sample_rate = device.sample_rate(),
            channels = device.channels(),
            format = %device.sample_format(),
            block_size = ?output.block_size(),
            "Audio output started"
        );
        let restart_plugins = self
            .plugins
            .set_audio_block(output.block_size().unwrap_or(DEFAULT_PLUGIN_BLOCK));
        self.audio = Some(RunningAudio {
            output,
            engine: handle,
        });
        if restart_plugins {
            // The plugin processes need a lag that covers one audio callback.
            self.rebuild_graph();
        }
        self.restart_at = None;
        // The new engine starts without the states that are not in the project.
        if let Some(gain) = self.cue {
            self.send(Command::SetCue(Some(gain)));
        }
        self.send_clock_settings();
        self.send(Command::SetOverdub(self.overdub()));
        self.keys.engine_restarted();
        self.sync_keys();
        self.send_scope();
        self.send_traced();
        if self.timeline.recording {
            self.send(Command::SetArrangementRecord(true));
            self.send(Command::SetRecordMidi(true));
        }
        if resume_grid {
            self.resume_grid();
        }
        Ok(())
    }

    /// Use another output device, block size or sample rate. A change starts
    /// the audio output again.
    pub fn set_output_request(&mut self, request: OutputRequest) {
        if request != self.request {
            self.request = request;
            if self.audio.is_some() {
                self.restart_audio();
            }
        }
    }

    /// Use another block size in frames. It starts the audio output again. If
    /// the device does not take the size, the driver chooses it.
    pub fn set_block_size(&mut self, frames: u32) {
        self.set_output_request(OutputRequest {
            block_size: Some(frames),
            ..self.request.clone()
        });
    }

    /// The block size of the output in frames, else the size that the user
    /// asked for, or `None` if only the driver knows it.
    pub fn block_size(&self) -> Option<u32> {
        self.audio
            .as_ref()
            .and_then(|audio| audio.output.block_size())
            .or(self.request.block_size)
    }

    /// The number of buffer underruns since the start.
    pub fn xruns(&self) -> u64 {
        self.xruns
    }

    /// The data of the running audio device, or `None` if the output does not run.
    pub fn device_info(&self) -> Option<DeviceInfo> {
        let audio = self.audio.as_ref()?;
        let device = audio.output.device();
        Some(DeviceInfo {
            name: device.name().to_owned(),
            id: device.id().to_owned(),
            sample_rate: device.sample_rate(),
            channels: device.channels(),
            format: device.sample_format().to_string(),
            block_size: audio.output.block_size(),
        })
    }

    /// Stop the output now and start it again on the next tick.
    pub(super) fn restart_audio(&mut self) {
        // The plugins of the next engine start from the current state.
        self.store_plugin_states();
        self.audio = None;
        self.restart_at = Some(Instant::now());
    }

    /// The sample rate of the running output, or `None`.
    pub fn sample_rate(&self) -> Option<u32> {
        self.audio
            .as_ref()
            .map(|audio| audio.output.device().sample_rate())
    }

    /// The sample rate for a new import: the rate of the audio output, or
    /// 48 kHz while no output runs. The start of the output loads each file
    /// again that has another rate.
    pub(super) fn import_rate(&self) -> u32 {
        self.sample_rate().unwrap_or(48_000)
    }

    pub(super) fn handle_stream_events(&mut self) {
        let mut lost = false;
        if let Some(audio) = &mut self.audio {
            while let Some(event) = audio.output.poll_event() {
                match event {
                    StreamEvent::Xrun => {
                        self.xruns += 1;
                        self.load.add_underrun(Instant::now());
                        tracing::debug!(total = self.xruns, "Buffer underrun");
                    }
                    StreamEvent::Rerouted => tracing::info!("The driver moved the audio stream"),
                    StreamEvent::Warning(error) => tracing::warn!(%error, "Audio stream warning"),
                    StreamEvent::Lost(error) => {
                        tracing::warn!(%error, "Audio output lost");
                        lost = true;
                    }
                }
            }
        }
        if lost {
            self.notice(
                NoticeKind::Error,
                "Audio output lost. Sounder tries to open it again.".into(),
            );
            self.restart_audio();
        }
    }

    /// Try to open the output again. If the requested device is not
    /// available, use the default device.
    pub(super) fn try_restart(&mut self) {
        let result = self.start_audio().or_else(|error| {
            if self.request.device_id.is_none() || self.refused_block_size(&error).is_some() {
                return Err(error);
            }
            tracing::warn!(%error, "Requested output device not available. Using the default device");
            self.request.device_id = None;
            self.start_audio()
        });
        let result = result.or_else(|error| {
            let Some(size) = self.refused_block_size(&error) else {
                return Err(error);
            };
            self.request.block_size = None;
            self.start_audio()?;
            self.notice(
                NoticeKind::Error,
                format!(
                    "The audio device does not take a block size of {size} frames. \
                     Sounder uses the block size of the driver."
                ),
            );
            Ok(())
        });
        match result {
            Ok(()) => {
                let name = self.device_info().map(|d| d.name).unwrap_or_default();
                self.notice(NoticeKind::Info, format!("Audio output started: {name}."));
            }
            Err(error) => {
                tracing::warn!(%error, "Cannot open the audio output. Trying again");
                self.restart_at = Some(Instant::now() + RESTART_INTERVAL);
            }
        }
    }

    /// Give the block size of the request if `error` says that the device does
    /// not take it.
    fn refused_block_size(&self, error: &anyhow::Error) -> Option<u32> {
        let refused = matches!(
            error.downcast_ref(),
            Some(audio::AudioError::BlockSizeOutOfRange { .. })
        );
        self.request.block_size.filter(|_| refused)
    }

    /// Restart the output when the system changes its default device.
    ///
    /// This applies only when the user did not select a device.
    pub(super) fn follow_default_device(&mut self) {
        if self.request.device_id.is_some() {
            return;
        }
        let Some(audio) = &self.audio else {
            return;
        };
        let Some(default_id) = audio::default_output_device_id() else {
            return;
        };
        if default_id != audio.output.device().id() {
            tracing::info!(device = default_id, "Default output device changed");
            self.restart_audio();
        }
    }

    /// The link of the audio input to the engine, or `None` if the output does not run.
    pub(super) fn input_link(&self) -> Option<Arc<sounder_core::input::InputLink>> {
        self.audio.as_ref().map(|audio| audio.engine.input_link())
    }

    /// Turn the cue output on with a volume in dB, or off (`None`). With the
    /// cue output on and an output device of 4 or more channels, the browser
    /// preview plays on channels 3 and 4 (headphones), not in the master.
    pub fn set_cue(&mut self, volume_db: Option<f32>) {
        self.cue = volume_db.map(|db| sounder_core::level::db_to_gain(db.clamp(-60.0, 12.0)));
        self.send(Command::SetCue(self.cue));
    }

    /// The cue output volume in dB, or `None` if the cue output is off.
    pub fn cue_db(&self) -> Option<f32> {
        self.cue.map(sounder_core::level::gain_to_db)
    }

    /// Tell if the browser preview plays on the cue output now: the cue
    /// output is on and the output device has 4 or more channels.
    pub fn cue_active(&self) -> bool {
        self.cue.is_some() && self.device_info().is_some_and(|d| d.channels >= 4)
    }
}

/// Give the output devices for the user.
///
/// # Errors
///
/// Gives an error if the driver cannot list the devices.
pub fn output_devices() -> anyhow::Result<Vec<audio::DeviceInfo>> {
    Ok(audio::output_devices()?)
}
