//! Text views for the console: position, tracks, session, mixer and meters.

use sounder_core::level::gain_to_db;
use sounder_core::time::{MusicalPosition, TimeSignature};
use sounder_dsp::ParamInfo;
use sounder_engine::{
    ChannelTarget, ClipSource, EngineSettings, Source, TrackId, idle_param,
    instrument_model_params, model_params,
};
use sounder_model::{
    AutomationOwner, ChannelModel, FollowAction, MidiClip, PluginFormat, Project, SlotState,
    TimelineContent,
};

use crate::controller::{ClipRef, Controller, Meters, midi_inputs, midi_outputs};

/// The width of a column in the session view, in characters.
const SESSION_COLUMN: usize = 16;

/// Show the transport position, what plays, the tempo, the loop and the metronome.
pub fn print_position(controller: &Controller) {
    let settings = controller.settings();
    let song = settings.time_signature;
    let signature = controller.play_signature();
    let position = MusicalPosition::from_ticks(controller.play_position(), signature);
    let state = match (settings.playing, controller.source()) {
        (false, _) => "stopped",
        (true, Source::Arrangement) => "the arrangement plays",
        (true, Source::Grid) => "the Session grid plays",
    };
    let range = settings.loop_range;
    let loop_start = MusicalPosition::from_ticks(range.start(), song);
    let loop_end = MusicalPosition::from_ticks(range.end(), song);
    let loop_state = if settings.loop_enabled { "on" } else { "off" };
    let metronome = if settings.metronome { "on" } else { "off" };
    say!("Position:  {position} ({state})");
    if controller.is_grid_playing() {
        let waits = MusicalPosition::from_ticks(settings.position, song);
        say!("Song:      waits at {waits}");
    }
    say!("Tempo:     {} BPM, {signature}", controller.play_tempo());
    say!("Loop:      {loop_start} to {loop_end} ({loop_state})");
    say!("Metronome: {metronome}");
}

/// Show the clip slots: one column for each track, one row for each scene.
///
/// A mark before each clip name gives the state: `>` plays, `*` waits for the
/// launch grid, `x` stops at the next grid step, `.` does not play.
pub fn print_session(controller: &Controller) {
    let project = controller.project();
    let settings = controller.settings();
    say!(
        "Launch grid: {}. Arrangement: {}.",
        settings.launch_quantization,
        if controller.source() == Source::Grid {
            "silent, the grid plays (type `arrangement`)"
        } else if controller.is_off_arrangement() {
            "off on some tracks (type `arrangement`)"
        } else {
            "on"
        }
    );
    if project.scenes().is_empty() {
        say!("No scenes. Type `addscene` to add one.");
        return;
    }
    let mut header = format!("{:<SESSION_COLUMN$}", "Scene");
    for track in project.tracks() {
        header.push_str(&cell(&format!("{} {}", track.id, track.name)));
    }
    say!("{header}");
    for (index, scene) in project.scenes().iter().enumerate() {
        let mark = if index == controller.selected_scene() {
            ">"
        } else {
            " "
        };
        let mut row = cell(&format!("{mark}{} {}", index + 1, scene.name));
        for track in project.tracks() {
            let state = controller.slot_state(track.id, index);
            let text = match project.slot(track.id, index) {
                Some(slot) => format!("{} {}", slot_mark(state), slot.name),
                None if state != SlotState::Empty => format!("{} recording", slot_mark(state)),
                None => "-".to_owned(),
            };
            row.push_str(&cell(&text));
        }
        say!("{row}");
    }
}

/// Print the text notes of the project with their numbers, and the last work.
pub fn print_text_notes(controller: &Controller) {
    if let Some(last) = controller.last_edits() {
        say!("{}", crate::project_io::last_work_text(last));
    }
    let notes = controller.notes();
    if notes.is_empty() {
        say!("No notes. `note <TEXT>` parks an idea.");
    }
    for note in notes {
        let mark = if note.done { "x" } else { " " };
        let place = controller.note_place_text(controller.place_of_note(note), true);
        let agent = if note.by_agent { "agent" } else { "" };
        let mut end = String::new();
        for part in [place.as_str(), agent] {
            if !part.is_empty() {
                end.push_str(&format!(" · {part}"));
            }
        }
        say!("  {:>3} [{mark}] {}{end}", note.id, note.text);
    }
}

/// Show the scenes with their settings, and the clip launch settings that
/// are not the defaults.
pub fn print_scenes(controller: &Controller) {
    let project = controller.project();
    let signature = controller.settings().time_signature;
    let status = controller.scene_status();
    let scene_name =
        |scene: Option<usize>| scene.map_or("none".to_owned(), |s| (s + 1).to_string());
    say!(
        "Selected scene: {}. Playing: {}. Queued: {}.",
        controller.selected_scene() + 1,
        scene_name(status.playing),
        scene_name(status.queued)
    );
    for (index, scene) in project.scenes().iter().enumerate() {
        let tempo = scene.tempo.map_or("-".to_owned(), |t| format!("{t} BPM"));
        let sig = scene.time_signature().map_or("-".to_owned(), |s| {
            format!("{}/{}", s.numerator(), s.denominator())
        });
        let follow = scene
            .follow
            .map_or("-".to_owned(), |f| follow_text(&f, signature));
        let bars = format!(
            "{}{}",
            controller.line_bars(index),
            if scene.bars.is_some() { "" } else { " auto" }
        );
        let bars = match scene.repeat_count() {
            1 => bars,
            repeats => format!("{bars} ×{repeats}"),
        };
        say!(
            "{:<4}{:<18}bars {bars:<9}tempo {tempo:<10}sig {sig:<6}follow {follow}",
            index + 1,
            scene.name
        );
    }
    for track in project.tracks() {
        for (index, slot) in track.slots.iter().enumerate() {
            let Some(slot) = slot else {
                continue;
            };
            let launch = &slot.launch;
            let mut parts = Vec::new();
            if let Some(grid) = launch.quantization {
                parts.push(format!("grid {grid}"));
            }
            if launch.legato {
                parts.push("legato".to_owned());
            }
            if launch.velocity > 0.0 {
                parts.push(format!("velocity {:.0} %", launch.velocity * 100.0));
            }
            if let Some(follow) = &launch.follow {
                parts.push(format!("follow {}", follow_text(follow, signature)));
            }
            if !parts.is_empty() {
                say!(
                    "Slot {}:{} {}: {}",
                    track.id,
                    index + 1,
                    slot.name,
                    parts.join(", ")
                );
            }
        }
    }
}

/// Give a follow action for people, for example `next 75 % / stop after 2 bars`.
///
/// The time is in the bars and beats of `signature`.
pub fn follow_text(follow: &FollowAction, signature: TimeSignature) -> String {
    let actions = if follow.chance_a >= 1.0 {
        follow.a.label().to_owned()
    } else {
        format!(
            "{} {:.0} % / {}",
            follow.a.label(),
            follow.chance_a * 100.0,
            follow.b.label()
        )
    };
    if follow.linked {
        format!("{actions} at the clip end")
    } else {
        format!("{actions} after {}", time_text(follow.time, signature))
    }
}

/// Give a time in ticks as whole bars, else as whole beats, else as ticks.
fn time_text(ticks: f64, signature: TimeSignature) -> String {
    let beats = ticks / f64::from(signature.ticks_per_beat());
    let bars = beats / f64::from(signature.numerator());
    if bars.fract() == 0.0 {
        format!("{bars} bars")
    } else if beats.fract() == 0.0 {
        format!("{beats} beats")
    } else {
        format!("{ticks:.0} ticks")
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

/// Give the number of voices that play as text, for example `1 voice` or `3 voices`.
pub fn voices_text(voices: u16) -> String {
    if voices == 1 {
        "1 voice".to_owned()
    } else {
        format!("{voices} voices")
    }
}

/// Show the tracks: kind, arm state and number of timeline clips.
pub fn print_tracks(project: &Project, _signature: TimeSignature, pending: usize) {
    for track in project.tracks() {
        let kind = match (&track.instrument, track.is_midi()) {
            (Some(instrument), _) => format!("MIDI, {}", instrument.kind.label()),
            (None, true) => "MIDI, no instrument".to_owned(),
            (None, false) => "audio".to_owned(),
        };
        let clips = match track.clips.len() {
            0 => "no timeline clips".to_owned(),
            1 => "1 timeline clip".to_owned(),
            count => format!("{count} timeline clips"),
        };
        say!(
            "{:>3}  {}  {kind}{}{}, {clips}",
            track.id,
            track.name,
            if track.armed { ", armed" } else { "" },
            if track.is_midi() {
                midi_route_text(track)
            } else {
                String::new()
            },
        );
    }
    if project.tracks().is_empty() {
        say!("No tracks. Type `load <PATH>` to load an audio file.");
    }
    if pending > 0 {
        say!("Files in progress: {pending}.");
    }
}

/// Show the timeline clips of all tracks: ID, track, position, length and content.
pub fn print_clips(project: &Project, settings: &EngineSettings) {
    let signature = settings.time_signature;
    let tempo = settings.tempo;
    let ticks_per_bar = f64::from(signature.ticks_per_bar());
    let mut empty = true;
    for track in project.tracks() {
        for clip in &track.clips {
            empty = false;
            let start = MusicalPosition::from_ticks(clip.start(), signature);
            let end = MusicalPosition::from_ticks(clip.end(tempo), signature);
            let bars = clip.length(tempo) / ticks_per_bar;
            let detail = match &clip.content {
                TimelineContent::Audio(audio) => {
                    let storage = match &audio.clip.source {
                        ClipSource::Memory(_) => "in memory".to_owned(),
                        ClipSource::Stream(cache) => {
                            format!("stream, {} missed samples", cache.misses())
                        }
                    };
                    let mut warp = match audio.warp {
                        None => String::new(),
                        Some(bpm) => format!(", warp {bpm} BPM {}", audio.warp_mode.name()),
                    };
                    if audio.transpose != 0.0 {
                        warp += &format!(", {:+} st", audio.transpose);
                    }
                    if audio.clip.params.reverse {
                        warp += ", reverse";
                    }
                    let timeline = project.song().timeline(48_000.0, tempo, signature);
                    if audio.needs_render()
                        && !audio.is_rendered(&audio.clip_tempo(&timeline, clip.start()))
                    {
                        warp += " (render in progress)";
                    }
                    format!("audio, {storage}{warp}")
                }
                TimelineContent::Midi(midi) => format!("MIDI, {} notes", midi.clip.notes().len()),
            };
            let looped = if clip.is_looped() { ", looped" } else { "" };
            say!(
                "{:>4}  track {}  {start} to {end} ({bars:.2} bars{looped})  {}  {detail}",
                clip.id,
                track.id,
                clip.name
            );
        }
    }
    if empty {
        say!("No timeline clips.");
    }
}

/// Show the notes of a MIDI clip with their numbers. Positions are from the clip start.
pub fn print_notes(clip: &MidiClip, signature: TimeSignature) {
    let bars = clip.length() / f64::from(signature.ticks_per_bar());
    let loop_text = match (clip.looped, clip.loop_start()) {
        (false, _) => String::new(),
        (true, 0.0) => ", looped".to_owned(),
        (true, start) => format!(
            ", looped from {}",
            MusicalPosition::from_ticks(start, signature)
        ),
    };
    say!(
        "{} notes, clip length {bars:.2} bars{loop_text}",
        clip.notes().len(),
    );
    for (index, note) in clip.notes().iter().enumerate() {
        let mut extra = String::new();
        if note.velocity_range != 0 {
            extra += &format!(" ({:+})", note.velocity_range);
        }
        if note.chance < sounder_model::FULL_CHANCE {
            extra += &format!("  chance {} %", note.chance);
        }
        if note.muted {
            extra += "  muted";
        }
        for kind in sounder_core::midi::OffsetKind::ALL {
            if note.offsets.get(kind) != 0 {
                let text = kind.text(note.offsets.get(kind));
                extra += &format!("  {} {text}", kind.name().to_lowercase());
            }
        }
        say!(
            "{:>4}  {}  {:>6} ticks  {:<4} ({})  velocity {}{extra}",
            index + 1,
            MusicalPosition::from_ticks(note.start, signature),
            note.length.round(),
            sounder_dsp::param::note_name(note.pitch),
            note.pitch,
            note.velocity
        );
    }
}

/// Show the steps of a MIDI clip on a drum track: one row for each pad that
/// has steps, `x` for a step, `X` for an accent, `.` for an empty step.
pub fn print_steps(controller: &Controller, clip: ClipRef) -> Result<(), String> {
    let (settings, pitches) = controller.step_settings(clip)?;
    let (_, midi) = controller
        .midi_clip(clip)
        .ok_or("The clip is not a MIDI clip.")?;
    let count = settings.count(midi.length());
    say!(
        "{count} steps of {} ticks, swing {:.0} %",
        settings.step,
        settings.swing * 100.0
    );
    for (pad, pitch) in pitches.iter().enumerate() {
        let row: String = (0..count)
            .map(|index| match settings.read(midi.notes(), *pitch, index) {
                Some(step) if step.velocity >= 120 => 'X',
                Some(_) => 'x',
                None => '.',
            })
            .collect();
        if row.contains(['x', 'X']) {
            say!(
                "pad {:>2} {:<4} {row}",
                pad + 1,
                sounder_dsp::param::note_name(*pitch)
            );
        }
    }
    Ok(())
}

/// Show the automation lanes of a track or a slot with their points.
pub fn print_automation(controller: &Controller, owner: AutomationOwner) -> Result<(), String> {
    let lanes = controller
        .project()
        .lanes(owner)
        .ok_or_else(|| format!("The {owner} is gone. Select another one."))?;
    let signature = controller.settings().time_signature;
    if lanes.is_empty() {
        say!("The {owner} has no automation lanes.");
    }
    for lane in lanes {
        let info = controller.target_info(owner.channel(), lane.target);
        let name = controller.target_label(owner.channel(), lane.target).name();
        let state = if lane.overridden {
            " (off: manual change)"
        } else {
            ""
        };
        say!("{} [{}]{state}", name, lane.target);
        for (index, point) in lane.envelope.points().iter().enumerate() {
            let value = info
                .as_ref()
                .map_or_else(|| point.value.to_string(), |i| i.scale.format(point.value));
            let curve = if point.curve == 0.0 {
                String::new()
            } else {
                format!("  curve {:+.2}", point.curve)
            };
            say!(
                "  {:>3}  {}  {value}{curve}",
                index + 1,
                MusicalPosition::from_ticks(point.tick, signature)
            );
        }
    }
    Ok(())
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

/// Show the plugin folders of each format with the number of their plugins.
pub fn print_plugin_folders(controller: &Controller) {
    for format in [PluginFormat::Vst3, PluginFormat::Clap] {
        say!("{} folders:", format.label());
        for line in controller.plugin_folder_lines(format) {
            let kind = if line.standard { " (standard)" } else { "" };
            say!("  {}{kind}: {}", line.path.display(), line.state_text());
            for text in line.warnings() {
                say!("     {text}");
            }
        }
    }
    say!("Settings → Plugins in the window changes the folders.");
}

/// Show the known plugins with their numbers, and the files that the scan could not read.
pub fn print_plugins(catalog: &sounder_plugin::Catalog) {
    if catalog.plugins().is_empty() {
        say!(
            "No plugins found. Type `pluginfolders` to see the folders, put plugins there and type `rescan`."
        );
    }
    for (index, plugin) in catalog.plugins().iter().enumerate() {
        let kind = if plugin.is_instrument() {
            "instrument"
        } else {
            "effect"
        };
        say!(
            "{:>3}  {}  ({} {kind}, {} {})  {}",
            index + 1,
            plugin.name,
            plugin.format.label(),
            plugin.vendor,
            plugin.version,
            plugin.id
        );
    }
    for error in catalog.errors() {
        say!(
            "     not loaded: {} ({})",
            error.path.display(),
            error.message
        );
    }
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

/// Show the MIDI ports with their numbers, and the open ports.
pub fn print_midi_ports(controller: &Controller) -> Result<(), String> {
    let inputs = midi_inputs()?;
    let outputs = midi_outputs()?;
    say!("MIDI inputs:");
    for (index, port) in inputs.iter().enumerate() {
        say!("{:>3}  {}", index + 1, port.name);
    }
    say!("MIDI outputs:");
    for (index, port) in outputs.iter().enumerate() {
        say!("{:>3}  {}", index + 1, port.name);
    }
    let names = |ports: Vec<sounder_io::midi::MidiPort>| {
        let names: Vec<String> = ports.into_iter().map(|p| p.name).collect();
        if names.is_empty() {
            "none".to_owned()
        } else {
            names.join(", ")
        }
    };
    say!(
        "Open inputs: {}. Open outputs: {}.",
        names(controller.midi_input_ports()),
        names(controller.midi_output_ports()),
    );
    if !controller.clock_outputs().is_empty() {
        say!("MIDI clock to: {}.", controller.clock_outputs().join(", "));
    }
    if let Some(port) = controller.clock_follow() {
        say!("Follows the MIDI clock of: {port}.");
    }
    Ok(())
}

/// Give the monitor setting and the MIDI routes of a MIDI track, for the track list.
fn midi_route_text(track: &sounder_model::TrackModel) -> String {
    let channel = |c: Option<u8>| c.map_or_else(|| "all".to_owned(), |c| (c + 1).to_string());
    let input = format!(
        ", monitor {}, in {} ch {}",
        track.monitor.label(),
        track.midi_input.port.as_deref().unwrap_or("all"),
        channel(track.midi_input.channel)
    );
    let output = match &track.midi_output {
        Some(route) => format!(
            ", out {} ch {}",
            route.port.as_deref().unwrap_or("all"),
            route.channel + 1
        ),
        None => String::new(),
    };
    input + &output
}

/// Give the lines of a patch for the console: the modules with their values
/// and ports, the cables, the modules of the sub-patches indented.
pub fn describe_patch(patch: &sounder_patch::Patch) -> Vec<String> {
    let knobs: Vec<String> = patch
        .knobs
        .iter()
        .enumerate()
        .filter(|(_, name)| !name.is_empty())
        .map(|(i, name)| format!("{} {name}", i + 1))
        .collect();
    let mut lines = vec![format!(
        "Sounder Patch \"{}\" ({}, {} voice(s)){}",
        patch.name,
        patch.kind.label(),
        patch.voices,
        if knobs.is_empty() {
            String::new()
        } else {
            format!(", knobs: {}", knobs.join(", "))
        }
    )];
    describe_graph(&patch.graph, "", &mut lines);
    lines.extend(describe_panel(patch));
    lines
}

/// Give one line for each item of the panel of a patch: its number (from
/// 1), its control, its parameter or source, its cell and its size.
pub fn describe_panel(patch: &sounder_patch::Patch) -> Vec<String> {
    if patch.panel.is_empty() {
        return vec!["Panel: a knob for each knob module (no items).".into()];
    }
    let mut lines = vec!["Panel:".to_owned()];
    for (index, item) in patch.panel.iter().enumerate() {
        let what = match (&item.source, item.control.is_parameter()) {
            (_, true) => format!(
                "knob {} \"{}\"",
                item.knob + 1,
                patch.knob_name(usize::from(item.knob))
            ),
            (Some(source), _) => format!("{}.{}", source.module, source.output + 1),
            (None, _) => format!("\"{}\"", item.text),
        };
        lines.push(format!(
            "  {} {} {what} at {},{} size {}x{}",
            index + 1,
            item.control.label(),
            item.cell.0,
            item.cell.1,
            item.size.0,
            item.size.1
        ));
    }
    lines
}

/// Add the lines of `graph` with the path prefix `prefix` (empty at the top).
fn describe_graph(graph: &sounder_patch::Graph, prefix: &str, lines: &mut Vec<String>) {
    let indent = "  ".repeat(prefix.matches('/').count() + 1);
    for module in &graph.modules {
        let path = format!("{prefix}{}", module.id);
        let specs = module.param_specs();
        let values: Vec<String> = specs
            .iter()
            .zip(&module.params)
            .map(
                |(spec, value)| match spec.steps.get(value.round().max(0.0) as usize) {
                    Some(step) if !spec.steps.is_empty() => format!("{}={step}", spec.name),
                    _ => format!("{}={value}", spec.name),
                },
            )
            .collect();
        let inputs: Vec<String> = module.inputs().into_iter().map(|p| p.name).collect();
        let outputs: Vec<String> = module.outputs().into_iter().map(|p| p.name).collect();
        let mut line = format!(
            "{indent}{path} {} \"{}\"",
            module.kind.label(),
            module.title()
        );
        if module.voicing != sounder_patch::Voicing::Auto {
            line.push_str(&format!(" [{:?}]", module.voicing).to_lowercase());
        }
        for (label, list) in [("", &values), ("in: ", &inputs), ("out: ", &outputs)] {
            if !list.is_empty() {
                line.push_str(&format!("  {label}{}", list.join(", ")));
            }
        }
        lines.push(line);
        if !module.code.is_empty() {
            lines.push(format!(
                "{indent}  code: {}",
                module.code.replace('\n', " ")
            ));
        }
        if let Some(sub) = &module.sub {
            describe_graph(sub, &format!("{path}/"), lines);
        }
    }
    for cable in &graph.cables {
        let port = |id: sounder_patch::ModuleId, index: u8, output: bool| {
            let names = graph.module(id).map(|m| {
                if output {
                    m.outputs().into_iter().map(|p| p.name).collect::<Vec<_>>()
                } else {
                    m.inputs().into_iter().map(|p| p.name).collect()
                }
            });
            let name = names
                .and_then(|n| n.get(usize::from(index)).cloned())
                .unwrap_or_else(|| (index + 1).to_string());
            format!("{prefix}{id}.{name}")
        };
        lines.push(format!(
            "{indent}{} -> {}",
            port(cable.from, cable.output, true),
            port(cable.to, cable.input, false)
        ));
    }
}

/// Give the lines of the module kinds for the console: the label, the name,
/// the ports with their rates and the parameters, by group.
pub fn describe_module_kinds() -> Vec<String> {
    let mut lines = Vec::new();
    let mut group = None;
    for kind in sounder_patch::ModuleKind::ALL {
        let category = kind.category();
        if group != Some(category) {
            lines.push(format!("{}:", category.name()));
            group = Some(category);
        }
        let inputs: Vec<String> = kind
            .inputs()
            .iter()
            .map(|p| format!("{} ({})", p.name, p.rate.name()))
            .collect();
        let outputs: Vec<&str> = kind.outputs().iter().map(|p| p.name).collect();
        let params: Vec<&str> = kind.params().iter().map(|p| p.name).collect();
        let mut line = format!("  {:<11} {}", kind.label(), kind.name());
        for (label, list) in [
            ("in", inputs.join(", ")),
            ("out", outputs.join(", ")),
            ("params", params.join(", ")),
        ] {
            if !list.is_empty() {
                line.push_str(&format!(". {label}: {list}"));
            }
        }
        lines.push(line);
    }
    lines.push(
        "  Core and subpatch modules take their ports from their code or from their \
         subin and subout modules."
            .into(),
    );
    lines
}

#[cfg(test)]
mod tests {
    #[test]
    fn voice_text_has_singular_and_plural() {
        assert_eq!(super::voices_text(1), "1 voice");
        assert_eq!(super::voices_text(0), "0 voices");
        assert_eq!(super::voices_text(4), "4 voices");
    }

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

    #[test]
    fn follow_text_uses_bars_beats_or_ticks() {
        use sounder_model::{FollowAction, FollowKind};

        let four = TimeSignature::default();
        let three = TimeSignature::new(3, 4).unwrap();
        let follow = |time, chance_a| FollowAction {
            a: FollowKind::Next,
            b: FollowKind::Stop,
            chance_a,
            time,
            linked: false,
        };
        assert_eq!(
            follow_text(&follow(7_680.0, 1.0), four),
            "next after 2 bars"
        );
        assert_eq!(
            follow_text(&follow(3_840.0, 1.0), three),
            "next after 4 beats"
        );
        assert_eq!(
            follow_text(&follow(100.0, 0.75), four),
            "next 75 % / stop after 100 ticks"
        );
    }
}
