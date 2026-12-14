//! The control loop: reads console commands, changes the project, sends
//! commands and render graphs to the engine and keeps the audio output running.

use std::collections::HashMap;
use std::io::BufRead;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context;
use sounder_core::level::gain_to_db;
use sounder_core::time::bar_to_ticks;
use sounder_engine::{
    ChannelParam, ChannelTarget, ClipParams, ClipSource, Command, Engine, EngineHandle,
    EngineSettings, LoopRange, MeterLevels, Status, TrackId, compile,
};
use sounder_io::audio::{self, AudioOutput, OutputDevice, OutputRequest, StreamEvent};
use sounder_model::Project;

use crate::cli::Cli;
use crate::console::{self, ConsoleCommand};
use crate::importer::{ImportDone, ImportKind, Importer};
use crate::views;

/// The time between two runs of the control loop.
const TICK: Duration = Duration::from_millis(50);

/// The time between two tries to open the output again after a device loss.
const RESTART_INTERVAL: Duration = Duration::from_secs(2);

/// The time between two checks of the default output device.
const DEFAULT_DEVICE_CHECK_INTERVAL: Duration = Duration::from_secs(2);

/// The name of the cache folder in the system temporary folder.
const CACHE_DIR_NAME: &str = "sounder-cache";

/// The time for the fade-out before the output stops. It is longer than the engine
/// ramp and the metronome click.
const FADE_OUT: Duration = Duration::from_millis(60);

/// Run Sounder until the user types `quit` or closes the console input.
pub fn run(cli: Cli) -> anyhow::Result<()> {
    if cli.list_devices {
        print_devices()?;
        return Ok(());
    }

    let request = OutputRequest {
        device_id: cli.device,
        block_size: cli.block_size,
    };
    let cache_dir = cli
        .cache_dir
        .unwrap_or_else(|| std::env::temp_dir().join(CACHE_DIR_NAME));
    let importer =
        Importer::new(cache_dir, cli.stream_threshold).context("cannot start the disk thread")?;
    let mut app = App::new(request, importer);
    app.start_audio().context("cannot start the audio output")?;

    let lines = spawn_console_reader();
    println!("Type `help` to see the commands.");
    loop {
        match lines.recv_timeout(TICK) {
            Ok(line) => {
                if !app.handle_line(&line) {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        app.tick();
    }

    app.stop();
    Ok(())
}

/// The audio output and the engine handle that belongs to it.
struct RunningAudio {
    output: AudioOutput,
    engine: EngineHandle,
}

/// The meter values that the UI thread keeps.
#[derive(Default)]
pub struct Meters {
    /// The last levels of each channel.
    pub levels: HashMap<ChannelTarget, MeterLevels>,
    /// The highest peak of each channel since the last `meters` command.
    pub hold: HashMap<ChannelTarget, [f32; 2]>,
}

/// The state of the control loop.
struct App {
    request: OutputRequest,
    /// The engine state that the user set and the last known play position.
    /// A new engine starts with these values.
    settings: EngineSettings,
    /// The mix: tracks, return tracks, master. A new render graph comes from it.
    project: Project,
    audio: Option<RunningAudio>,
    /// The highest output peak since the last `peak` command, as a linear gain.
    peak: f32,
    /// The lowest limiter gain since the last `peak` command.
    limiter_gain: f32,
    meters: Meters,
    xruns: u64,
    /// The time of the next try to open the output. `None` if the output runs.
    restart_at: Option<Instant>,
    next_default_check: Instant,
    importer: Importer,
}

impl App {
    fn new(request: OutputRequest, importer: Importer) -> Self {
        Self {
            request,
            settings: EngineSettings::default(),
            project: Project::new(),
            audio: None,
            peak: 0.0,
            limiter_gain: 1.0,
            meters: Meters::default(),
            xruns: 0,
            restart_at: None,
            next_default_check: Instant::now() + DEFAULT_DEVICE_CHECK_INTERVAL,
            importer,
        }
    }

    /// Open the output device and start a new engine on it.
    fn start_audio(&mut self) -> anyhow::Result<()> {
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
            block_size = block_size_text(&output),
            "Audio output started"
        );
        self.audio = Some(RunningAudio {
            output,
            engine: handle,
        });
        self.restart_at = None;
        Ok(())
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

    /// Do the regular work: read the engine status, handle stream events,
    /// restart a lost output and follow the default device.
    fn tick(&mut self) {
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

    fn read_engine_status(&mut self) {
        let Some(audio) = &mut self.audio else {
            return;
        };
        while let Some(status) = audio.engine.pop_status() {
            match status {
                Status::Block(block) => {
                    self.peak = self.peak.max(block.peak);
                    self.limiter_gain = self.limiter_gain.min(block.limiter_gain);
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
                println!("Cannot load {}: {error}", path.display());
                return;
            }
        };

        // A reload keeps the clip settings, with the frame values for the new rate.
        let params = match kind {
            ImportKind::NewTrack => None,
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
                println!("Cannot open the stream of {}: {error}", path.display());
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
                println!("Track {id}: {name} ({seconds:.1} s, {storage}).");
                id
            }
            ImportKind::Reload(id) => {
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
        if let Err(error) = result {
            tracing::warn!(%error, "Cannot open the audio output. Trying again");
            self.restart_at = Some(Instant::now() + RESTART_INTERVAL);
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

    /// Handle one console line. Give `false` if the user wants to stop.
    fn handle_line(&mut self, line: &str) -> bool {
        let command = match console::parse(line) {
            Ok(Some(command)) => command,
            Ok(None) => return true,
            Err(message) => {
                println!("{message}");
                return true;
            }
        };

        let signature = self.settings.time_signature;
        match command {
            ConsoleCommand::Play => self.send(Command::Play),
            ConsoleCommand::Stop => self.send(Command::Stop),
            ConsoleCommand::Goto(bar) => self.send(Command::Locate(bar_to_ticks(bar, signature))),
            ConsoleCommand::Position => {
                self.read_engine_status();
                views::print_position(&self.settings);
            }
            ConsoleCommand::Tempo(bpm) => {
                self.settings.tempo = bpm;
                self.send(Command::SetTempo(bpm));
            }
            ConsoleCommand::Signature(signature) => {
                self.settings.time_signature = signature;
                self.send(Command::SetTimeSignature(signature));
            }
            ConsoleCommand::Loop { start_bar, bars } => {
                let start = bar_to_ticks(start_bar, signature);
                let end = start + (bars * u64::from(signature.ticks_per_bar())) as f64;
                let Some(range) = LoopRange::new(start, end) else {
                    println!("Incorrect loop range.");
                    return true;
                };
                self.settings.loop_range = range;
                self.settings.loop_enabled = true;
                self.send(Command::SetLoopRange(range));
                self.send(Command::SetLoopEnabled(true));
            }
            ConsoleCommand::LoopEnabled(enabled) => {
                self.settings.loop_enabled = enabled;
                self.send(Command::SetLoopEnabled(enabled));
            }
            ConsoleCommand::Metronome(enabled) => {
                self.settings.metronome = enabled;
                self.send(Command::SetMetronome(enabled));
            }
            ConsoleCommand::Load(path) => match self.sample_rate() {
                Some(rate) => {
                    println!("Loading {} ...", path.display());
                    self.importer.start(path, ImportKind::NewTrack, rate);
                }
                None => println!("The audio output does not run. Try again later."),
            },
            ConsoleCommand::Tracks => {
                views::print_tracks(&self.project, signature, self.importer.pending());
            }
            ConsoleCommand::Remove(id) => {
                if self.project.remove_track(id).is_some() {
                    self.rebuild_graph();
                } else {
                    println!("No track {id}.");
                }
            }
            ConsoleCommand::Move(id, bar) => {
                self.change_clip(id, |params| params.start = bar_to_ticks(bar, signature));
            }
            ConsoleCommand::ClipLoop(id, bars) => {
                let ticks_per_bar = f64::from(signature.ticks_per_bar());
                self.change_clip(id, |params| match bars {
                    Some(bars) => {
                        params.looped = true;
                        params.loop_length = bars as f64 * ticks_per_bar;
                    }
                    None => params.looped = false,
                });
            }
            ConsoleCommand::Gain(target, gain) => {
                self.change_channel(target, ChannelParam::Volume(gain), |c| c.volume = gain);
            }
            ConsoleCommand::Pan(target, pan) => {
                self.change_channel(target, ChannelParam::Pan(pan), |c| c.pan = pan);
            }
            ConsoleCommand::Mute(target, mute) => {
                self.change_channel(target, ChannelParam::Mute(mute), |c| c.mute = mute);
            }
            ConsoleCommand::Solo(target, solo) => {
                if target == ChannelTarget::Master {
                    println!("The master track has no solo.");
                    return true;
                }
                self.change_channel(target, ChannelParam::Solo(solo), |c| c.solo = solo);
            }
            ConsoleCommand::AddReturn(name) => {
                let number = self.project.returns().len() + 1;
                let name = if name.is_empty() {
                    format!("Return {number}")
                } else {
                    name
                };
                let id = self.project.add_return(name.clone());
                println!("Return track {id}: {name}.");
                self.rebuild_graph();
            }
            ConsoleCommand::RemoveReturn(id) => {
                if self.project.remove_return(id).is_some() {
                    self.rebuild_graph();
                } else {
                    println!("No return track {id}.");
                }
            }
            ConsoleCommand::Send {
                track,
                target,
                level,
                pre_fader,
            } => {
                if self
                    .project
                    .set_send(track, target, level, pre_fader)
                    .is_none()
                {
                    println!("No track {track} or no return track {target}.");
                    return true;
                }
                self.send(Command::SetSend {
                    track,
                    target,
                    level,
                    pre_fader,
                });
            }
            ConsoleCommand::Latency(id, frames) => {
                let Some(track) = self.project.track_mut(id) else {
                    println!("No track {id}.");
                    return true;
                };
                track.test_latency = frames;
                self.rebuild_graph();
            }
            ConsoleCommand::Mixer => views::print_mixer(&self.project),
            ConsoleCommand::Meters => {
                self.read_engine_status();
                views::print_meters(&self.project, &self.meters);
                self.meters.hold.clear();
            }
            ConsoleCommand::Frequency(hz) => {
                self.settings.tone.frequency = hz;
                self.send(Command::SetFrequency(hz));
            }
            ConsoleCommand::Volume(gain) => {
                self.settings.tone.volume = gain;
                self.send(Command::SetVolume(gain));
            }
            ConsoleCommand::Peak => {
                self.read_engine_status();
                println!(
                    "Peak: {:.1} dBFS, limiter: {:.1} dB",
                    gain_to_db(self.peak),
                    gain_to_db(self.limiter_gain)
                );
                self.peak = 0.0;
                self.limiter_gain = 1.0;
            }
            ConsoleCommand::Info => self.print_info(),
            ConsoleCommand::Devices => {
                if let Err(error) = print_devices() {
                    println!("Cannot read the devices: {error}");
                }
            }
            ConsoleCommand::Help => println!("{}", console::HELP),
            ConsoleCommand::Quit => return false,
        }
        true
    }

    /// Change the clip settings of a track and send them to the engine.
    fn change_clip(&mut self, id: TrackId, change: impl FnOnce(&mut ClipParams)) {
        let Some(track) = self.project.track_mut(id) else {
            println!("No track {id}.");
            return;
        };
        let Some(clip) = &mut track.clip else {
            println!("Track {id} has no clip.");
            return;
        };
        change(&mut clip.params);
        let params = clip.params;
        self.send(Command::SetClipParams(id, params));
    }

    /// Change a mixer channel in the project and send the value to the engine.
    fn change_channel(
        &mut self,
        target: ChannelTarget,
        param: ChannelParam,
        change: impl FnOnce(&mut sounder_model::ChannelModel),
    ) {
        let Some(channel) = self.project.channel_mut(target) else {
            println!("No channel {target}.");
            return;
        };
        change(channel);
        self.send(Command::SetChannel(target, param));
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

    fn print_info(&self) {
        let Some(audio) = &self.audio else {
            println!("The audio output does not run.");
            return;
        };
        let device = audio.output.device();
        println!("Device:      {} ({})", device.name(), device.id());
        println!("Sample rate: {} Hz", device.sample_rate());
        println!("Channels:    {}", device.channels());
        println!("Format:      {}", device.sample_format());
        println!("Block size:  {}", block_size_text(&audio.output));
        println!("Underruns:   {}", self.xruns);
        println!(
            "Tone:        {} Hz, {:.1} dB",
            self.settings.tone.frequency,
            gain_to_db(self.settings.tone.volume)
        );
    }

    /// Fade out and stop the output. Thus the stop has no click.
    fn stop(mut self) {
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
}

fn block_size_text(output: &AudioOutput) -> String {
    output.block_size().map_or_else(
        || "set by the driver".to_owned(),
        |frames| format!("{frames} frames"),
    )
}

fn print_devices() -> anyhow::Result<()> {
    let devices = audio::output_devices()?;
    if devices.is_empty() {
        println!("No output devices.");
    }
    for device in devices {
        let mark = if device.is_default { "*" } else { " " };
        println!("{mark} {}  {}", device.id, device.name);
    }
    Ok(())
}

/// Read console lines in a separate thread, because a read blocks.
///
/// The channel closes when the console input ends.
fn spawn_console_reader() -> Receiver<String> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    rx
}
