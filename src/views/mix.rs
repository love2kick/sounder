//! Text views of the mixer, the devices and their parameters.

use sounder_core::level::gain_to_db;
use sounder_dsp::ParamInfo;
use sounder_engine::{ChannelTarget, TrackId, idle_param, instrument_model_params, model_params};
use sounder_model::{ChannelModel, Project};

use crate::controller::Meters;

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
        let pads = (track.instrument.as_ref())
            .and_then(crate::project_io::pad_mutes_text)
            .map_or_else(String::new, |pads| format!(", {pads}"));
        say!(
            "{:>6}  {:<20} {}{pads}{sends}{devices}",
            track.id,
            track.name,
            channel_text(&track.channel)
        );
    }
    for ret in project.returns() {
        say!(
            "{:>6}  {:<20} {}{}",
            ret.id,
            ret.name,
            channel_text(&ret.channel),
            device_names(&ret.devices)
        );
    }
    say!(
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
    say!(
        "{:>6}  {:>14}  {:>14}  {:>14}",
        "",
        "peak L/R dB",
        "RMS L/R dB",
        "hold L/R dB"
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
        say!(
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
            format!("{} {}{off}", d.id, d.name())
        })
        .collect();
    format!(", devices: {}", names.join(", "))
}

/// Show the device chain of a channel with all parameters.
pub fn print_fx(project: &Project, target: ChannelTarget) -> Result<(), String> {
    let devices = project
        .devices(target)
        .ok_or_else(|| format!("Channel {target} is gone. Select another track."))?;
    if devices.is_empty() {
        say!("No devices on {target}. Type `addfx {target} <KIND>` to add one.");
    }
    for (position, device) in devices.iter().enumerate() {
        let off = if device.bypass { ", bypass" } else { "" };
        let process = if device.plugin.as_ref().is_some_and(|p| p.isolated) {
            ", own process"
        } else {
            ""
        };
        say!(
            "{}. {} {}{off}{process}",
            position + 1,
            device.id,
            device.name()
        );
        print_param_list(model_params(device), &device.params, |index| {
            idle_param(device.kind, &device.params, index).map(|idle| idle.reason)
        });
    }
    Ok(())
}

/// Show the chains of a rack: the zones, the devices and the macro mappings.
pub fn print_rack(project: &Project, owner: sounder_model::RackOwner) -> Result<(), String> {
    let rack = project
        .rack(owner)
        .ok_or("No rack. Type a rack device (d3) or a track with an instrument rack.")?;
    if rack.chains.is_empty() {
        say!("The rack has no chains. Type `addchain` to add one.");
    }
    for (index, chain) in rack.chains.iter().enumerate() {
        let mut flags = String::new();
        if chain.mute {
            flags.push_str(", mute");
        }
        if chain.solo {
            flags.push_str(", solo");
        }
        say!(
            "Chain {} {}: {:.1} dB, pan {:.2}, keys {}-{}, velocity {}-{}, select {}-{}{flags}",
            index + 1,
            chain.name,
            chain.volume_db,
            chain.pan,
            chain.keys.low,
            chain.keys.high,
            chain.velocities.low,
            chain.velocities.high,
            chain.selector.low,
            chain.selector.high,
        );
        if let Some(instrument) = &chain.instrument {
            // A patch has a device ID: `patch`, `fxset` and `learn` take it.
            match instrument.id.filter(|_| instrument.is_patch()) {
                Some(id) => say!("   instrument: {id} {}", instrument.name()),
                None => say!("   instrument: {}", instrument.name()),
            }
        }
        for device in &chain.devices {
            let off = if device.bypass { ", bypass" } else { "" };
            say!("   {} {}{off}", device.id, device.name());
        }
    }
    for map in &rack.maps {
        say!(
            "{} -> {:?} from {} to {}",
            rack.macro_name(map.index),
            map.target,
            map.min,
            map.max
        );
    }
    Ok(())
}

/// Show the instrument parameters of a MIDI track with their numbers.
pub fn print_params(project: &Project, track: TrackId) -> Result<(), String> {
    let instrument = project
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .ok_or_else(|| format!("Track {track} has no instrument."))?;
    say!("Track {track}: {}", instrument.name());
    print_param_list(
        instrument_model_params(instrument),
        &instrument.params,
        |_| None,
    );
    Ok(())
}

/// Show a parameter list with numbers, values and ranges. `note` gives the
/// reason why a parameter does nothing now.
fn print_param_list(params: &[ParamInfo], values: &[f32], note: impl Fn(usize) -> Option<String>) {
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
        say!(
            "{:>3}  {:<15} {:<12} ({range}){}",
            index + 1,
            info.name,
            info.format(value),
            note(index).map_or_else(String::new, |note| format!(" {note}"))
        );
    }
}
