//! The clip slots of the Session view.

use std::path::PathBuf;

use sounder_engine::{LaunchMode, Quantization, TrackId};
use sounder_model::{ClipRepeat, MAX_CLIP_REPEATS};

use super::args::{
    next_word, parse_bar, parse_on_off, parse_percent, parse_quantization, parse_repeats,
    parse_scene, parse_track, unquoted_path,
};
use super::follow::{FollowSpec, parse_follow};
use super::{Access, Line, Subject};
use crate::controller::Controller;

/// The help lines of this subject.
pub(super) const HELP: &str =
    "  slotfollow <TRACK> <SCENE> <A> [B] [CHANCE%] [TIME]|off  The same for a clip.
                      `linked` is the length of the clip.
  slotgrid <TRACK> <SCENE> <Q>|global  The launch grid of a clip (Q as for `quant`).
  slotlegato <TRACK> <SCENE> on|off    Start at the play position of the clip before it.
  slotvelocity <TRACK> <SCENE> <PERCENT>  How much the launch velocity sets the clip volume.
  copyslot <TRACK> <SCENE>   Copy a slot clip.
  pasteslot <TRACK> <SCENE>  Put the copied clip into a slot.
  dupslot <TRACK> <SCENE>    Put a copy of a slot clip into the next free slot under it.
  moveslot <TRACK> <SCENE> <TRACK> <SCENE> [copy]  Move (or copy) a clip to another slot.
";

/// The help lines of the launch of a slot clip.
pub(super) const HELP_LAUNCH: &str =
    "  loadslot <TRACK> <SCENE> <PATH>  Load an audio file into a clip slot. It fills its line.
  slotmode <TRACK> <SCENE> <MODE>  Set the launch mode: trigger, gate, toggle or repeat.
  slotloop <TRACK> <SCENE> on|off|fill|free|<N>  Repeat the slot clip, or play it one time (off).
                                   fill: to the line end. free: with its own length, until a
                                   stop. <N>: this many times in each pass of the line.
";

/// The help line of the copy to the timeline.
pub(super) const HELP_TIMELINE: &str =
    "  totimeline <TRACK> <SCENE> <BAR> [TIMES]  Copy a slot clip to the timeline.
";

/// A command of the clip slots.
#[derive(Debug, Clone, PartialEq)]
pub enum SlotCommand {
    /// Set the follow action of a slot clip, or none.
    SlotFollow(TrackId, usize, Option<FollowSpec>),
    /// Set the launch grid of a slot clip, or the global grid (`None`).
    SlotGrid(TrackId, usize, Option<Quantization>),
    /// Turn legato of a slot clip on or off.
    SlotLegato(TrackId, usize, bool),
    /// Set the velocity amount of a slot clip (0 to 1).
    SlotVelocity(TrackId, usize, f32),
    /// Copy a slot clip.
    CopySlot(TrackId, usize),
    /// Put the copied clip into a slot.
    PasteSlot(TrackId, usize),
    /// Put a copy of a slot clip into the slot below.
    DuplicateSlot(TrackId, usize),
    /// Move a clip to another slot (from, to, copy).
    MoveSlot((TrackId, usize), (TrackId, usize), bool),
    /// Load an audio file into a clip slot (track, scene index).
    LoadSlot(TrackId, usize, PathBuf),
    /// Set the launch mode of a clip slot (track, scene index).
    SlotMode(TrackId, usize, LaunchMode),
    /// Set if a slot clip repeats (track, scene index).
    SlotLoop(TrackId, usize, SlotLoop),
    /// Copy a MIDI slot clip to the timeline (track, scene index, bar, repeats).
    ToTimeline(TrackId, usize, u64, u32),
}

impl Subject for SlotCommand {
    const WORDS: &'static [&'static str] = &[
        "slotfollow",
        "slotgrid",
        "slotlegato",
        "slotvelocity",
        "copyslot",
        "pasteslot",
        "dupslot",
        "moveslot",
        "slotmode",
        "slotloop",
        "totimeline",
        "loadslot",
    ];

    fn parse(line: &Line) -> Result<Option<Self>, String> {
        if line.name == "loadslot" {
            return parse_load_slot(line).map(Some);
        }
        Ok(Some(match (line.name, line.args.as_slice()) {
            ("slotfollow", [track, scene, rest @ ..]) if !rest.is_empty() => Self::SlotFollow(
                parse_track(track)?,
                parse_scene(scene)?,
                parse_follow(rest)?,
            ),
            ("slotgrid", [track, scene, "global"]) => {
                Self::SlotGrid(parse_track(track)?, parse_scene(scene)?, None)
            }
            ("slotgrid", [track, scene, grid]) => Self::SlotGrid(
                parse_track(track)?,
                parse_scene(scene)?,
                Some(parse_quantization(grid)?),
            ),
            ("slotlegato", [track, scene, state]) => Self::SlotLegato(
                parse_track(track)?,
                parse_scene(scene)?,
                parse_on_off(state)?,
            ),
            ("slotvelocity", [track, scene, amount]) => Self::SlotVelocity(
                parse_track(track)?,
                parse_scene(scene)?,
                parse_percent(amount)?,
            ),
            ("copyslot", [track, scene]) => {
                Self::CopySlot(parse_track(track)?, parse_scene(scene)?)
            }
            ("pasteslot", [track, scene]) => {
                Self::PasteSlot(parse_track(track)?, parse_scene(scene)?)
            }
            ("dupslot", [track, scene]) => {
                Self::DuplicateSlot(parse_track(track)?, parse_scene(scene)?)
            }
            ("moveslot", [track, scene, to_track, to_scene, mode @ ..])
                if matches!(mode, [] | ["copy"]) =>
            {
                Self::MoveSlot(
                    (parse_track(track)?, parse_scene(scene)?),
                    (parse_track(to_track)?, parse_scene(to_scene)?),
                    !mode.is_empty(),
                )
            }
            ("slotmode", [track, scene, mode]) => Self::SlotMode(
                parse_track(track)?,
                parse_scene(scene)?,
                LaunchMode::parse(mode).ok_or_else(|| {
                    format!("`{mode}` is not a launch mode. Type trigger, gate, toggle or repeat.")
                })?,
            ),
            ("slotloop", [track, scene, state]) => Self::SlotLoop(
                parse_track(track)?,
                parse_scene(scene)?,
                parse_slot_loop(state)?,
            ),
            ("totimeline", [track, scene, bar]) => {
                Self::ToTimeline(parse_track(track)?, parse_scene(scene)?, parse_bar(bar)?, 1)
            }
            ("totimeline", [track, scene, bar, times]) => Self::ToTimeline(
                parse_track(track)?,
                parse_scene(scene)?,
                parse_bar(bar)?,
                parse_repeats(times)?,
            ),
            _ => return Ok(None),
        }))
    }

    fn run(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::SlotFollow(track, scene, spec) => {
                let signature = controller.settings().time_signature;
                change_launch(controller, track, scene, |launch| {
                    launch.follow = spec.map(|spec| spec.action(signature));
                })
            }
            Self::SlotGrid(track, scene, grid) => {
                change_launch(controller, track, scene, |launch| {
                    launch.quantization = grid
                })
            }
            Self::SlotLegato(track, scene, legato) => {
                change_launch(controller, track, scene, |launch| launch.legato = legato)
            }
            Self::SlotVelocity(track, scene, amount) => {
                change_launch(controller, track, scene, |launch| launch.velocity = amount)
            }
            Self::CopySlot(track, scene) => controller.copy_slot(track, scene),
            Self::PasteSlot(track, scene) => controller.paste_slot(track, scene),
            Self::DuplicateSlot(track, scene) => controller
                .duplicate_slot(track, scene)
                .map(|copy| say!("The copy is in scene {}.", copy + 1)),
            Self::MoveSlot(from, to, copy) => controller.move_slot(from, to, copy),
            Self::LoadSlot(track, scene, path) => {
                let text = format!("Loading {} ...", path.display());
                controller
                    .load_into_slot(path, track, scene, true)
                    .map(|()| say!("{text}"))
            }
            Self::SlotMode(track, scene, mode) => controller.set_slot_mode(track, scene, mode),
            Self::SlotLoop(track, scene, SlotLoop::On) => {
                controller.set_slot_looped(track, scene, true)
            }
            Self::SlotLoop(track, scene, SlotLoop::Set(repeat)) => {
                controller.set_slots_repeat(&[(track, scene)], repeat)
            }
            Self::ToTimeline(track, scene, bar, times) => {
                controller.put_on_timeline(track, scene, bar, times)
            }
        }
    }

    fn access(&mut self) -> Access<'_> {
        match self {
            Self::LoadSlot(_, _, path) => Access::Paths(vec![path]),
            Self::SlotFollow(..)
            | Self::SlotGrid(..)
            | Self::SlotLegato(..)
            | Self::SlotVelocity(..)
            | Self::CopySlot(..)
            | Self::PasteSlot(..)
            | Self::DuplicateSlot(..)
            | Self::MoveSlot(..)
            | Self::SlotMode(..)
            | Self::SlotLoop(..)
            | Self::ToTimeline(..) => Access::Free,
        }
    }
}

/// The value of the command `slotloop`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotLoop {
    /// Repeat the clip in its usual way.
    On,
    /// Set how often the clip plays.
    Set(ClipRepeat),
}

fn parse_slot_loop(value: &str) -> Result<SlotLoop, String> {
    Ok(SlotLoop::Set(match value {
        "on" => return Ok(SlotLoop::On),
        "off" => ClipRepeat::Once,
        "fill" => ClipRepeat::Fill,
        "free" => ClipRepeat::Loop,
        times => (times.parse().ok())
            .filter(|times| (1..=MAX_CLIP_REPEATS).contains(times))
            .map(ClipRepeat::Times)
            .ok_or_else(|| {
                format!("Type on, off, fill, free or 1 to {MAX_CLIP_REPEATS}, not `{value}`.")
            })?,
    }))
}

/// Change the launch settings of a slot clip.
fn change_launch(
    controller: &mut Controller,
    track: sounder_engine::TrackId,
    scene: usize,
    change: impl FnOnce(&mut sounder_model::ClipLaunch),
) -> Result<(), String> {
    let mut launch = controller
        .project()
        .slot(track, scene)
        .map(|slot| slot.launch)
        .ok_or_else(|| format!("The slot of track {track} in scene {} is empty.", scene + 1))?;
    change(&mut launch);
    controller.set_slot_launch(track, scene, launch)
}

/// Read `loadslot <TRACK> <SCENE> <PATH>`. A path can have spaces: it is the rest of the line.
fn parse_load_slot(line: &Line) -> Result<SlotCommand, String> {
    let message = "Type `loadslot <TRACK> <SCENE> <PATH>`.";
    let rest = line.after("loadslot").ok_or_else(|| line.unknown())?;
    let (track, rest) = next_word(rest).ok_or(message)?;
    let (scene, path) = next_word(rest).ok_or(message)?;
    let path = unquoted_path(path).ok_or(message)?;
    Ok(SlotCommand::LoadSlot(
        parse_track(track)?,
        parse_scene(scene)?,
        path,
    ))
}
