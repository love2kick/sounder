//! The edits of the clips on the timeline.

use std::path::PathBuf;

use sounder_engine::TrackId;
use sounder_model::ClipId;

use super::RangeEdit;
use crate::controller::{ClipRef, Controller};

/// An edit of the clips on the timeline.
#[derive(Debug, Clone, PartialEq)]
pub enum ClipAction {
    /// Move a timeline clip to a position in ticks, and to another track if `Some`.
    Move(ClipId, f64, Option<TrackId>),
    /// Move timeline clips by ticks and track rows.
    MoveAll(Vec<ClipId>, f64, isize),
    /// Move timeline clips on their tracks by ticks (the nudge keys). With
    /// `true` ("Ripple"), the later clips of their tracks move with them.
    Nudge(Vec<ClipId>, f64, bool),
    /// Move the start of a timeline clip to a position in ticks.
    TrimStart(ClipId, f64),
    /// Move the end of a timeline clip to a position in ticks.
    TrimEnd(ClipId, f64),
    /// Stretch a clip with its content (factor of the length).
    Stretch(ClipId, f64),
    /// Split a timeline clip at a position in ticks.
    Split(ClipId, f64),
    /// Put a copy of a timeline clip directly after it.
    Duplicate(ClipId),
    /// Copy timeline clips to the end of their range.
    DuplicateAll(Vec<ClipId>),
    /// Copy timeline clips with their tracks and distances.
    Copy(Vec<ClipId>),
    /// Copy timeline clips and remove them.
    Cut(Vec<ClipId>),
    /// Put copies of timeline clips at the places that a move by ticks and
    /// track rows gives (Ctrl+drag).
    CopyBy(Vec<ClipId>, f64, isize),
    /// Put the copied clips on a track (and the tracks below it) at a position in ticks.
    Paste(TrackId, f64),
    /// An edit of a time range on tracks, from a start to an end in ticks.
    Range(RangeEdit, Vec<TrackId>, f64, f64),
    /// Remove a timeline clip.
    Delete(ClipId),
    /// Remove timeline clips.
    DeleteAll(Vec<ClipId>),
    /// Remove timeline clips and close their gaps on their tracks ("Ripple").
    RippleDelete(Vec<ClipId>),
    /// Move timeline clips by ticks on their tracks, with the later clips of
    /// their tracks ("Ripple").
    RippleMove(Vec<ClipId>, f64),
    /// Repeat the content of a timeline clip for a length in ticks, or play it one time (`None`).
    Loop(ClipId, Option<f64>),
    /// Turn warp on with the original tempo in BPM, or off (`None`).
    Warp(ClipId, Option<f64>),
    /// Turn warp on with the tempo of the audio (see `Controller::turn_warp_on`).
    WarpOn(ClipId),
    /// Turn warp of several audio clips on (`true`) or off, in one undo step.
    WarpAll(Vec<ClipId>, bool),
    /// Load an audio file into a new clip on a track at a position in ticks.
    AddFromFile(TrackId, PathBuf, f64),
    /// Give a clip a new name.
    Rename(ClipRef, String),
    /// Give a clip a color index, or the color of its track (`None`).
    Color(ClipRef, Option<u8>),
}

impl ClipAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Move(id, start, track) => controller.move_clip(id, start, track)?,
            Self::TrimStart(id, start) => controller.trim_clip_start(id, start)?,
            Self::TrimEnd(id, end) => controller.trim_clip_end(id, end)?,
            Self::Stretch(id, factor) => controller.stretch_clip(id, factor)?,
            Self::Split(id, at) => {
                controller.split_clip(id, at)?;
            }
            Self::Duplicate(id) => {
                controller.duplicate_clip(id)?;
            }
            Self::Copy(ids) => {
                controller.copy_clips(&ids)?;
            }
            Self::Cut(ids) => {
                controller.cut_clips(&ids)?;
            }
            Self::Paste(track, at) => {
                controller.paste_clip(track, at)?;
            }
            Self::Range(edit, tracks, start, end) => match edit {
                RangeEdit::Copy => {
                    controller.copy_range(&tracks, start, end)?;
                }
                RangeEdit::Cut => {
                    controller.cut_range(&tracks, start, end)?;
                }
                RangeEdit::Delete => controller.delete_range(&tracks, start, end),
                RangeEdit::Duplicate => {
                    controller.duplicate_range(&tracks, start, end)?;
                }
                RangeEdit::InsertTime => controller.insert_time(&tracks, start, end - start),
                RangeEdit::DeleteTime => {
                    controller.delete_time(start, end);
                }
            },
            Self::Delete(id) => controller.delete_clip(id)?,
            Self::Loop(id, length) => controller.set_clip_loop(id, length)?,
            Self::Warp(id, bpm) => controller.set_warp(id, bpm)?,
            Self::WarpOn(id) => {
                controller.turn_warp_on(id)?;
            }
            Self::WarpAll(ids, on) => controller.set_clips_warp(&ids, on)?,
            Self::AddFromFile(track, path, at) => controller.add_clip_from_file(track, path, at)?,
            Self::Rename(clip, name) => controller.rename_clip(clip, &name)?,
            Self::Color(clip, color) => controller.set_clip_color(clip, color)?,
            Self::DeleteAll(clips) => controller.delete_clips(&clips),
            Self::Nudge(clips, ticks, ripple) => {
                controller.nudge_clips(&clips, ticks, ripple);
            }
            Self::RippleDelete(clips) => controller.ripple_delete_clips(&clips),
            Self::RippleMove(clips, ticks) => controller.ripple_move_clips(&clips, ticks)?,
            Self::DuplicateAll(clips) => {
                controller.duplicate_clips(&clips);
            }
            Self::CopyBy(clips, ticks, rows) => {
                controller.copy_clips_by(&clips, ticks, rows)?;
            }
            Self::MoveAll(clips, ticks, rows) => controller.move_clips(&clips, ticks, rows)?,
        }
        Ok(())
    }

    /// Give the text of the "Undo" message, see [`Action::undo_text`](super::Action::undo_text).
    pub(super) fn undo_text(&self) -> Option<String> {
        match self {
            Self::Delete(_) => Some("Clip deleted.".to_owned()),
            Self::DeleteAll(clips) | Self::RippleDelete(clips) if clips.is_empty() => None,
            Self::DeleteAll(clips) if clips.len() == 1 => Some("Clip deleted.".to_owned()),
            Self::DeleteAll(clips) => Some(format!("{} clips deleted.", clips.len())),
            Self::RippleDelete(clips) if clips.len() == 1 => {
                Some("Clip deleted, the gap is closed.".to_owned())
            }
            Self::RippleDelete(clips) => Some(format!(
                "{} clips deleted, the gaps are closed.",
                clips.len()
            )),
            _ => None,
        }
    }
}
