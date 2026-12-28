//! Audio edits, takes and recording settings.

use sounder_engine::TrackId;
use sounder_model::{ClipId, ExternalInput, WarpMode};

use super::args::{
    BarPosition, parse_bar_position, parse_clip, parse_number, parse_on_off, parse_track,
};
use crate::audio_edit::SliceMode;
use crate::controller::Controller;

/// An audio edit, a take or a recording setting of the console.
#[derive(Debug, Clone, PartialEq)]
pub enum EditCommand {
    WarpMode(ClipId, WarpMode),
    Markers(ClipId),
    AddMarker(ClipId, f64),
    MoveMarker(ClipId, usize, f64),
    RemoveMarker(ClipId, usize),
    DetectTempo(ClipId),
    Transients(ClipId),
    Gain(ClipId, f32),
    Transpose(ClipId, f32),
    Reverse(ClipId, bool),
    Fades(ClipId, f32, f32),
    SeamFade(ClipId, f32),
    Crossfade(ClipId, f64),
    Consolidate(TrackId, BarPosition, BarPosition),
    Slice(ClipId, SliceSpec),
    DrumsToMidi(ClipId),
    Takes(TrackId),
    Comp(TrackId, usize, BarPosition, BarPosition),
    RemoveTake(TrackId, usize),
    CountIn(u32),
    PunchIn(bool),
    PunchOut(bool),
    ExternalInput(TrackId, ExternalInput),
}

/// The slice grid of the console: transients or a note value in quarter notes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SliceSpec {
    Transients,
    Quarters(f64),
    Bar,
}

/// Read an audio edit command. See [`EditCommand`].
pub(super) fn parse_edit(name: &str, args: &[&str]) -> Result<EditCommand, String> {
    let wrong = || format!("Incorrect arguments for `{name}`. Type `help` to see the commands.");
    let index = |value: &str| -> Result<usize, String> {
        match parse_number::<usize>(value)? {
            0 => Err("Numbers start at 1.".into()),
            n => Ok(n - 1),
        }
    };
    Ok(match (name, args) {
        ("warpmode", [clip, mode]) => {
            let mode = WarpMode::ALL
                .into_iter()
                .find(|m| m.name().replace('-', "").eq_ignore_ascii_case(mode))
                .ok_or("Type beats, tones, texture, repitch or complex.")?;
            EditCommand::WarpMode(parse_clip(clip)?, mode)
        }
        ("markers", [clip]) => EditCommand::Markers(parse_clip(clip)?),
        ("marker", [clip, "add", seconds]) => {
            EditCommand::AddMarker(parse_clip(clip)?, parse_number(seconds)?)
        }
        ("marker", [clip, "move", n, beats]) => {
            EditCommand::MoveMarker(parse_clip(clip)?, index(n)?, parse_number(beats)?)
        }
        ("marker", [clip, "del", n]) => EditCommand::RemoveMarker(parse_clip(clip)?, index(n)?),
        ("detecttempo", [clip]) => EditCommand::DetectTempo(parse_clip(clip)?),
        ("transients", [clip]) => EditCommand::Transients(parse_clip(clip)?),
        ("clipgain", [clip, db]) => {
            EditCommand::Gain(parse_clip(clip)?, parse_number(db.trim_end_matches("db"))?)
        }
        ("transpose", [clip, st]) => EditCommand::Transpose(parse_clip(clip)?, parse_number(st)?),
        ("reverse", [clip, state]) => EditCommand::Reverse(parse_clip(clip)?, parse_on_off(state)?),
        ("fades", [clip, fade_in, fade_out]) => EditCommand::Fades(
            parse_clip(clip)?,
            parse_number(fade_in)?,
            parse_number(fade_out)?,
        ),
        ("seamfade", [clip, ms]) => EditCommand::SeamFade(parse_clip(clip)?, parse_number(ms)?),
        ("clipxfade", [clip, beats]) => {
            EditCommand::Crossfade(parse_clip(clip)?, parse_number(beats)?)
        }
        ("consolidate", [track, from, to]) => EditCommand::Consolidate(
            parse_track(track)?,
            parse_bar_position(from)?,
            parse_bar_position(to)?,
        ),
        ("slice", [clip, grid]) => {
            let spec = match *grid {
                "transients" => SliceSpec::Transients,
                "bar" => SliceSpec::Bar,
                "1/16" => SliceSpec::Quarters(0.25),
                "1/8" => SliceSpec::Quarters(0.5),
                "1/4" => SliceSpec::Quarters(1.0),
                _ => return Err("Type transients, 1/16, 1/8, 1/4 or bar.".into()),
            };
            EditCommand::Slice(parse_clip(clip)?, spec)
        }
        ("drums2midi", [clip]) => EditCommand::DrumsToMidi(parse_clip(clip)?),
        ("takes", [track]) => EditCommand::Takes(parse_track(track)?),
        ("comp", [track, lane, from, to]) => EditCommand::Comp(
            parse_track(track)?,
            index(lane)?,
            parse_bar_position(from)?,
            parse_bar_position(to)?,
        ),
        ("deltake", [track, lane]) => EditCommand::RemoveTake(parse_track(track)?, index(lane)?),
        ("countin", [bars]) => match parse_number::<u32>(bars)? {
            bars @ (0 | 1 | 2 | 4) => EditCommand::CountIn(bars),
            _ => return Err("The count-in is 0, 1, 2 or 4 bars.".into()),
        },
        ("punch", [which, state]) => {
            let on = parse_on_off(state)?;
            match *which {
                "in" => EditCommand::PunchIn(on),
                "out" => EditCommand::PunchOut(on),
                _ => return Err("Type `punch in on` or `punch out off`.".into()),
            }
        }
        ("extin", [track, channel, rest @ ..]) => {
            let first = index(channel)?;
            let stereo = match rest {
                [] | ["stereo"] => true,
                ["mono"] => false,
                _ => return Err(wrong()),
            };
            EditCommand::ExternalInput(
                parse_track(track)?,
                ExternalInput {
                    first: u16::try_from(first).map_err(|_| "The channel is too high.")?,
                    stereo,
                },
            )
        }
        _ => return Err(wrong()),
    })
}

pub(crate) fn run_edit(controller: &mut Controller, edit: EditCommand) -> Result<(), String> {
    let signature = controller.settings().time_signature;
    let quarter = f64::from(sounder_core::time::TICKS_PER_QUARTER);
    match edit {
        EditCommand::WarpMode(id, mode) => controller.set_warp_mode(id, mode),
        EditCommand::Markers(id) => {
            let (_, clip) = controller
                .project()
                .clip(id)
                .ok_or_else(|| format!("Clip {id} is gone. Select another clip."))?;
            let sounder_model::TimelineContent::Audio(audio) = &clip.content else {
                return Err("Warp markers are for audio clips only.".into());
            };
            let rate = f64::from(audio.clip.sample_rate);
            match (audio.warp, audio.markers.is_empty()) {
                (None, _) => say!("Warp is off. Mode {}.", audio.warp_mode.name()),
                (Some(bpm), true) => {
                    say!("Warp {bpm} BPM, {}, no markers.", audio.warp_mode.name())
                }
                (Some(bpm), false) => {
                    say!("Warp {bpm} BPM, {}:", audio.warp_mode.name());
                    for (n, marker) in audio.markers.iter().enumerate() {
                        say!(
                            "  {}: {:.3} s at beat {:.3}",
                            n + 1,
                            marker.frame as f64 / rate,
                            marker.tick / quarter
                        );
                    }
                }
            }
            Ok(())
        }
        EditCommand::AddMarker(id, seconds) => {
            let rate = controller
                .project()
                .clip(id)
                .and_then(|(_, c)| match &c.content {
                    sounder_model::TimelineContent::Audio(a) => Some(a.clip.sample_rate),
                    sounder_model::TimelineContent::Midi(_) => None,
                })
                .ok_or("Warp markers are for audio clips only.")?;
            let frame = (seconds.max(0.0) * f64::from(rate)).round() as u64;
            controller
                .add_warp_marker(id, frame)
                .map(|index| say!("Marker {}.", index + 1))
        }
        EditCommand::MoveMarker(id, index, beats) => {
            controller.move_warp_marker(id, index, beats * quarter)
        }
        EditCommand::RemoveMarker(id, index) => controller.remove_warp_marker(id, index),
        EditCommand::DetectTempo(id) => controller
            .detect_tempo(id)
            .map(|bpm| say!("Tempo {bpm} BPM. Warp is on.")),
        EditCommand::Transients(id) => {
            let rate = controller
                .project()
                .clip(id)
                .and_then(|(_, c)| match &c.content {
                    sounder_model::TimelineContent::Audio(a) => Some(f64::from(a.clip.sample_rate)),
                    sounder_model::TimelineContent::Midi(_) => None,
                })
                .ok_or("Transients are for audio clips only.")?;
            let found = controller.clip_transients(id);
            let times: Vec<String> = found
                .iter()
                .map(|&f| format!("{:.3}", f as f64 / rate))
                .collect();
            say!("{} transients (s): {}", found.len(), times.join(" "));
            Ok(())
        }
        EditCommand::Gain(id, db) => controller.set_clip_gain(id, db),
        EditCommand::Transpose(id, st) => controller.set_clip_transpose(id, st),
        EditCommand::Reverse(id, on) => controller.set_clip_reverse(id, on),
        EditCommand::Fades(id, fade_in, fade_out) => {
            controller.set_clip_fades(id, fade_in, fade_out)
        }
        EditCommand::SeamFade(id, ms) => controller.set_seam_fade(id, ms),
        EditCommand::Crossfade(id, beats) => controller.crossfade_next(id, beats * quarter),
        EditCommand::Consolidate(track, from, to) => {
            controller.consolidate(track, from.ticks(signature), to.ticks(signature))
        }
        EditCommand::Slice(id, spec) => {
            let mode = match spec {
                SliceSpec::Transients => SliceMode::Transients,
                SliceSpec::Quarters(q) => SliceMode::Grid(q * quarter),
                SliceSpec::Bar => SliceMode::Grid(f64::from(signature.ticks_per_bar())),
            };
            controller.slice_clip(id, mode).map(|_| ())
        }
        EditCommand::DrumsToMidi(id) => controller.drums_to_midi(id).map(|_| ()),
        EditCommand::Takes(track) => {
            let model = controller
                .project()
                .track(track)
                .ok_or_else(|| format!("Track {track} is gone. Select another track."))?;
            if model.takes.is_empty() {
                say!("Track {track} has no takes.");
            }
            let tempo = controller.settings().tempo;
            for (n, lane) in model.takes.iter().enumerate() {
                let clips: Vec<String> = lane
                    .clips
                    .iter()
                    .map(|c| format!("{} {:.0}-{:.0}", c.name, c.start(), c.end(tempo)))
                    .collect();
                say!("  {}: {} ({})", n + 1, lane.name, clips.join(", "));
            }
            Ok(())
        }
        EditCommand::Comp(track, lane, from, to) => {
            controller.comp_take(track, lane, from.ticks(signature), to.ticks(signature))
        }
        EditCommand::RemoveTake(track, lane) => controller.remove_take(track, lane),
        EditCommand::CountIn(bars) => {
            controller.set_count_in(bars);
            Ok(())
        }
        EditCommand::PunchIn(on) => {
            controller.set_punch(on, controller.punch().1);
            Ok(())
        }
        EditCommand::PunchOut(on) => {
            controller.set_punch(controller.punch().0, on);
            Ok(())
        }
        EditCommand::ExternalInput(track, input) => controller.set_external_input(track, input),
    }
}
