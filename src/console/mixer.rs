//! The mixer: levels, pans, mutes, return tracks and sends.

use sounder_engine::{ChannelParam, ChannelTarget, ReturnId, TrackId};

use super::args::{
    parse_gain, parse_number, parse_on_off, parse_return, parse_target, parse_track,
};
use super::{Access, Line, Subject};
use crate::controller::Controller;
use crate::views;

/// The help lines of this subject.
pub(super) const HELP: &str = "\
Mixer (CHANNEL is a track number, a return track such as `r1`, or `master`):
  mixer               Show the mixer: volume, pan, mute, solo and sends.
  meters              Show the peak and RMS levels of all channels.
  gain <CHANNEL> <GAIN>    Set the volume (0 to 4), or in dB, for example `gain 2 -6db`.
  pan <CHANNEL> <PAN>      Set the pan: -1 is left, 0 is center, 1 is right.
  mute <CHANNEL> on|off    Mute or unmute a channel.
  solo <CHANNEL> on|off    Solo a track or a return track.
  addreturn [NAME]         Add a return track.
  removereturn <RETURN>    Remove a return track, for example `removereturn r1`.
  send <TRACK> <RETURN> <GAIN> [pre|post]  Set a send level. The default is post-fader.
";

/// A command of the mixer.
#[derive(Debug, Clone, PartialEq)]
pub enum MixerCommand {
    /// Show the mixer.
    Mixer,
    /// Show the meters.
    Meters,
    /// Set the volume of a mixer channel as a linear gain.
    Gain(ChannelTarget, f32),
    /// Set the pan of a mixer channel: -1 to 1.
    Pan(ChannelTarget, f32),
    /// Mute or unmute a mixer channel.
    Mute(ChannelTarget, bool),
    /// Solo or unsolo a mixer channel.
    Solo(ChannelTarget, bool),
    /// Add a return track with a name. An empty name gives a default name.
    AddReturn(String),
    /// Remove a return track.
    RemoveReturn(ReturnId),
    /// Set a send from a track to a return track.
    Send {
        /// The track.
        track: TrackId,
        /// The return track.
        target: ReturnId,
        /// The send level as a linear gain.
        level: f32,
        /// Tells if the send is pre-fader.
        pre_fader: bool,
    },
}

impl Subject for MixerCommand {
    const WORDS: &'static [&'static str] = &[
        "gain",
        "pan",
        "mute",
        "solo",
        "addreturn",
        "removereturn",
        "send",
        "mixer",
        "meters",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("gain", [target, gain]) => Self::Gain(
                parse_target(target)?,
                parse_gain(gain, MAX_CHANNEL_GAIN_DB)?,
            ),
            ("pan", [target, pan]) => Self::Pan(parse_target(target)?, parse_pan(pan)?),
            ("mute", [target, state]) => Self::Mute(parse_target(target)?, parse_on_off(state)?),
            ("solo", [target, state]) => Self::Solo(parse_target(target)?, parse_on_off(state)?),
            ("addreturn", name) => Self::AddReturn(name.join(" ")),
            ("removereturn", [target]) => Self::RemoveReturn(parse_return(target)?),
            ("send", [track, target, level]) => Self::Send {
                track: parse_track(track)?,
                target: parse_return(target)?,
                level: parse_gain(level, MAX_CHANNEL_GAIN_DB)?,
                pre_fader: false,
            },
            ("send", [track, target, level, mode]) => Self::Send {
                track: parse_track(track)?,
                target: parse_return(target)?,
                level: parse_gain(level, MAX_CHANNEL_GAIN_DB)?,
                pre_fader: parse_pre_post(mode)?,
            },
            ("mixer", []) => Self::Mixer,
            ("meters", []) => Self::Meters,
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Gain(target, gain) => controller.set_channel(target, ChannelParam::Volume(gain)),
            Self::Pan(target, pan) => controller.set_channel(target, ChannelParam::Pan(pan)),
            Self::Mute(target, mute) => controller.set_channel(target, ChannelParam::Mute(mute)),
            Self::Solo(target, solo) => controller.set_channel(target, ChannelParam::Solo(solo)),
            Self::AddReturn(name) => add_return(controller, name),
            Self::RemoveReturn(id) => controller.remove_return(id),
            Self::Send {
                track,
                target,
                level,
                pre_fader,
            } => controller.set_send(track, target, level, pre_fader),
            Self::Mixer => {
                views::print_mixer(controller.project());
                Ok(())
            }
            Self::Meters => {
                controller.tick();
                views::print_meters(controller.project(), controller.meters());
                controller.clear_meter_hold();
                Ok(())
            }
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::Mixer
            | Self::Meters
            | Self::Gain(..)
            | Self::Pan(..)
            | Self::Mute(..)
            | Self::Solo(..)
            | Self::AddReturn(_)
            | Self::RemoveReturn(_)
            | Self::Send { .. } => Access::Free,
        }
    }
}

/// Add a return track.
fn add_return(controller: &mut Controller, name: String) -> Result<(), String> {
    let id = controller.add_return(&name);
    let name = controller
        .project()
        .return_track(id)
        .map(|r| r.name.clone())
        .unwrap_or_default();
    say!("Return track {id}: {name}.");
    Ok(())
}

/// The highest channel or send gain in dB.
const MAX_CHANNEL_GAIN_DB: f32 = 12.0;

fn parse_pan(value: &str) -> Result<f32, String> {
    let pan: f32 = parse_number(value)?;
    if !(-1.0..=1.0).contains(&pan) {
        return Err("The pan must be -1 (left) to 1 (right).".into());
    }
    Ok(pan)
}

fn parse_pre_post(value: &str) -> Result<bool, String> {
    match value {
        "pre" => Ok(true),
        "post" => Ok(false),
        _ => Err(format!("Type `pre` or `post`, not `{value}`.")),
    }
}
