//! Routing: groups, outputs, inputs, side-chains and the renders of tracks.

use sounder_engine::{DeviceId, TrackId};

use super::args::{parse_device, parse_number, parse_on_off, parse_track};
use super::{Access, Line, Subject};
use crate::controller::Controller;
use crate::project_io::ExportRange;

/// The help lines of this subject.
pub(super) const HELP: &str = "\
Routing (TAP is pre, post or mixer):
  grouptracks <TRACK>...   Put tracks into a new group track.
  ungroup <GROUP>     Remove a group track. Its tracks go to the output of the group.
  fold <GROUP> on|off Hide or show the tracks of a group in the views.
  output <TRACK> master|<TRACK>    Send the output of a track to the master or a track.
  input <TRACK> off|<TRACK> [TAP]  Take the signal of another track as audio input.
  input <TRACK> master  Record the master output on an armed audio track (resampling).
  sidechain <DEVICE> off|<TRACK> [TAP]  Set the side-chain input of a dynamics device or a vocoder.
  trackdelay <TRACK> <MS>  Play a track later (positive) or earlier (negative).
  xfade <TRACK> a|b|off    Assign a track to a side of the crossfader.
  crossfader <-1..1>  Move the crossfader: -1 is side A, 1 is side B.
  movetrack <TRACK> <POSITION>  Move a track to a position (1 is the first).
  bounce|freeze|flatten <TRACK>  Render the arrangement of a track into audio.
  bouncerange <TRACK,TRACK,…> <BARS> [inplace] [notail]  Render the bars (for example 5-8)
                      of tracks into audio on a muted track below. With `inplace`, the audio
                      takes the place of the clips.
  unfreeze <TRACK>    Put the original track back in place of a frozen track.
  routing             Show the routing of all tracks.
";

/// A command of the routing.
#[derive(Debug, Clone, PartialEq)]
pub enum RoutingCommand {
    /// Put tracks into a new group track.
    GroupTracks(Vec<TrackId>),
    /// Remove a group track.
    Ungroup(TrackId),
    /// Fold or unfold a group track.
    Fold(TrackId, bool),
    /// Send the output of a track to the master (`None`) or a track.
    Output(TrackId, Option<TrackId>),
    /// Set or remove the audio input of a track.
    Input(TrackId, Option<sounder_model::AudioInput>),
    /// Take the master output as the audio input of a track (resampling), or stop it.
    Resample(TrackId, bool),
    /// Set or remove the side-chain input of a device.
    Sidechain(DeviceId, Option<sounder_model::Sidechain>),
    /// Set the track delay in milliseconds.
    TrackDelay(TrackId, f32),
    /// Assign a track to a side of the crossfader.
    Crossfade(TrackId, sounder_model::Crossfade),
    /// Move the crossfader.
    Crossfader(f32),
    /// Move a track to a position (0 is the first).
    MoveTrack(TrackId, usize),
    /// Render a track into audio.
    Render(TrackId, crate::controller::RenderMode),
    /// Render a range of tracks into audio: the tracks, the range, "in place"
    /// and the tail.
    BounceRange(Vec<TrackId>, ExportRange, bool, bool),
    /// Put the original track back in place of a frozen track.
    Unfreeze(TrackId),
    /// Show the routing of all tracks.
    Routing,
}

impl Subject for RoutingCommand {
    const WORDS: &'static [&'static str] = &[
        "grouptracks",
        "ungroup",
        "fold",
        "output",
        "input",
        "sidechain",
        "trackdelay",
        "xfade",
        "crossfader",
        "movetrack",
        "bounce",
        "freeze",
        "flatten",
        "bouncerange",
        "unfreeze",
        "routing",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("grouptracks", tracks) if !tracks.is_empty() => Self::GroupTracks(
                tracks
                    .iter()
                    .map(|t| parse_track(t))
                    .collect::<Result<_, _>>()?,
            ),
            ("ungroup", [group]) => Self::Ungroup(parse_track(group)?),
            ("fold", [group, on]) => Self::Fold(parse_track(group)?, parse_on_off(on)?),
            ("output", [track, target]) => Self::Output(
                parse_track(track)?,
                match *target {
                    "master" => None,
                    target => Some(parse_track(target)?),
                },
            ),
            ("input", [track, "off"]) => Self::Input(parse_track(track)?, None),
            ("input", [track, "master"]) => Self::Resample(parse_track(track)?, true),
            ("input", [track, source, tap @ ..]) if tap.len() <= 1 => Self::Input(
                parse_track(track)?,
                Some(sounder_model::AudioInput {
                    track: parse_track(source)?,
                    tap: parse_tap(tap.first().copied())?,
                }),
            ),
            ("sidechain", [device, "off"]) => Self::Sidechain(parse_device(device)?, None),
            ("sidechain", [device, source, tap @ ..]) if tap.len() <= 1 => Self::Sidechain(
                parse_device(device)?,
                Some(sounder_model::Sidechain {
                    track: parse_track(source)?,
                    tap: parse_tap(tap.first().copied())?,
                }),
            ),
            ("trackdelay", [track, ms]) => Self::TrackDelay(parse_track(track)?, parse_number(ms)?),
            ("xfade", [track, side]) => Self::Crossfade(
                parse_track(track)?,
                match *side {
                    "a" | "A" => sounder_model::Crossfade::A,
                    "b" | "B" => sounder_model::Crossfade::B,
                    "off" => sounder_model::Crossfade::None,
                    other => return Err(format!("Use a, b or off, not \"{other}\".")),
                },
            ),
            ("crossfader", [position]) => Self::Crossfader(parse_number(position)?),
            ("movetrack", [track, position]) => {
                let position: usize = parse_number(position)?;
                Self::MoveTrack(parse_track(track)?, position.saturating_sub(1))
            }
            ("bounce", [track]) => {
                Self::Render(parse_track(track)?, crate::controller::RenderMode::Bounce)
            }
            ("freeze", [track]) => {
                Self::Render(parse_track(track)?, crate::controller::RenderMode::Freeze)
            }
            ("flatten", [track]) => {
                Self::Render(parse_track(track)?, crate::controller::RenderMode::Flatten)
            }
            ("bouncerange", [tracks, range, options @ ..]) => parse_range(tracks, range, options)?,
            ("unfreeze", [track]) => Self::Unfreeze(parse_track(track)?),
            ("routing", []) => Self::Routing,
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::GroupTracks(tracks) => controller
                .group_tracks(&tracks)
                .map(|id| say!("Track {id}: a group track.")),
            Self::Ungroup(group) => controller.ungroup(group),
            Self::Fold(group, folded) => controller.set_folded(group, folded),
            Self::Output(track, output) => controller.set_track_output(track, output),
            Self::Input(track, None) => controller
                .set_audio_input(track, None)
                .and_then(|()| controller.set_resample(track, false)),
            Self::Input(track, input) => controller.set_audio_input(track, input),
            Self::Resample(track, on) => controller.set_resample(track, on),
            Self::Sidechain(device, sidechain) => controller.set_sidechain(device, sidechain),
            Self::TrackDelay(track, ms) => controller.set_track_delay(track, ms),
            Self::Crossfade(track, side) => controller.set_crossfade(track, side),
            Self::Crossfader(position) => {
                controller.set_crossfader(position);
                Ok(())
            }
            Self::MoveTrack(track, position) => controller.move_track(track, position),
            Self::Render(track, mode) => controller.render_track(track, mode),
            Self::BounceRange(tracks, range, in_place, tail) => controller
                .bounce_export_range(&tracks, range, in_place, tail)
                .map(|_| ()),
            Self::Unfreeze(track) => controller.unfreeze(track),
            Self::Routing => {
                print_routing(controller);
                Ok(())
            }
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::GroupTracks(_)
            | Self::Ungroup(_)
            | Self::Fold(..)
            | Self::Output(..)
            | Self::Input(..)
            | Self::Resample(..)
            | Self::Sidechain(..)
            | Self::TrackDelay(..)
            | Self::Crossfade(..)
            | Self::Crossfader(_)
            | Self::MoveTrack(..)
            | Self::Render(..)
            | Self::BounceRange(..)
            | Self::Unfreeze(_)
            | Self::Routing => Access::Free,
        }
    }
}

/// Read the words of `bouncerange`: the tracks, the bars, `inplace` and `notail`.
fn parse_range(tracks: &str, range: &str, options: &[&str]) -> Result<RoutingCommand, String> {
    if let Some(wrong) = options.iter().find(|o| !["inplace", "notail"].contains(o)) {
        return Err(format!(
            "`{wrong}` is not an option. Use `inplace` or `notail`."
        ));
    }
    Ok(RoutingCommand::BounceRange(
        tracks
            .split(',')
            .map(parse_track)
            .collect::<Result<_, _>>()?,
        ExportRange::parse(range).ok_or("The bars are, for example, `5-8`.")?,
        options.contains(&"inplace"),
        !options.contains(&"notail"),
    ))
}

/// Read a tap name (see [`sounder_model::Tap::parse`]). No name gives "Post mixer".
fn parse_tap(value: Option<&str>) -> Result<sounder_model::Tap, String> {
    value.map_or(Ok(sounder_model::Tap::PostMixer), |text| {
        sounder_model::Tap::parse(text)
            .ok_or_else(|| format!("Use pre, post or mixer, not \"{text}\"."))
    })
}

/// Print the routing of each track: group, output, input, delay, crossfader
/// side and the side-chains of its devices.
fn print_routing(controller: &Controller) {
    let project = controller.project();
    for track in project.tracks() {
        let routing = &track.routing;
        let output = routing
            .output
            .and_then(|id| project.track(id))
            .map_or_else(|| "master".to_owned(), |t| format!("{} {}", t.id, t.name));
        let mut line = format!(
            "{}{} {}{} -> {output}",
            "  ".repeat(project.group_depth(track.id)),
            track.id,
            track.name,
            if routing.group { " [group]" } else { "" },
        );
        if let Some(input) = routing.audio_input {
            line.push_str(&format!(", input {} ({})", input.track, input.tap.label()));
        }
        if routing.delay_ms != 0.0 {
            line.push_str(&format!(", delay {:+.1} ms", routing.delay_ms));
        }
        if routing.crossfade != sounder_model::Crossfade::None {
            line.push_str(&format!(", crossfader {}", routing.crossfade.label()));
        }
        for device in track.devices.iter().filter(|d| d.sidechain.is_some()) {
            if let Some(side) = device.sidechain {
                line.push_str(&format!(
                    ", {} {} side-chain from {} ({})",
                    device.id,
                    device.name(),
                    side.track,
                    side.tap.label()
                ));
            }
        }
        say!("{line}");
    }
    say!("Crossfader: {:+.2}", controller.crossfader());
}
