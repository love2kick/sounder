//! Audio edits, takes and recording settings.

use sounder_core::time::TICKS_PER_QUARTER;
use sounder_engine::TrackId;
use sounder_model::{ClipId, ExternalInput, WarpMode};

use super::args::{
    BarPosition, parse_bar_position, parse_clip, parse_index, parse_number, parse_on_off,
    parse_track,
};
use super::{Access, Line, Subject};
use crate::audio_edit::SliceMode;
use crate::controller::Controller;

/// The help lines of this subject.
pub(super) const HELP: &str =
    "  warpmode <CLIP> <MODE>   Set the warp mode: beats, tones, texture, repitch or complex.
  markers <CLIP>      Show the warp markers of a clip.
  marker <CLIP> add <SECONDS>      Add a warp marker at a time in the audio file.
  marker <CLIP> move <N> <BEATS>   Put warp marker N at a beat from the file start.
  marker <CLIP> del <N>            Remove warp marker N.
  detecttempo <CLIP>  Find the tempo of an audio clip and turn warp on with it.
  transients <CLIP>   Show the transients of an audio clip.
  clipgain <CLIP> <DB>     Set the gain of an audio clip.
  transpose <CLIP> <ST>    Transpose an audio clip by semitones (-48 to 48).
  reverse <CLIP> on|off    Play an audio clip backwards.
  fades <CLIP> <IN_MS> <OUT_MS>   Set the fades at the clip start and end.
  seamfade <CLIP> <MS>     Set the crossfade at the loop seam of a looped clip.
  clipxfade <CLIP> <BEATS> Crossfade a clip into the next clip on its track.
  consolidate <TRACK> <FROM> <TO>  Join the clips in a range into one clip.
  slice <CLIP> transients|1/16|1/8|1/4|bar   Cut a clip into slices on a new drum track.
  drums2midi <CLIP>   Put the drum hits of a clip as notes on a new drum track.
  takes <TRACK>       Show the take lanes of a track.
  comp <TRACK> <LANE> <FROM> <TO>  Copy a range of a take lane to the timeline.
  deltake <TRACK> <LANE>           Remove a take lane.
  countin <BARS>      Set the count-in before a recording from stop: 0, 1, 2 or 4 bars.
  punch in|out on|off Keep only the audio after the loop start (in) or before the loop end (out).
  extin <TRACK> <CH> [mono|stereo]  Set the input channel of an audio track for recordings.
";

/// An audio edit, a take or a recording setting.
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

impl Subject for EditCommand {
    const WORDS: &'static [&'static str] = &[
        "warpmode",
        "markers",
        "marker",
        "detecttempo",
        "transients",
        "clipgain",
        "transpose",
        "reverse",
        "fades",
        "seamfade",
        "clipxfade",
        "consolidate",
        "slice",
        "drums2midi",
        "takes",
        "comp",
        "deltake",
        "countin",
        "punch",
        "extin",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("warpmode", [clip, mode]) => {
                let mode = WarpMode::ALL
                    .into_iter()
                    .find(|m| m.name().replace('-', "").eq_ignore_ascii_case(mode))
                    .ok_or("Type beats, tones, texture, repitch or complex.")?;
                Self::WarpMode(parse_clip(clip)?, mode)
            }
            ("markers", [clip]) => Self::Markers(parse_clip(clip)?),
            ("marker", [clip, "add", seconds]) => {
                Self::AddMarker(parse_clip(clip)?, parse_number(seconds)?)
            }
            ("marker", [clip, "move", n, beats]) => {
                Self::MoveMarker(parse_clip(clip)?, parse_index(n)?, parse_number(beats)?)
            }
            ("marker", [clip, "del", n]) => Self::RemoveMarker(parse_clip(clip)?, parse_index(n)?),
            ("detecttempo", [clip]) => Self::DetectTempo(parse_clip(clip)?),
            ("transients", [clip]) => Self::Transients(parse_clip(clip)?),
            ("clipgain", [clip, db]) => {
                Self::Gain(parse_clip(clip)?, parse_number(db.trim_end_matches("db"))?)
            }
            ("transpose", [clip, st]) => Self::Transpose(parse_clip(clip)?, parse_number(st)?),
            ("reverse", [clip, state]) => Self::Reverse(parse_clip(clip)?, parse_on_off(state)?),
            ("fades", [clip, fade_in, fade_out]) => Self::Fades(
                parse_clip(clip)?,
                parse_number(fade_in)?,
                parse_number(fade_out)?,
            ),
            ("seamfade", [clip, ms]) => Self::SeamFade(parse_clip(clip)?, parse_number(ms)?),
            ("clipxfade", [clip, beats]) => {
                Self::Crossfade(parse_clip(clip)?, parse_number(beats)?)
            }
            ("consolidate", [track, from, to]) => Self::Consolidate(
                parse_track(track)?,
                parse_bar_position(from)?,
                parse_bar_position(to)?,
            ),
            ("slice", [clip, grid]) => {
                let spec = parse_slice(grid)?;
                Self::Slice(parse_clip(clip)?, spec)
            }
            ("drums2midi", [clip]) => Self::DrumsToMidi(parse_clip(clip)?),
            ("takes", [track]) => Self::Takes(parse_track(track)?),
            ("comp", [track, lane, from, to]) => Self::Comp(
                parse_track(track)?,
                parse_index(lane)?,
                parse_bar_position(from)?,
                parse_bar_position(to)?,
            ),
            ("deltake", [track, lane]) => Self::RemoveTake(parse_track(track)?, parse_index(lane)?),
            ("countin", [bars]) => match parse_number::<u32>(bars)? {
                bars @ (0 | 1 | 2 | 4) => Self::CountIn(bars),
                _ => return Err("The count-in is 0, 1, 2 or 4 bars.".into()),
            },
            ("punch", [which, state]) => {
                let on = parse_on_off(state)?;
                match *which {
                    "in" => Self::PunchIn(on),
                    "out" => Self::PunchOut(on),
                    _ => return Err("Type `punch in on` or `punch out off`.".into()),
                }
            }
            ("extin", [track, channel, rest @ ..]) => return parse_input(track, channel, rest),
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        let signature = controller.settings().time_signature;
        let quarter = f64::from(TICKS_PER_QUARTER);
        match self {
            Self::WarpMode(id, mode) => controller.set_warp_mode(id, mode),
            Self::Markers(id) => show_markers(controller, id),
            Self::AddMarker(id, seconds) => add_marker(controller, id, seconds),
            Self::MoveMarker(id, index, beats) => {
                controller.move_warp_marker(id, index, beats * quarter)
            }
            Self::RemoveMarker(id, index) => controller.remove_warp_marker(id, index),
            Self::DetectTempo(id) => controller
                .detect_tempo(id)
                .map(|bpm| say!("Tempo {bpm} BPM. Warp is on.")),
            Self::Transients(id) => show_transients(controller, id),
            Self::Gain(id, db) => controller.set_clip_gain(id, db),
            Self::Transpose(id, st) => controller.set_clip_transpose(id, st),
            Self::Reverse(id, on) => controller.set_clip_reverse(id, on),
            Self::Fades(id, fade_in, fade_out) => controller.set_clip_fades(id, fade_in, fade_out),
            Self::SeamFade(id, ms) => controller.set_seam_fade(id, ms),
            Self::Crossfade(id, beats) => controller.crossfade_next(id, beats * quarter),
            Self::Consolidate(track, from, to) => {
                controller.consolidate(track, from.ticks(signature), to.ticks(signature))
            }
            Self::Slice(id, spec) => slice(controller, id, spec),
            Self::DrumsToMidi(id) => controller.drums_to_midi(id).map(|_| ()),
            Self::Takes(track) => show_takes(controller, track),
            Self::Comp(track, lane, from, to) => {
                controller.comp_take(track, lane, from.ticks(signature), to.ticks(signature))
            }
            Self::RemoveTake(track, lane) => controller.remove_take(track, lane),
            Self::CountIn(bars) => {
                controller.set_count_in(bars);
                Ok(())
            }
            Self::PunchIn(on) => {
                controller.set_punch(on, controller.punch().1);
                Ok(())
            }
            Self::PunchOut(on) => {
                controller.set_punch(controller.punch().0, on);
                Ok(())
            }
            Self::ExternalInput(track, input) => controller.set_external_input(track, input),
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::WarpMode(..)
            | Self::Markers(_)
            | Self::AddMarker(..)
            | Self::MoveMarker(..)
            | Self::RemoveMarker(..)
            | Self::DetectTempo(_)
            | Self::Transients(_)
            | Self::Gain(..)
            | Self::Transpose(..)
            | Self::Reverse(..)
            | Self::Fades(..)
            | Self::SeamFade(..)
            | Self::Crossfade(..)
            | Self::Consolidate(..)
            | Self::Slice(..)
            | Self::DrumsToMidi(_)
            | Self::Takes(_)
            | Self::Comp(..)
            | Self::RemoveTake(..)
            | Self::CountIn(_)
            | Self::PunchIn(_)
            | Self::PunchOut(_)
            | Self::ExternalInput(..) => Access::Free,
        }
    }
}

/// Show the warp mode, the tempo and the warp markers of a clip.
fn show_markers(controller: &Controller, id: ClipId) -> Result<(), String> {
    let quarter = f64::from(TICKS_PER_QUARTER);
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

/// Add a warp marker at a time in the audio file.
fn add_marker(controller: &mut Controller, id: ClipId, seconds: f64) -> Result<(), String> {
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

/// Show the transients of an audio clip.
fn show_transients(controller: &Controller, id: ClipId) -> Result<(), String> {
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

/// Cut a clip into slices on a new drum track.
fn slice(controller: &mut Controller, id: ClipId, spec: SliceSpec) -> Result<(), String> {
    let quarter = f64::from(TICKS_PER_QUARTER);
    let signature = controller.settings().time_signature;
    let mode = match spec {
        SliceSpec::Transients => SliceMode::Transients,
        SliceSpec::Quarters(q) => SliceMode::Grid(q * quarter),
        SliceSpec::Bar => SliceMode::Grid(f64::from(signature.ticks_per_bar())),
    };
    controller.slice_clip(id, mode).map(|_| ())
}

/// Show the take lanes of a track.
fn show_takes(controller: &Controller, track: TrackId) -> Result<(), String> {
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

/// The slice grid of the console: transients or a note value in quarter notes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SliceSpec {
    Transients,
    Quarters(f64),
    Bar,
}

/// Read the grid of `slice`.
fn parse_slice(grid: &str) -> Result<SliceSpec, String> {
    Ok(match grid {
        "transients" => SliceSpec::Transients,
        "bar" => SliceSpec::Bar,
        "1/16" => SliceSpec::Quarters(0.25),
        "1/8" => SliceSpec::Quarters(0.5),
        "1/4" => SliceSpec::Quarters(1.0),
        _ => return Err("Type transients, 1/16, 1/8, 1/4 or bar.".into()),
    })
}

/// Read the words of `extin`: a track, a channel from 1 and `mono` or `stereo`.
fn parse_input(track: &str, channel: &str, rest: &[&str]) -> Result<Option<EditCommand>, String> {
    let first = parse_index(channel)?;
    let stereo = match rest {
        [] | ["stereo"] => true,
        ["mono"] => false,
        _ => return Ok(None),
    };
    let track = parse_track(track)?;
    let first = u16::try_from(first).map_err(|_| "The channel is too high.")?;
    let input = ExternalInput { first, stereo };
    Ok(Some(EditCommand::ExternalInput(track, input)))
}
