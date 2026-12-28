//! The state of the program, the test tone and the devices.

use sounder_core::level::gain_to_db;
use sounder_engine::{ChannelTarget, MAX_FREQUENCY, MIN_FREQUENCY};

use super::args::parse_number;
use crate::controller::{self, Controller, percent};
use crate::views;

pub(super) fn parse_frequency(value: &str) -> Result<f32, String> {
    let hz: f32 = parse_number(value)?;
    if !(MIN_FREQUENCY..=MAX_FREQUENCY).contains(&hz) {
        return Err(format!(
            "The frequency must be {MIN_FREQUENCY} to {MAX_FREQUENCY} Hz."
        ));
    }
    Ok(hz)
}

pub(crate) fn print_info(controller: &Controller) {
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
pub(crate) fn print_cpu(controller: &Controller) {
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
pub fn print_devices() -> anyhow::Result<()> {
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
