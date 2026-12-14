//! The controller: owns the project and the engine handle, keeps the audio
//! output running and changes the project for the user interface.
//!
//! The console and the window use the same controller. The controller never
//! prints. It gives messages for the user as [`Notice`] values and gives
//! errors as `Result` values.
//!
//! The UI thread calls [`Controller::tick`] often: in the console every 50 ms,
//! in the window at each frame. The controller never waits for the audio thread.

use std::collections::HashMap;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use sounder_core::time::{TimeSignature, bar_to_ticks};
use sounder_engine::{
    ChannelParam, ChannelTarget, ClipParams, ClipSource, Command, Engine, EngineHandle,
    EngineSettings, LoopRange, MeterLevels, ReturnId, Status, TrackId, compile,
};
use sounder_io::audio::{self, AudioOutput, OutputDevice, OutputRequest, StreamEvent};
use sounder_model::Project;

use crate::importer::{ClipPlacement, ImportDone, ImportKind, Importer};

/// The time between two tries to open the output again after a device loss.
const RESTART_INTERVAL: Duration = Duration::from_secs(2);

/// The time between two checks of the default output device.
const DEFAULT_DEVICE_CHECK_INTERVAL: Duration = Duration::from_secs(2);

/// The time for the fade-out before the output stops. It is longer than the engine
/// ramp and the metronome click.
const FADE_OUT: Duration = Duration::from_millis(60);

/// The largest number of notices that the controller keeps.
const MAX_NOTICES: usize = 100;

/// The kind of a message for the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    /// Information, for example a loaded file.
    Info,
    /// An error, for example a file that cannot be decoded.
    Error,
}

/// A message for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The kind of the message.
    pub kind: NoticeKind,
    /// The text of the message.
    pub text: String,
}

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

/// The meter values that the UI thread keeps.
#[derive(Default)]
pub struct Meters {
    /// The last levels of each channel.
    pub levels: HashMap<ChannelTarget, MeterLevels>,
    /// The highest peak of each channel since the last clear.
    pub hold: HashMap<ChannelTarget, [f32; 2]>,
}

/// The audio output and the engine handle that belongs to it.
struct RunningAudio {
    output: AudioOutput,
    engine: EngineHandle,
}

/// The controller. See the module documentation.
pub struct Controller {
    request: OutputRequest,
    /// The engine state that the user set and the last known play position.
    /// A new engine starts with these values.
    settings: EngineSettings,
    /// The mix: tracks, return tracks, master. A new render graph comes from it.
    project: Project,
    audio: Option<RunningAudio>,
    /// The highest output peak since the last [`Controller::take_peak`].
    peak: f32,
    /// The lowest limiter gain since the last [`Controller::take_peak`].
    limiter_gain: f32,
    /// The lowest limiter gain since the last [`Controller::take_recent_limiter_gain`].
    recent_limiter_gain: f32,
    meters: Meters,
    xruns: u64,
    /// The time of the next try to open the output. `None` if the output runs.
    restart_at: Option<Instant>,
    next_default_check: Instant,
    importer: Importer,
    notices: Vec<Notice>,
}

impl Controller {
    /// Make a controller. Call [`Controller::start_audio`] to start the output.
    pub fn new(request: OutputRequest, importer: Importer) -> Self {
        Self {
            request,
            settings: EngineSettings::default(),
            project: Project::new(),
            audio: None,
            peak: 0.0,
            limiter_gain: 1.0,
            recent_limiter_gain: 1.0,
            meters: Meters::default(),
            xruns: 0,
            restart_at: None,
            next_default_check: Instant::now() + DEFAULT_DEVICE_CHECK_INTERVAL,
            importer,
            notices: Vec::new(),
        }
    }

    /// Open the output device and start a new engine on it.
    ///
    /// # Errors
    ///
    /// Gives an error if the device cannot be opened or the stream cannot start.
    pub fn start_audio(&mut self) -> anyhow::Result<()> {
        let device = OutputDevice::open(&self.request)?;
        let rate = device.sample_rate();
        let (mut engine, handle) = Engine::new(rate as f32, &self.settings);
        engine.set_graph(compile(&self.project, rate));

        // Clips with a different sample rate need a new import. They play when it is ready.
        let reload: Vec<_> = self
            .project
            .tracks()
            .iter()
            .filter(|t| t.clip.as_ref().is_some_and(|c| c.sample_rate != rate))
            .filter_map(|t| Some((t.id, t.file.clone()?)))
            .collect();
        for (id, path) in reload {
            tracing::info!(track = %id, "Sample rate changed. Loading the file again");
            self.importer.start(path, ImportKind::Reload(id), rate);
        }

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
        self.audio = Some(RunningAudio {
            output,
            engine: handle,
        });
        self.restart_at = None;
        Ok(())
    }

    /// Do the regular work: read the engine status, handle stream events and
    /// finished imports, restart a lost output and follow the default device.
    pub fn tick(&mut self) {
        self.read_engine_status();
        self.handle_stream_events();
        while let Some(done) = self.importer.poll() {
            self.handle_import(done);
        }

        if self.restart_at.is_some_and(|at| Instant::now() >= at) {
            self.try_restart();
        }

        if Instant::now() >= self.next_default_check {
            self.next_default_check = Instant::now() + DEFAULT_DEVICE_CHECK_INTERVAL;
            self.follow_default_device();
        }
    }

    // --- State for the views ---

    /// The engine settings and the last known play position.
    pub fn settings(&self) -> &EngineSettings {
        &self.settings
    }

    /// The project.
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// The meter values.
    pub fn meters(&self) -> &Meters {
        &self.meters
    }

    /// Clear the peak hold of all meters.
    pub fn clear_meter_hold(&mut self) {
        self.meters.hold.clear();
    }

    /// The number of buffer underruns since the start.
    pub fn xruns(&self) -> u64 {
        self.xruns
    }

    /// The number of imports in progress.
    pub fn pending_imports(&self) -> usize {
        self.importer.pending()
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

    /// Give the output peak and the lowest limiter gain since the last call, and reset them.
    pub fn take_peak(&mut self) -> (f32, f32) {
        let values = (self.peak, self.limiter_gain);
        self.peak = 0.0;
        self.limiter_gain = 1.0;
        values
    }

    /// Give the lowest limiter gain since the last call, and reset it.
    ///
    /// The window calls this at each frame. It is separate from
    /// [`Controller::take_peak`], so the console `peak` command is not affected.
    pub fn take_recent_limiter_gain(&mut self) -> f32 {
        std::mem::replace(&mut self.recent_limiter_gain, 1.0)
    }

    /// Give the messages for the user since the last call.
    pub fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    // --- Transport ---

    /// Start to play from the current position.
    pub fn play(&mut self) {
        self.send(Command::Play);
    }

    /// Stop. If the transport is already stopped, go to the start.
    pub fn stop(&mut self) {
        self.send(Command::Stop);
    }

    /// Go to the start of a bar. Bars start at 1.
    pub fn locate_bar(&mut self, bar: u64) {
        let ticks = bar_to_ticks(bar, self.settings.time_signature);
        self.send(Command::Locate(ticks));
    }

    /// Set the tempo in BPM. The engine clamps the value.
    pub fn set_tempo(&mut self, bpm: f64) {
        self.settings.tempo = bpm;
        self.send(Command::SetTempo(bpm));
    }

    /// Set the time signature.
    pub fn set_signature(&mut self, signature: TimeSignature) {
        self.settings.time_signature = signature;
        self.send(Command::SetTimeSignature(signature));
    }

    /// Set the loop range in bars and turn the loop on.
    ///
    /// # Errors
    ///
    /// Gives a message if the range is not valid.
    pub fn set_loop_bars(&mut self, start_bar: u64, bars: u64) -> Result<(), String> {
        let signature = self.settings.time_signature;
        let start = bar_to_ticks(start_bar, signature);
        let end = start + (bars * u64::from(signature.ticks_per_bar())) as f64;
        let range = LoopRange::new(start, end).ok_or("Incorrect loop range.")?;
        self.settings.loop_range = range;
        self.settings.loop_enabled = true;
        self.send(Command::SetLoopRange(range));
        self.send(Command::SetLoopEnabled(true));
        Ok(())
    }

    /// Turn the loop on or off.
    pub fn set_loop_enabled(&mut self, enabled: bool) {
        self.settings.loop_enabled = enabled;
        self.send(Command::SetLoopEnabled(enabled));
    }

    /// Turn the metronome on or off.
    pub fn set_metronome(&mut self, enabled: bool) {
        self.settings.metronome = enabled;
        self.send(Command::SetMetronome(enabled));
    }

    // --- Test tone ---

    /// Set the test tone frequency in Hz.
    pub fn set_tone_frequency(&mut self, hz: f32) {
        self.settings.tone.frequency = hz;
        self.send(Command::SetFrequency(hz));
    }

    /// Set the test tone volume as a linear gain.
    pub fn set_tone_volume(&mut self, gain: f32) {
        self.settings.tone.volume = gain;
        self.send(Command::SetVolume(gain));
    }

    // --- Tracks and clips ---

    /// Start the import of an audio file into a new track.
    ///
    /// # Errors
    ///
    /// Gives a message if the audio output does not run.
    pub fn load(&mut self, path: PathBuf) -> Result<(), String> {
        let rate = self
            .sample_rate()
            .ok_or("The audio output does not run. Try again later.")?;
        self.importer.start(path, ImportKind::NewTrack, rate);
        Ok(())
    }

    /// Make a track now and start the import of its clip.
    ///
    /// The track is silent until the import is complete. Then its clip starts
    /// at `start_bar` and repeats for `loop_bars` bars (or plays one time for
    /// `None`). Thus the order of the tracks does not depend on the import time.
    ///
    /// # Errors
    ///
    /// Gives a message if the audio output does not run.
    pub fn load_placed(
        &mut self,
        path: PathBuf,
        name: &str,
        start_bar: u64,
        loop_bars: Option<u64>,
    ) -> Result<TrackId, String> {
        let rate = self
            .sample_rate()
            .ok_or("The audio output does not run. Try again later.")?;
        let signature = self.settings.time_signature;
        let ticks_per_bar = f64::from(signature.ticks_per_bar());
        let placement = ClipPlacement {
            start: bar_to_ticks(start_bar, signature),
            loop_length: loop_bars.map(|bars| bars as f64 * ticks_per_bar),
        };
        let id = self.project.add_track(name, Some(path.clone()), None);
        self.rebuild_graph();
        self.importer
            .start(path, ImportKind::Place(id, placement), rate);
        Ok(id)
    }

    /// Remove a track.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist.
    pub fn remove_track(&mut self, id: TrackId) -> Result<(), String> {
        self.project
            .remove_track(id)
            .ok_or_else(|| format!("No track {id}."))?;
        self.rebuild_graph();
        Ok(())
    }

    /// Move the clip of a track to the start of a bar.
    ///
    /// # Errors
    ///
    /// Gives a message if the track or its clip does not exist.
    pub fn move_clip(&mut self, id: TrackId, bar: u64) -> Result<(), String> {
        let start = bar_to_ticks(bar, self.settings.time_signature);
        self.change_clip(id, |params| params.start = start)
    }

    /// Repeat the clip content for a number of bars, or play it one time (`None`).
    ///
    /// # Errors
    ///
    /// Gives a message if the track or its clip does not exist.
    pub fn set_clip_loop(&mut self, id: TrackId, bars: Option<u64>) -> Result<(), String> {
        let ticks_per_bar = f64::from(self.settings.time_signature.ticks_per_bar());
        self.change_clip(id, |params| match bars {
            Some(bars) => {
                params.looped = true;
                params.loop_length = bars as f64 * ticks_per_bar;
            }
            None => params.looped = false,
        })
    }

    /// Put a test device with a latency in frames on a track.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist.
    pub fn set_latency(&mut self, id: TrackId, frames: u32) -> Result<(), String> {
        let track = self
            .project
            .track_mut(id)
            .ok_or_else(|| format!("No track {id}."))?;
        track.test_latency = frames;
        self.rebuild_graph();
        Ok(())
    }

    // --- Mixer ---

    /// Change a value of a mixer channel.
    ///
    /// # Errors
    ///
    /// Gives a message if the channel does not exist, or for a solo of the master track.
    pub fn set_channel(
        &mut self,
        target: ChannelTarget,
        param: ChannelParam,
    ) -> Result<(), String> {
        if target == ChannelTarget::Master && matches!(param, ChannelParam::Solo(_)) {
            return Err("The master track has no solo.".into());
        }
        let channel = self
            .project
            .channel_mut(target)
            .ok_or_else(|| format!("No channel {target}."))?;
        match param {
            ChannelParam::Volume(volume) => channel.volume = volume,
            ChannelParam::Pan(pan) => channel.pan = pan,
            ChannelParam::Mute(mute) => channel.mute = mute,
            ChannelParam::Solo(solo) => channel.solo = solo,
        }
        self.send(Command::SetChannel(target, param));
        Ok(())
    }

    /// Add a return track. An empty name gives a default name.
    pub fn add_return(&mut self, name: &str) -> ReturnId {
        let name = if name.is_empty() {
            format!("Return {}", self.project.returns().len() + 1)
        } else {
            name.to_owned()
        };
        let id = self.project.add_return(name);
        self.rebuild_graph();
        id
    }

    /// Remove a return track and all sends to it.
    ///
    /// # Errors
    ///
    /// Gives a message if the return track does not exist.
    pub fn remove_return(&mut self, id: ReturnId) -> Result<(), String> {
        self.project
            .remove_return(id)
            .ok_or_else(|| format!("No return track {id}."))?;
        self.rebuild_graph();
        Ok(())
    }

    /// Set a send from a track to a return track. `level` is a linear gain.
    ///
    /// # Errors
    ///
    /// Gives a message if the track or the return track does not exist.
    pub fn set_send(
        &mut self,
        track: TrackId,
        target: ReturnId,
        level: f32,
        pre_fader: bool,
    ) -> Result<(), String> {
        self.project
            .set_send(track, target, level, pre_fader)
            .ok_or_else(|| format!("No track {track} or no return track {target}."))?;
        self.send(Command::SetSend {
            track,
            target,
            level,
            pre_fader,
        });
        Ok(())
    }

    /// Fade out and stop the output. Thus the stop has no click.
    pub fn shutdown(mut self) {
        // Stop the transport too: no new metronome click starts, and the last click ends.
        self.send(Command::SetVolume(0.0));
        if self.settings.playing {
            self.send(Command::Stop);
        }
        if self.audio.is_some() {
            thread::sleep(FADE_OUT);
        }
        drop(self.audio.take());
        tracing::info!("Sounder stopped");
    }

    // --- Internal ---

    fn notice(&mut self, kind: NoticeKind, text: String) {
        if self.notices.len() >= MAX_NOTICES {
            self.notices.remove(0);
        }
        self.notices.push(Notice { kind, text });
    }

    /// Stop the output now and start it again on the next tick.
    fn restart_audio(&mut self) {
        self.audio = None;
        self.restart_at = Some(Instant::now());
    }

    /// Compile the project and send the new render graph to the engine.
    ///
    /// Use this for structural changes: tracks, return tracks and latency.
    fn rebuild_graph(&mut self) {
        if let Some(rate) = self.sample_rate() {
            self.send(Command::SwapGraph(compile(&self.project, rate)));
        }
    }

    fn read_engine_status(&mut self) {
        let Some(audio) = &mut self.audio else {
            return;
        };
        while let Some(status) = audio.engine.pop_status() {
            match status {
                Status::Block(block) => {
                    self.peak = self.peak.max(block.peak);
                    self.limiter_gain = self.limiter_gain.min(block.limiter_gain);
                    self.recent_limiter_gain = self.recent_limiter_gain.min(block.limiter_gain);
                    self.settings.position = block.position;
                    self.settings.playing = block.playing;
                }
                Status::Meter(target, levels) => {
                    self.meters.levels.insert(target, levels);
                    let hold = self.meters.hold.entry(target).or_default();
                    hold[0] = hold[0].max(levels.peak[0]);
                    hold[1] = hold[1].max(levels.peak[1]);
                }
            }
        }
        // Free the old graphs here: the audio thread never frees memory.
        while let Some(graph) = audio.engine.pop_returned() {
            drop(graph);
        }
    }

    /// The sample rate of the running output, or `None`.
    fn sample_rate(&self) -> Option<u32> {
        self.audio
            .as_ref()
            .map(|audio| audio.output.device().sample_rate())
    }

    /// Use the result of an import: make a new track or replace the clip of a track.
    fn handle_import(&mut self, done: ImportDone) {
        let ImportDone { kind, path, result } = done;
        let audio = match result {
            Ok(audio) => audio,
            Err(error) => {
                self.notice(
                    NoticeKind::Error,
                    format!("Cannot load {}: {error}", path.display()),
                );
                return;
            }
        };

        // A reload keeps the clip settings, with the frame values for the new rate.
        let params = match kind {
            ImportKind::NewTrack => None,
            ImportKind::Place(id, placement) => {
                if self.project.track(id).is_none() {
                    // The user removed the track during the import.
                    return;
                }
                Some(placement.params(audio.frames, audio.sample_rate))
            }
            ImportKind::Reload(id) => {
                let Some(old) = self.project.track(id).and_then(|t| t.clip.as_ref()) else {
                    // The user removed the track during the import.
                    return;
                };
                let ratio = f64::from(audio.sample_rate) / f64::from(old.sample_rate);
                Some(old.params.rescaled(ratio, audio.frames))
            }
        };
        let clip = match self.importer.clip(&audio, params) {
            Ok(clip) => clip,
            Err(error) => {
                self.notice(
                    NoticeKind::Error,
                    format!("Cannot open the stream of {}: {error}", path.display()),
                );
                return;
            }
        };
        let clip_rate = clip.sample_rate;

        let id = match kind {
            ImportKind::NewTrack => {
                let name = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                let storage = if matches!(clip.source, ClipSource::Stream(_)) {
                    "streams from disk"
                } else {
                    "in memory"
                };
                let seconds = audio.frames as f64 / f64::from(audio.sample_rate);
                let id = self
                    .project
                    .add_track(name.clone(), Some(path.clone()), Some(clip));
                self.notice(
                    NoticeKind::Info,
                    format!("Track {id}: {name} ({seconds:.1} s, {storage})."),
                );
                id
            }
            ImportKind::Place(id, _) | ImportKind::Reload(id) => {
                if let Some(track) = self.project.track_mut(id) {
                    track.clip = Some(clip);
                }
                id
            }
        };

        match self.sample_rate() {
            Some(rate) if rate != clip_rate => {
                self.importer.start(path, ImportKind::Reload(id), rate);
            }
            Some(_) => self.rebuild_graph(),
            // The next engine gets the track in `start_audio`.
            None => {}
        }
    }

    fn handle_stream_events(&mut self) {
        let mut lost = false;
        if let Some(audio) = &mut self.audio {
            while let Some(event) = audio.output.poll_event() {
                match event {
                    StreamEvent::Xrun => {
                        self.xruns += 1;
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
    fn try_restart(&mut self) {
        let result = self.start_audio().or_else(|error| {
            if self.request.device_id.is_none() {
                return Err(error);
            }
            tracing::warn!(%error, "Requested output device not available. Using the default device");
            self.request.device_id = None;
            self.start_audio()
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

    /// Restart the output when the system changes its default device.
    ///
    /// This applies only when the user did not select a device.
    fn follow_default_device(&mut self) {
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

    /// Change the clip settings of a track and send them to the engine.
    fn change_clip(
        &mut self,
        id: TrackId,
        change: impl FnOnce(&mut ClipParams),
    ) -> Result<(), String> {
        let track = self
            .project
            .track_mut(id)
            .ok_or_else(|| format!("No track {id}."))?;
        let clip = track
            .clip
            .as_mut()
            .ok_or_else(|| format!("Track {id} has no clip."))?;
        change(&mut clip.params);
        let params = clip.params;
        self.send(Command::SetClipParams(id, params));
        Ok(())
    }

    /// Send a command to the engine. If the output does not run, the next
    /// engine gets the state from `settings` and `project`.
    fn send(&mut self, command: Command) {
        let Some(audio) = &mut self.audio else {
            return;
        };
        if let Err(command) = audio.engine.send(command) {
            tracing::warn!(?command, "Engine command queue is full. Command dropped");
        }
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
