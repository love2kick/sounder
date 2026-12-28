//! The clip slots of the Session view.

use sounder_model::{ClipRepeat, MAX_CLIP_REPEATS};

use crate::controller::Controller;

/// The value of the command `slotloop`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotLoop {
    /// Repeat the clip in its usual way.
    On,
    /// Set how often the clip plays.
    Set(ClipRepeat),
}

pub(super) fn parse_slot_loop(value: &str) -> Result<SlotLoop, String> {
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
pub(crate) fn change_launch(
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
