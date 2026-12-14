//! The control loop: reads console commands, sends them to the engine and
//! keeps the audio output running.

use std::io::BufRead;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context;
use sounder_core::level::gain_to_db;
use sounder_core::time::{MusicalPosition, bar_to_ticks};
use sounder_engine::{Command, Engine, EngineHandle, EngineSettings, LoopRange, Status};
use sounder_io::audio::{self, AudioOutput, OutputDevice, OutputRequest, StreamEvent};

use crate::cli::Cli;
use crate::console::{self, ConsoleCommand};

/// The time between two runs of the control loop.
const TICK: Duration = Duration::from_millis(50);

/// The time between two tries to open the output again after a device loss.
const RESTART_INTERVAL: Duration = Duration::from_secs(2);

/// The time between two checks of the default output device.
const DEFAULT_DEVICE_CHECK_INTERVAL: Duration = Duration::from_secs(2);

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
    let mut app = App::new(request);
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

/// The state of the control loop.
struct App {
    request: OutputRequest,
    /// The engine state that the user set and the last known play position.
    /// A new engine starts with these values.
    settings: EngineSettings,
    audio: Option<RunningAudio>,
    /// The highest peak since the last `peak` command, as a linear gain.
    peak: f32,
    xruns: u64,
    /// The time of the next try to open the output. `None` if the output runs.
    restart_at: Option<Instant>,
    next_default_check: Instant,
}

impl App {
    fn new(request: OutputRequest) -> Self {
        Self {
            request,
            settings: EngineSettings::default(),
            audio: None,
            peak: 0.0,
            xruns: 0,
            restart_at: None,
            next_default_check: Instant::now() + DEFAULT_DEVICE_CHECK_INTERVAL,
        }
    }

    /// Open the output device and start a new engine on it.
    fn start_audio(&mut self) -> anyhow::Result<()> {
        let device = OutputDevice::open(&self.request)?;
        let (mut engine, handle) = Engine::new(device.sample_rate() as f32, &self.settings);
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

    /// Do the regular work: read the engine status, handle stream events,
    /// restart a lost output and follow the default device.
    fn tick(&mut self) {
        self.read_engine_status();
        self.handle_stream_events();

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
                    self.settings.position = block.position;
                    self.settings.playing = block.playing;
                }
            }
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
                self.print_position();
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
                println!("Peak: {:.1} dBFS", gain_to_db(self.peak));
                self.peak = 0.0;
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

    /// Send a command to the engine. If the output does not run, the next
    /// engine gets the value from `settings`.
    fn send(&mut self, command: Command) {
        let Some(audio) = &mut self.audio else {
            return;
        };
        if audio.engine.send(command).is_err() {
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

    fn print_position(&self) {
        let settings = &self.settings;
        let signature = settings.time_signature;
        let position = MusicalPosition::from_ticks(settings.position, signature);
        let state = if settings.playing {
            "playing"
        } else {
            "stopped"
        };
        let range = settings.loop_range;
        let loop_start = MusicalPosition::from_ticks(range.start(), signature);
        let loop_end = MusicalPosition::from_ticks(range.end(), signature);
        let loop_state = if settings.loop_enabled { "on" } else { "off" };
        let metronome = if settings.metronome { "on" } else { "off" };
        println!("Position:  {position} ({state})");
        println!("Tempo:     {} BPM, {signature}", settings.tempo);
        println!("Loop:      {loop_start} to {loop_end} ({loop_state})");
        println!("Metronome: {metronome}");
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
