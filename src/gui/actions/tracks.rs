//! The changes of the tracks.

use std::path::PathBuf;

use sounder_engine::TrackId;
use sounder_model::{MidiInputRoute, MidiOutputRoute, Monitor, Project};

use crate::controller::{Controller, NewTrack, TrackDrop};

/// A change of the track list or of one track.
#[derive(Debug, Clone, PartialEq)]
pub enum TrackAction {
    /// Load audio files into new tracks.
    LoadFiles(Vec<PathBuf>),
    /// Add a track at the end, or directly after a track.
    Add(NewTrack, Option<TrackId>),
    /// Add the default MIDI track after a track, or at the end.
    AddDefaultMidi(Option<TrackId>),
    /// Put a copy of a track directly after it.
    Duplicate(TrackId),
    /// Move a dragged track to a place in the track list and into a group or out of it.
    Drop(TrackId, TrackDrop),
    /// Remove a track.
    Remove(TrackId),
    /// Give a track a new name.
    Rename(TrackId, String),
    /// Set the color of a track (palette index), or use the color of its position (`None`).
    Color(TrackId, Option<u8>),
    /// Set the heights of the clip rows of tracks in the Arrangement view
    /// (`None`: the default height). Not an undo step.
    Heights(Vec<(TrackId, Option<f32>)>),
    /// Save a track as the track preset with this name.
    SavePreset(TrackId, String),
    /// Freeze each MIDI track that is not frozen, as one undo step.
    FreezeAllMidi,
    /// Arm a track for the recording, or disarm it.
    Arm(TrackId, bool),
    /// Arm a MIDI track and disarm the other MIDI tracks.
    ArmOnly(TrackId),
    /// Set when a MIDI track plays its MIDI input.
    Monitor(TrackId, Monitor),
    /// Set the MIDI input route of a MIDI track.
    MidiInput(TrackId, MidiInputRoute),
    /// Set the MIDI output route of a MIDI track, or stop its MIDI output.
    MidiOutput(TrackId, Option<MidiOutputRoute>),
}

impl TrackAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::LoadFiles(paths) => {
                for path in paths {
                    controller.load(path)?;
                }
            }
            Self::Add(new, after) => {
                controller.add_track(new, after)?;
            }
            Self::AddDefaultMidi(after) => {
                controller.add_default_midi_track(after)?;
            }
            Self::SavePreset(track, name) => {
                controller.save_track_preset(track, &name)?;
            }
            Self::Duplicate(id) => {
                controller.duplicate_track(id)?;
            }
            Self::FreezeAllMidi => {
                controller.freeze_all_midi()?;
            }
            Self::Drop(track, place) => {
                controller.drop_track(track, place)?;
            }
            Self::Remove(id) => controller.remove_track(id)?,
            Self::Rename(id, name) => controller.rename_track(id, &name)?,
            Self::Color(id, color) => controller.set_track_color(id, color)?,
            Self::Heights(heights) => controller.set_track_heights(&heights),
            Self::Arm(track, armed) => controller.set_armed(track, armed)?,
            Self::ArmOnly(track) => controller.arm_only(track)?,
            Self::Monitor(track, monitor) => controller.set_monitor(track, monitor)?,
            Self::MidiInput(track, route) => controller.set_midi_input(track, route)?,
            Self::MidiOutput(track, route) => controller.set_midi_output(track, route)?,
        }
        Ok(())
    }

    /// Tell if a new plugin can come with this action.
    pub(super) fn adds_plugin(&self) -> bool {
        matches!(self, Self::Add(..))
    }

    /// Give the text of the "Undo" message, see [`Action::undo_text`](super::Action::undo_text).
    pub(super) fn undo_text(&self, project: &Project) -> Option<String> {
        match self {
            Self::Remove(id) => Some(format!("Track \"{}\" deleted.", project.track(*id)?.name)),
            _ => None,
        }
    }
}
