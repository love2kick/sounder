//! Drums: kits, steps, the note repeat and the pads.

use std::path::PathBuf;

use sounder_engine::{DeviceKind, TrackId};

use super::args::{
    joined_path, parse_chain, parse_clip_ref, parse_grid, parse_kind, parse_number, parse_on_off,
    parse_pad, parse_track,
};
use super::{Access, Line, Subject};
use crate::controller::{ClipRef, Controller, DeviceChoice};
use crate::views;

/// The help lines of this subject.
pub(super) const HELP: &str =
    "  kit <TRACK> <PATH>  Load a drum kit file into the drum machine of a track.
  savekit <TRACK> <PATH>  Save the drum machine of a track as a kit file.
  step <CLIP> <PAD> <STEP> [VELOCITY]  Set a step of a drum clip (velocity 0 clears it).
  steps <CLIP>        Show the steps of a clip on a drum track.
  noterepeat <TRACK> <GRID|off>  Repeat the held live notes of a track at each
                      step of the grid (1/32 to 1/2) while the transport plays.
";

/// The help lines of the pads.
pub(super) const HELP_PADS: &str =
    "  padfx <TRACK> <PAD> <KIND>  Add a device to the chain of a drum pad (from 1).
  padmute <TRACK> <PAD> on|off   Mute or unmute a drum pad (1 to 16). `mixer` shows the pads.
  padsolo <TRACK> <PAD> on|off   Solo a drum pad: only the pads with a solo play.
  padclear <TRACK>    Turn off all mutes and solos of the drum pads of a track.
";

/// A command of the drum machine and the step view.
#[derive(Debug, Clone, PartialEq)]
pub enum DrumCommand {
    /// Load a drum kit file into the drum machine of a track.
    LoadKit(TrackId, PathBuf),
    /// Save the drum machine of a track as a kit file.
    SaveKit(TrackId, PathBuf),
    /// Set or clear a step of the step view (clip, pad index, step index, velocity or 0).
    Step(ClipRef, usize, usize, u8),
    /// Show the steps of a clip on a drum track.
    Steps(ClipRef),
    /// Turn the note repeat of a track on with a step in ticks, or off (`None`).
    NoteRepeat(TrackId, Option<f64>),
    /// Add a device to the chain of a drum pad (index from 0).
    PadFx(TrackId, usize, DeviceKind),
    /// Mute or unmute a drum pad (index from 0).
    PadMute(TrackId, usize, bool),
    /// Solo or unsolo a drum pad (index from 0).
    PadSolo(TrackId, usize, bool),
    /// Turn off all mutes and solos of the drum pads of a track.
    PadClear(TrackId),
}

impl Subject for DrumCommand {
    const WORDS: &'static [&'static str] = &[
        "padmute",
        "padsolo",
        "padclear",
        "padfx",
        "kit",
        "savekit",
        "step",
        "steps",
        "noterepeat",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("padmute", [track, pad, state]) => {
                Self::PadMute(parse_track(track)?, parse_pad(pad)?, parse_on_off(state)?)
            }
            ("padsolo", [track, pad, state]) => {
                Self::PadSolo(parse_track(track)?, parse_pad(pad)?, parse_on_off(state)?)
            }
            ("padclear", [track]) => Self::PadClear(parse_track(track)?),
            ("padfx", [track, pad, kind]) => {
                Self::PadFx(parse_track(track)?, parse_chain(pad)?, parse_kind(kind)?)
            }
            ("kit", [track, path @ ..]) if !path.is_empty() => {
                Self::LoadKit(parse_track(track)?, joined_path(path))
            }
            ("savekit", [track, path @ ..]) if !path.is_empty() => {
                Self::SaveKit(parse_track(track)?, joined_path(path))
            }
            ("step", [clip, pad, step, rest @ ..]) if rest.len() <= 1 => Self::Step(
                parse_clip_ref(clip)?,
                parse_pad(pad)?,
                parse_number::<usize>(step)?
                    .checked_sub(1)
                    .ok_or("Steps start at 1.")?,
                rest.first()
                    .map_or(Ok(100), |v| parse_number::<u8>(v))?
                    .min(127),
            ),
            ("steps", [clip]) => Self::Steps(parse_clip_ref(clip)?),
            ("noterepeat", [track, rate]) => Self::NoteRepeat(
                parse_track(track)?,
                match *rate {
                    "off" => None,
                    rate => Some(parse_grid(rate)?),
                },
            ),
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::LoadKit(track, path) => controller.load_kit(track, &path),
            Self::SaveKit(track, path) => controller.save_kit(track, &path),
            Self::Step(clip, pad, index, velocity) => {
                controller.set_step(clip, pad, index, velocity)
            }
            Self::Steps(clip) => views::print_steps(controller, clip),
            Self::NoteRepeat(track, rate) => controller.set_note_repeat(track, rate),
            Self::PadMute(track, pad, on) => controller.set_pad_mute(track, pad, on),
            Self::PadSolo(track, pad, on) => controller.set_pad_solo(track, pad, on),
            Self::PadClear(track) => controller.clear_pad_mutes(track),
            Self::PadFx(track, pad, kind) => add_pad_device(controller, track, pad, kind),
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::LoadKit(_, path) | Self::SaveKit(_, path) => Access::Paths(vec![path]),
            Self::Step(..)
            | Self::Steps(_)
            | Self::NoteRepeat(..)
            | Self::PadFx(..)
            | Self::PadMute(..)
            | Self::PadSolo(..)
            | Self::PadClear(_) => Access::Free,
        }
    }
}

/// Add a device to the chain of a drum pad.
fn add_pad_device(
    controller: &mut Controller,
    track: TrackId,
    pad: usize,
    kind: DeviceKind,
) -> Result<(), String> {
    controller
        .insert_chain_device(
            sounder_model::ChainRef::Pad(track, pad),
            None,
            &DeviceChoice::Builtin(kind),
        )
        .map(|id| {
            say!(
                "Device {id}: {} on pad {}.",
                controller.device_label(id),
                pad + 1
            )
        })
}
