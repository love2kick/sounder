//! Text views for the console: position, tracks, session, mixer and meters.

use sounder_core::level::gain_to_db;
use sounder_core::time::{MusicalPosition, TimeSignature};
use sounder_dsp::ParamInfo;
use sounder_engine::{ChannelTarget, ClipSource, EngineSettings, TrackId, device_params};
use sounder_model::{ChannelModel, Project, SlotState};

use crate::controller::{Controller, Meters, instrument_params, midi_inputs, midi_outputs};

/// The width of a column in the session view, in characters.
const SESSION_COLUMN: usize = 16;

/// Show the transport position, the tempo, the loop and the metronome.
pub fn print_position(settings: &EngineSettings) {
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

/// Show the clip slots: one column for each track, one row for each scene.
///
/// A mark before each clip name gives the state: `>` plays, `*` waits for the
/// launch grid, `x` stops at the next grid step, `.` does not play.
pub fn print_session(controller: &Controller) {
    let project = controller.project();
    let settings = controller.settings();
    println!(
        "Launch grid: {}. Arrangement: {}.",
        settings.launch_quantization,
        if controller.is_off_arrangement() {
            "off on some tracks (type `arrangement`)"
        } else {
            "on"
        }
    );
    if project.scenes().is_empty() {
        println!("No scenes. Type `addscene` to add one.");
        return;
    }
    let mut header = format!("{:<SESSION_COLUMN$}", "Scene");
    for track in project.tracks() {
        header.push_str(&cell(&format!("{} {}", track.id, track.name)));
    }
    println!("{header}");
    for (index, scene) in project.scenes().iter().enumerate() {
        let mut row = cell(&format!("{} {}", index + 1, scene.name));
        for track in project.tracks() {
            let state = controller.slot_state(track.id, index);
            let text = match project.slot(track.id, index) {
                Some(slot) => format!("{} {}", slot_mark(state), slot.name),
                None if state != SlotState::Empty => format!("{} recording", slot_mark(state)),
                None => "-".to_owned(),
            };
            row.push_str(&cell(&text));
        }
        println!("{row}");
    }
}

/// Give the state mark of a clip slot.
fn slot_mark(state: SlotState) -> &'static str {
    match state {
        SlotState::Empty => "-",
        SlotState::Stopped => ".",
        SlotState::Queued => "*",
        SlotState::Playing => ">",
        SlotState::Stopping => "x",
        SlotState::Recording => "o",
    }
}

/// Give a text as one session column: cut or padded to the column width.
fn cell(text: &str) -> String {
    let cut: String = text.chars().take(SESSION_COLUMN - 1).collect();
    format!("{cut:<SESSION_COLUMN$}")
}

/// Show the tracks with their clips.
pub fn print_tracks(project: &Project, signature: TimeSignature, pending: usize) {
    let ticks_per_bar = f64::from(signature.ticks_per_bar());
    for track in project.tracks() {
        if let Some(instrument) = &track.instrument {
            let timeline = track.midi_clip.as_ref().map_or_else(
                || "no timeline clip".to_owned(),
                |clip| {
                    let start = MusicalPosition::from_ticks(clip.start, signature);
                    format!(
                        "timeline clip at {start}, {:.1} bars",
                        clip.length / ticks_per_bar
                    )
                },
            );
            println!(
                "{:>3}  {}  MIDI, {}{}{}, {timeline}",
                track.id,
                track.name,
                instrument.kind.label(),
                if track.armed { ", armed" } else { "" },
                if track.midi_out { ", MIDI out" } else { "" },
            );
            continue;
        }
        let Some(clip) = &track.clip else {
            println!("{:>3}  {}  (no clip)", track.id, track.name);
            continue;
        };
        let params = &clip.params;
        let start = MusicalPosition::from_ticks(params.start, signature);
        let length = if params.looped {
            format!("loop of {:.1} bars", params.loop_length / ticks_per_bar)
        } else {
            let seconds = params.content_frames() as f64 / f64::from(clip.sample_rate);
            format!("{seconds:.1} s")
        };
        let storage = match &clip.source {
            ClipSource::Memory(_) => "in memory".to_owned(),
            ClipSource::Stream(cache) => format!("stream, {} missed samples", cache.misses()),
        };
        println!(
            "{:>3}  {}  start {start}, {length}, {storage}",
            track.id, track.name
        );
    }
    if project.tracks().is_empty() {
        println!("No tracks. Type `load <PATH>` to load an audio file.");
    }
    if pending > 0 {
        println!("Files in progress: {pending}.");
    }
}

/// Give the volume, pan, mute and solo of a channel as text.
fn channel_text(channel: &ChannelModel) -> String {
    let mut text = format!(
        "vol {:>6.1} dB, pan {:>+5.2}",
        gain_to_db(channel.volume),
        channel.pan
    );
    if channel.mute {
        text.push_str(", MUTE");
    }
    if channel.solo {
        text.push_str(", SOLO");
    }
    text
}

/// Show all mixer channels: tracks with sends, return tracks and the master track.
pub fn print_mixer(project: &Project) {
    for track in project.tracks() {
        let sends: Vec<String> = track
            .sends
            .iter()
            .map(|send| {
                let mode = if send.pre_fader { "pre" } else { "post" };
                format!("{} {:.1} dB {mode}", send.target, gain_to_db(send.level))
            })
            .collect();
        let devices = device_names(&track.devices);
        let sends = if sends.is_empty() {
            String::new()
        } else {
            format!(", sends: {}", sends.join("; "))
        };
        println!(
            "{:>6}  {:<20} {}{sends}{devices}",
            track.id,
            track.name,
            channel_text(&track.channel)
        );
    }
    for ret in project.returns() {
        println!(
            "{:>6}  {:<20} {}{}",
            ret.id,
            ret.name,
            channel_text(&ret.channel),
            device_names(&ret.devices)
        );
    }
    println!(
        "{:>6}  {:<20} {}{}",
        "master",
        "Master",
        channel_text(project.master()),
        device_names(project.devices(ChannelTarget::Master).unwrap_or_default())
    );
}

/// Show the last levels and the peak hold of all channels.
pub fn print_meters(project: &Project, meters: &Meters) {
    let targets = project
        .tracks()
        .iter()
        .map(|t| ChannelTarget::Track(t.id))
        .chain(
            project
                .returns()
                .iter()
                .map(|r| ChannelTarget::Return(r.id)),
        )
        .chain([ChannelTarget::Master]);
    println!(
        "{:>6}  {:>14}  {:>14}  {:>14}",
        "", "peak L/R dB", "RMS L/R dB", "hold L/R dB"
    );
    for target in targets {
        let levels = meters.levels.get(&target).copied().unwrap_or_default();
        let hold = meters.hold.get(&target).copied().unwrap_or_default();
        let pair = |values: [f32; 2]| {
            format!(
                "{:>6.1} {:>6.1}",
                gain_to_db(values[0]),
                gain_to_db(values[1])
            )
        };
        println!(
            "{:>6}  {:>14}  {:>14}  {:>14}",
            target.to_string(),
            pair(levels.peak),
            pair(levels.rms),
            pair(hold)
        );
    }
}

/// Give the device names of a chain for the mixer view, or an empty text.
fn device_names(devices: &[sounder_model::DeviceModel]) -> String {
    if devices.is_empty() {
        return String::new();
    }
    let names: Vec<String> = devices
        .iter()
        .map(|d| {
            let off = if d.bypass { " (bypass)" } else { "" };
            format!("{} {}{off}", d.id, d.kind.name())
        })
        .collect();
    format!(", devices: {}", names.join(", "))
}

/// Show the device chain of a channel with all parameters.
pub fn print_fx(project: &Project, target: ChannelTarget) -> Result<(), String> {
    let devices = project
        .devices(target)
        .ok_or_else(|| format!("No channel {target}."))?;
    if devices.is_empty() {
        println!("No devices on {target}. Type `addfx {target} <KIND>` to add one.");
    }
    for (position, device) in devices.iter().enumerate() {
        let off = if device.bypass { ", bypass" } else { "" };
        println!(
            "{}. {} {}{off}",
            position + 1,
            device.id,
            device.kind.name()
        );
        print_param_list(device_params(device.kind), &device.params);
    }
    Ok(())
}

/// Show the instrument parameters of a MIDI track with their numbers.
pub fn print_params(project: &Project, track: TrackId) -> Result<(), String> {
    let instrument = project
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .ok_or_else(|| format!("Track {track} is not a MIDI track."))?;
    println!("Track {track}: {}", instrument.kind.label());
    print_param_list(instrument_params(instrument.kind), &instrument.params);
    Ok(())
}

/// Show a parameter list with numbers, values and ranges.
fn print_param_list(params: &[ParamInfo], values: &[f32]) {
    for (index, info) in params.iter().enumerate() {
        let value = values.get(index).copied().unwrap_or(info.default);
        let range = if info.steps.is_empty() {
            format!("{} to {}", info.min, info.max)
        } else {
            info.steps
                .iter()
                .enumerate()
                .map(|(n, name)| format!("{n}={name}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        println!(
            "{:>3}  {:<15} {:<12} ({range})",
            index + 1,
            info.name,
            info.format(value)
        );
    }
}

/// Show the MIDI ports with their numbers, and the open ports.
pub fn print_midi_ports(controller: &Controller) -> Result<(), String> {
    let inputs = midi_inputs()?;
    let outputs = midi_outputs()?;
    println!("MIDI inputs:");
    for (index, port) in inputs.iter().enumerate() {
        println!("{:>3}  {}", index + 1, port.name);
    }
    println!("MIDI outputs:");
    for (index, port) in outputs.iter().enumerate() {
        println!("{:>3}  {}", index + 1, port.name);
    }
    let open = |port: Option<String>| port.unwrap_or_else(|| "none".to_owned());
    println!(
        "Open input: {}. Open output: {}.",
        open(controller.midi_input_port().map(|p| p.name.clone())),
        open(controller.midi_output_port().map(|p| p.name)),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_has_fixed_width() {
        assert_eq!(cell("ab").chars().count(), SESSION_COLUMN);
        assert_eq!(cell(&"x".repeat(40)).chars().count(), SESSION_COLUMN);
        assert!(cell(&"x".repeat(40)).ends_with(' '));
    }

    #[test]
    fn each_slot_state_has_its_own_mark() {
        let states = [
            SlotState::Empty,
            SlotState::Stopped,
            SlotState::Queued,
            SlotState::Playing,
            SlotState::Stopping,
            SlotState::Recording,
        ];
        let marks: std::collections::HashSet<_> = states.into_iter().map(slot_mark).collect();
        assert_eq!(marks.len(), states.len());
    }
}
