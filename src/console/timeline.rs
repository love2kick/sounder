//! The clips of the timeline: move, trim, split, copy, loop and warp.

use std::path::PathBuf;

use sounder_engine::TrackId;
use sounder_model::ClipId;

use super::args::{
    BarPosition, next_word, parse_bar_position, parse_clip, parse_loop_bars, parse_tempo,
    parse_track, unquoted_path,
};
use super::{Access, Line, Subject};
use crate::controller::Controller;
use crate::views;

/// The help lines of this subject.
pub(super) const HELP: &str = "\
Timeline (CLIP is a clip ID like c3. POS is BAR, BAR.BEAT or BAR.BEAT.TICK, like 5 or 5.3):
  clips               Show the timeline clips of all tracks.
  addclip <TRACK> <POS> <PATH>  Load an audio file into a new clip on a track.
  move <CLIP> <POS> [TRACK]     Move a clip, also to another track.
  trim <CLIP> start|end <POS>   Move the start or the end of a clip.
  split <CLIP> <POS>  Split a clip in two.
  dup <CLIP>          Put a copy of a clip directly after it.
  copy <CLIP>         Copy a clip.
  paste <TRACK> <POS> Put the copied clip on a track.
  delete <CLIP>       Remove a clip from the timeline.
  cliploop <CLIP> <BARS>   Repeat the clip content for a number of bars.
  cliploop <CLIP> off      Play the clip content one time.
  warp <CLIP> <BPM>   Make an audio clip follow the tempo. BPM is the original tempo of the file.
  warp <CLIP> off     Play an audio clip at its original speed.
";

/// A command of the timeline clips.
#[derive(Debug, Clone, PartialEq)]
pub enum TimelineCommand {
    /// Show the timeline clips.
    Clips,
    /// Load an audio file into a new clip on a track.
    AddClip(TrackId, BarPosition, PathBuf),
    /// Move a clip, and to another track if `Some`.
    Move(ClipId, BarPosition, Option<TrackId>),
    /// Move the start (`true`) or the end (`false`) of a clip.
    Trim(ClipId, bool, BarPosition),
    /// Split a clip.
    Split(ClipId, BarPosition),
    /// Put a copy of a clip directly after it.
    Duplicate(ClipId),
    /// Copy a clip.
    Copy(ClipId),
    /// Put the copied clip on a track.
    Paste(TrackId, BarPosition),
    /// Remove a clip from the timeline.
    Delete(ClipId),
    /// Repeat the clip content for a number of bars, or play it one time (`None`).
    ClipLoop(ClipId, Option<u64>),
    /// Turn warp on with the original tempo in BPM, or off (`None`).
    Warp(ClipId, Option<f64>),
}

impl Subject for TimelineCommand {
    const WORDS: &'static [&'static str] = &[
        "clips", "move", "trim", "split", "dup", "copy", "paste", "delete", "del", "warp",
        "cliploop", "addclip",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        if line.name == "addclip" {
            return parse_add_clip(line).map(Some);
        }
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("clips", []) => Self::Clips,
            ("move", [clip, position]) => {
                Self::Move(parse_clip(clip)?, parse_bar_position(position)?, None)
            }
            ("move", [clip, position, track]) => Self::Move(
                parse_clip(clip)?,
                parse_bar_position(position)?,
                Some(parse_track(track)?),
            ),
            ("trim", [clip, edge, position]) => {
                let start = match *edge {
                    "start" => true,
                    "end" => false,
                    _ => return Err(format!("Type `start` or `end`, not `{edge}`.")),
                };
                Self::Trim(parse_clip(clip)?, start, parse_bar_position(position)?)
            }
            ("split", [clip, position]) => {
                Self::Split(parse_clip(clip)?, parse_bar_position(position)?)
            }
            ("dup", [clip]) => Self::Duplicate(parse_clip(clip)?),
            ("copy", [clip]) => Self::Copy(parse_clip(clip)?),
            ("paste", [track, position]) => {
                Self::Paste(parse_track(track)?, parse_bar_position(position)?)
            }
            ("delete" | "del", [clip]) => Self::Delete(parse_clip(clip)?),
            ("warp", [clip, "off"]) => Self::Warp(parse_clip(clip)?, None),
            ("warp", [clip, bpm]) => Self::Warp(parse_clip(clip)?, Some(parse_tempo(bpm)?)),
            ("cliploop", [clip, "off"]) => Self::ClipLoop(parse_clip(clip)?, None),
            ("cliploop", [track, bars]) => {
                Self::ClipLoop(parse_clip(track)?, Some(parse_loop_bars(bars)?))
            }
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Clips => {
                views::print_clips(controller.project(), controller.settings());
                Ok(())
            }
            Self::AddClip(track, position, path) => {
                let start = position.ticks(controller.settings().time_signature);
                let text = format!("Loading {} ...", path.display());
                controller
                    .add_clip_from_file(track, path, start)
                    .map(|()| say!("{text}"))
            }
            Self::Move(id, position, track) => {
                let start = position.ticks(controller.settings().time_signature);
                controller.move_clip(id, start, track)
            }
            Self::Trim(id, start, position) => {
                let at = position.ticks(controller.settings().time_signature);
                if start {
                    controller.trim_clip_start(id, at)
                } else {
                    controller.trim_clip_end(id, at)
                }
            }
            Self::Split(id, position) => {
                let at = position.ticks(controller.settings().time_signature);
                controller
                    .split_clip(id, at)
                    .map(|right| say!("New clip {right}."))
            }
            Self::Duplicate(id) => controller
                .duplicate_clip(id)
                .map(|copy| say!("New clip {copy}.")),
            Self::Copy(id) => controller.copy_clip(id),
            Self::Paste(track, position) => paste(controller, track, position),
            Self::Delete(id) => controller.delete_clip(id),
            Self::ClipLoop(id, bars) => {
                let ticks_per_bar = f64::from(controller.settings().time_signature.ticks_per_bar());
                controller.set_clip_loop(id, bars.map(|bars| bars as f64 * ticks_per_bar))
            }
            Self::Warp(id, bpm) => controller.set_warp(id, bpm),
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::AddClip(_, _, path) => Access::Paths(vec![path]),
            Self::Clips
            | Self::Move(..)
            | Self::Trim(..)
            | Self::Split(..)
            | Self::Duplicate(_)
            | Self::Copy(_)
            | Self::Paste(..)
            | Self::Delete(_)
            | Self::ClipLoop(..)
            | Self::Warp(..) => Access::Free,
        }
    }
}

/// Put the copied clip on a track.
fn paste(controller: &mut Controller, track: TrackId, position: BarPosition) -> Result<(), String> {
    let at = position.ticks(controller.settings().time_signature);
    controller.paste_clip(track, at).map(|copies| {
        for copy in copies {
            say!("New clip {copy}.");
        }
    })
}

/// Read `addclip <TRACK> <POS> <PATH>`. A path can have spaces: it is the rest of the line.
fn parse_add_clip(line: &Line) -> Result<TimelineCommand, String> {
    let message = "Type `addclip <TRACK> <POS> <PATH>`.";
    let rest = line.after("addclip").ok_or_else(|| line.unknown())?;
    let (track, rest) = next_word(rest).ok_or(message)?;
    let (position, path) = next_word(rest).ok_or(message)?;
    let path = unquoted_path(path).ok_or(message)?;
    Ok(TimelineCommand::AddClip(
        parse_track(track)?,
        parse_bar_position(position)?,
        path,
    ))
}
