//! The actions of the clip slots of the Session view.

use std::ops::Range;
use std::path::PathBuf;

use sounder_engine::{LaunchMode, TrackId};
use sounder_model::{ClipId, ClipLaunch, ClipRepeat, Project, WarpMode};

use crate::controller::{ArrangePlace, Controller, GridPart};

/// The number of times that "put on timeline" repeats a clip.
const TIMELINE_REPEATS: u32 = 4;

/// An action of the clip slots of the Session view.
#[derive(Debug, Clone, PartialEq)]
pub enum SlotAction {
    /// Press a clip slot (track, scene index).
    Press(TrackId, usize),
    /// Release a clip slot (track, scene index).
    Release(TrackId, usize),
    /// Stop the session clip of a track, or of all tracks for `None`.
    StopClips(Option<TrackId>),
    /// Put an empty MIDI clip into a slot (track, scene index).
    InsertMidiClip(TrackId, usize),
    /// Make a clip in an empty slot of the notes that its track played with no recording on.
    CaptureMidi(TrackId, usize),
    /// Launch the line of an empty clip slot (track, scene index) and record
    /// into the slot for the length of the line.
    Record(TrackId, usize),
    /// Record into an empty clip slot (track, scene index) until a press ends it.
    RecordOpen(TrackId, usize),
    /// Cancel the slot recording of a track that waits or runs. No clip comes of it.
    CancelRecord(TrackId),
    /// Record the notes of the keys into the MIDI clip of a slot (track,
    /// scene index), or end this overdub.
    Overdub(TrackId, usize),
    /// Load an audio file into a clip slot. The clip is looped.
    Load(PathBuf, TrackId, usize),
    /// Put a copy of the timeline clip under the play head into a slot of its track.
    FromArrangement(TrackId, usize),
    /// Put a copy of a timeline clip into a slot (clip, track, scene index).
    FromClip(ClipId, TrackId, usize),
    /// Copy the clip of a slot (track, scene index) to the timeline of a
    /// track at a tick.
    ToTrack((TrackId, usize), TrackId, f64),
    /// Copy the MIDI clip of a slot (track, scene index) to the timeline at bar 1, four times.
    PutOnTimeline(TrackId, usize),
    /// Put the copied clip into a slot (track, scene index).
    Paste(TrackId, usize),
    /// Put a copy of a slot clip into the slot below (track, scene index).
    Duplicate(TrackId, usize),
    /// Move a clip to another slot (from, to). With `true`, copy it.
    Move((TrackId, usize), (TrackId, usize), bool),
    /// Empty a clip slot (track, scene index).
    Clear(TrackId, usize),
    /// Copy a block of slots: the tracks and the scene rows.
    CopyBlock(Vec<TrackId>, Range<usize>),
    /// Copy a block of slots, then empty them (one undo step).
    CutBlock(Vec<TrackId>, Range<usize>),
    /// Empty a block of slots (one undo step).
    ClearBlock(Vec<TrackId>, Range<usize>),
    /// Put a copy of a block of slots under it (one undo step).
    DuplicateBlock(Vec<TrackId>, Range<usize>),
    /// Move a block of slots by visible tracks and rows (one undo step). With
    /// `true`, copy it.
    MoveBlock(Vec<TrackId>, Range<usize>, (isize, isize), bool),
    /// Set the length of the clip in a slot in bars.
    Bars(TrackId, usize, u32),
    /// Set the launch settings of a slot clip (track, scene index).
    Launch(TrackId, usize, ClipLaunch),
    /// Set the launch mode of a clip slot (track, scene index).
    Mode(TrackId, usize, LaunchMode),
    /// Set if the clip of a slot repeats (track, scene index).
    Loop(TrackId, usize, bool),
    /// Let the clips of some slots repeat, or play one time (one undo step).
    LoopAll(Vec<(TrackId, usize)>, bool),
    /// Set how often the clips of some slots play in their lines (one undo step).
    RepeatAll(Vec<(TrackId, usize)>, ClipRepeat),
    /// Set the gain of the audio clip of a slot (track, scene) in dB.
    Gain(TrackId, usize, f32),
    /// Set the transpose of the audio clip of a slot in semitones.
    Transpose(TrackId, usize, f32),
    /// Play the audio clip of a slot backwards (`true`) or forwards.
    Reverse(TrackId, usize, bool),
    /// Set the fade in and the fade out of the audio clip of a slot in milliseconds.
    Fades(TrackId, usize, f32, f32),
    /// Turn warp of the audio clip of a slot on with the original tempo in
    /// BPM, or off (`None`).
    Warp(TrackId, usize, Option<f64>),
    /// Turn warp of the audio clip of a slot on with the tempo of the audio
    /// (see `Controller::turn_slot_warp_on`).
    WarpOn(TrackId, usize),
    /// Set the warp mode of the audio clip of a slot.
    WarpMode(TrackId, usize, WarpMode),
}

impl SlotAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Press(track, scene) => controller.press_slot(track, scene),
            Self::Release(track, scene) => controller.release_slot(track, scene),
            Self::StopClips(track) => controller.stop_clips(track),
            Self::Bars(track, scene, bars) => controller.set_slot_bars(track, scene, bars)?,
            Self::Launch(track, scene, launch) => {
                controller.set_slot_launch(track, scene, launch)?;
            }
            Self::Paste(track, scene) => controller.paste_slot(track, scene)?,
            Self::Duplicate(track, scene) => {
                controller.duplicate_slot(track, scene)?;
            }
            Self::Move(from, to, copy) => controller.move_slot(from, to, copy)?,
            Self::Load(path, track, scene) => {
                controller.load_into_slot(path, track, scene, true)?;
            }
            Self::FromArrangement(track, scene) => {
                let at = controller.settings().position;
                controller.copy_arrangement_to_slot(track, scene, at)?;
            }
            Self::FromClip(clip, track, scene) => {
                controller.copy_clip_to_slot(clip, track, scene)?;
            }
            Self::ToTrack(from, track, at) => {
                let part = GridPart::CellOnTrack(from, track);
                controller.copy_to_arrangement(&part, ArrangePlace::At(at))?;
            }
            Self::Clear(track, scene) => controller.clear_slot(track, scene)?,
            Self::CopyBlock(tracks, rows) => controller.copy_slots(&tracks, rows)?,
            Self::CutBlock(tracks, rows) => controller.cut_slots(&tracks, rows)?,
            Self::ClearBlock(tracks, rows) => {
                controller.clear_slots(&tracks, rows);
            }
            Self::DuplicateBlock(tracks, rows) => {
                controller.duplicate_slots(&tracks, rows)?;
            }
            Self::MoveBlock(tracks, rows, by, copy) => {
                controller.move_slots(&tracks, rows, by, copy)?;
            }
            Self::Mode(track, scene, mode) => controller.set_slot_mode(track, scene, mode)?,
            Self::Loop(track, scene, looped) => {
                controller.set_slot_looped(track, scene, looped)?;
            }
            Self::LoopAll(cells, looped) => controller.set_slots_looped(&cells, looped)?,
            Self::RepeatAll(cells, repeat) => controller.set_slots_repeat(&cells, repeat)?,
            Self::InsertMidiClip(track, scene) => {
                controller.insert_midi_clip(track, scene, None)?
            }
            Self::CaptureMidi(track, scene) => controller.capture_midi_to_slot(track, scene)?,
            Self::Overdub(track, scene) => controller.toggle_clip_overdub(track, scene)?,
            Self::Record(track, scene) => controller.record_line(track, scene, None)?,
            Self::RecordOpen(track, scene) => controller.record_slot(track, scene)?,
            Self::CancelRecord(track) => controller.cancel_slot_record(track),
            Self::PutOnTimeline(track, scene) => {
                controller.put_on_timeline(track, scene, 1, TIMELINE_REPEATS)?;
            }
            Self::Gain(track, scene, db) => controller.set_slot_gain(track, scene, db)?,
            Self::Warp(track, scene, bpm) => controller.set_slot_warp(track, scene, bpm)?,
            Self::WarpOn(track, scene) => {
                controller.turn_slot_warp_on(track, scene)?;
            }
            Self::WarpMode(track, scene, mode) => {
                controller.set_slot_warp_mode(track, scene, mode)?;
            }
            Self::Transpose(track, scene, semitones) => {
                controller.set_slot_transpose(track, scene, semitones)?;
            }
            Self::Reverse(track, scene, on) => controller.set_slot_reverse(track, scene, on)?,
            Self::Fades(track, scene, fade_in, fade_out) => {
                controller.set_slot_fades(track, scene, fade_in, fade_out)?;
            }
        }
        Ok(())
    }

    /// Give the text of the "Undo" message, see [`Action::undo_text`](super::Action::undo_text).
    pub(super) fn undo_text(&self, project: &Project) -> Option<String> {
        match self {
            Self::Clear(track, scene) => Some(format!("Slot {track}:{} cleared.", scene + 1)),
            Self::ClearBlock(tracks, rows) | Self::CutBlock(tracks, rows) => {
                let full = tracks
                    .iter()
                    .flat_map(|&track| rows.clone().map(move |row| (track, row)))
                    .filter(|&(track, row)| project.slot(track, row).is_some())
                    .count();
                match full {
                    0 => None,
                    1 => Some("1 slot cleared.".to_owned()),
                    _ => Some(format!("{full} slots cleared.")),
                }
            }
            _ => None,
        }
    }
}
