//! The state of the program, the test tone and the devices.

use sounder_core::level::gain_to_db;
use sounder_engine::{ChannelTarget, MAX_FREQUENCY, MIN_FREQUENCY};

use super::args::{parse_gain, parse_number};
use super::{Access, Line, Subject, help};
use crate::controller::{self, Controller, percent};
use crate::views;

/// The help lines of the test tone.
pub(super) const HELP_TONE: &str = "\
Test tone:
  freq <HZ>           Set the tone frequency (20 to 20000 Hz).
  vol <GAIN>          Set the tone volume (0 to 1). `vol 0` turns the tone off.
  vol <DB>db          Set the tone volume in dB, for example `vol -12db`.
";

/// The help lines of this subject.
pub(super) const HELP: &str = "\
Other:
  peak                Show the peak level since the last `peak` command.
  info                Show the output device and the stream format.
  cpu                 Show the CPU load of the engine, each track and each device, with the device peaks.
  devices             Show the output devices.
  help                Show this text.
  quit                Stop Sounder.";

/// A command of the program itself.
#[derive(Debug, Clone, PartialEq)]
pub enum ProgramCommand {
    /// Set the tone frequency in Hz.
    Frequency(f32),
    /// Set the tone volume as a linear gain.
    Volume(f32),
    /// Show the peak level.
    Peak,
    /// Show the output device and the stream format.
    Info,
    /// Show the CPU load of the engine and of each track.
    Cpu,
    /// Show the output devices.
    Devices,
    /// Show the help text.
    Help,
    /// Stop Sounder.
    Quit,
}

impl Subject for ProgramCommand {
    const WORDS: &'static [&'static str] = &[
        "freq", "vol", "peak", "info", "cpu", "devices", "help", "quit", "exit",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("freq", [hz]) => Self::Frequency(parse_frequency(hz)?),
            ("vol", [volume]) => Self::Volume(parse_gain(volume, 0.0)?),
            ("peak", []) => Self::Peak,
            ("info", []) => Self::Info,
            ("cpu", []) => Self::Cpu,
            ("devices", []) => Self::Devices,
            ("help", []) => Self::Help,
            ("quit" | "exit", []) => Self::Quit,
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Frequency(hz) => {
                controller.set_tone_frequency(hz);
                Ok(())
            }
            Self::Volume(gain) => {
                controller.set_tone_volume(gain);
                Ok(())
            }
            Self::Peak => show_peak(controller),
            Self::Info => {
                print_info(controller);
                Ok(())
            }
            Self::Cpu => {
                print_cpu(controller);
                Ok(())
            }
            Self::Devices => {
                if let Err(error) = print_devices() {
                    say!("Cannot read the devices: {error}");
                }
                Ok(())
            }
            Self::Help => {
                say!("{}", help::HELP);
                Ok(())
            }
            Self::Quit => Ok(()),
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::Quit => Access::Refused("Agents cannot stop Sounder."),
            Self::Frequency(_)
            | Self::Volume(_)
            | Self::Peak
            | Self::Info
            | Self::Cpu
            | Self::Devices
            | Self::Help => Access::Free,
        }
    }
}

/// Show the peak level and the limiter.
fn show_peak(controller: &mut Controller) -> Result<(), String> {
    controller.tick();
    let (peak, limiter) = controller.take_peak();
    say!(
        "Peak: {:.1} dBFS, limiter: {:.1} dB",
        gain_to_db(peak),
        gain_to_db(limiter)
    );
    Ok(())
}

fn parse_frequency(value: &str) -> Result<f32, String> {
    let hz: f32 = parse_number(value)?;
    if !(MIN_FREQUENCY..=MAX_FREQUENCY).contains(&hz) {
        return Err(format!(
            "The frequency must be {MIN_FREQUENCY} to {MAX_FREQUENCY} Hz."
        ));
    }
    Ok(hz)
}

fn print_info(controller: &Controller) {
    let Some(device) = controller.device_info() else {
        say!("The audio output does not run.");
        return;
    };
    let block = device
        .block_size
        .map_or_else(|| "set by the driver".to_owned(), |f| format!("{f} frames"));
    let tone = controller.settings().tone;
    say!("Device:      {} ({})", device.name, device.id);
    say!("Sample rate: {} Hz", device.sample_rate);
    say!("Channels:    {}", device.channels);
    say!("Format:      {}", device.format);
    say!("Block size:  {block}");
    say!("Underruns:   {}", controller.xruns());
    say!(
        "Threads:     {} worker(s) + audio thread",
        controller.threads()
    );
    let (wanted, audio, workers) = controller.realtime();
    let audio = match audio {
        _ if sounder_io::realtime::demoted() => "taken back (ran too long without a pause)",
        Some(true) => "yes",
        Some(false) => "refused",
        None => "not asked",
    };
    say!(
        "Real-time:   {} (audio thread: {audio}, workers: {workers} of {})",
        if wanted { "on" } else { "off" },
        controller.threads()
    );
    say!(
        "Tone:        {} Hz, {:.1} dB",
        tone.frequency,
        gain_to_db(tone.volume)
    );
}

/// Show the CPU load of the engine (mean and peak over the last half second) and of each track.
fn print_cpu(controller: &Controller) {
    let load = controller.cpu_load();
    say!(
        "Engine: {} (peak {}), {} worker thread(s)",
        percent(load.average),
        percent(load.peak),
        controller.threads()
    );
    let project = controller.project();
    for track in project.tracks() {
        let id = track.id.to_string();
        let track_load = percent(load.track(track.id));
        say!("{id:>4}  {track_load:>7}  {}", track.name);
        if let (Some(instrument), Some(status)) =
            (&track.instrument, controller.instrument_status(track.id))
        {
            say!(
                "      {:>7}  {} (peak {}, {})",
                percent(status.load),
                instrument.name(),
                peak_text(status.peak),
                views::voices_text(status.voices)
            );
        }
        print_device_loads(controller, ChannelTarget::Track(track.id));
    }
    for ret in project.returns() {
        say!("{:>4}  {:>7}  {}", ret.id.to_string(), "", ret.name);
        print_device_loads(controller, ChannelTarget::Return(ret.id));
    }
    say!("{:>4}  {:>7}  Master", "", "");
    print_device_loads(controller, ChannelTarget::Master);
}

/// Show the CPU load, the output peak and the gain reduction of each device of a channel.
fn print_device_loads(controller: &Controller, target: ChannelTarget) {
    for device in controller.project().devices(target).unwrap_or_default() {
        let Some(status) = controller.device_status(device.id) else {
            continue;
        };
        let reduction = if status.reduction < 0.0 {
            format!(", reduction {:.1} dB", status.reduction)
        } else {
            String::new()
        };
        say!(
            "      {:>7}  {} {} (peak {}{reduction})",
            percent(status.load),
            device.id,
            device.name(),
            peak_text(status.peak)
        );
    }
}

/// Give a peak (a linear gain) as dB text, or "silence".
fn peak_text(peak: f32) -> String {
    if peak > 0.0 {
        format!("{:.1} dB", gain_to_db(peak))
    } else {
        "silence".to_owned()
    }
}

/// Show the output devices. `*` marks the default device.
pub(crate) fn print_devices() -> anyhow::Result<()> {
    let devices = controller::output_devices()?;
    if devices.is_empty() {
        say!("No output devices.");
    }
    for device in devices {
        let mark = if device.is_default { "*" } else { " " };
        say!("{mark} {}  {}", device.id, device.name);
    }
    Ok(())
}
