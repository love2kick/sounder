//! The changes of the song: tempo, scale, locators, sections and grooves.

use sounder_core::time::TimeSignature;
use sounder_model::{GrooveAmounts, Section};

use crate::controller::{ClipRef, Controller};

/// A change of the song: tempo, time signature, scale, locators, sections and grooves.
#[derive(Debug, Clone, PartialEq)]
pub enum SongAction {
    /// Set the tempo in BPM.
    Tempo(f64),
    /// Set the time signature.
    Signature(TimeSignature),
    /// Set the project scale, or no scale.
    Scale(Option<sounder_model::ProjectScale>),
    /// Move, copy or delete a section of the song.
    Section(SectionEdit),
    /// Add a locator at a position in ticks.
    AddLocator(f64),
    /// Rename a locator (index, name).
    RenameLocator(usize, String),
    /// Move a locator (index, position in ticks).
    MoveLocator(usize, f64),
    /// Remove a locator (index).
    RemoveLocator(usize),
    /// Go to a locator (index).
    GoToLocator(usize),
    /// Go to the next locator (`true`) or the previous one.
    JumpLocator(bool),
    /// Add a tempo point (position in ticks, BPM, ramp to the next point).
    AddTempoPoint(f64, f64, bool),
    /// Move a tempo point (index, position in ticks, BPM).
    MoveTempoPoint(usize, f64, f64),
    /// Turn the ramp of a tempo point on or off.
    SetTempoRamp(usize, bool),
    /// Remove a tempo point (index).
    RemoveTempoPoint(usize),
    /// Add a time signature change at a position in ticks.
    AddSignatureChange(f64, TimeSignature),
    /// Remove a time signature change (index).
    RemoveSignatureChange(usize),
    /// Add a factory groove to the groove pool (index).
    AddFactoryGroove(usize),
    /// Make a groove from a MIDI clip (grid in ticks, steps).
    ExtractGroove(ClipRef, f64, usize),
    /// Remove a groove from the pool (index).
    RemoveGroove(usize),
    /// Write a groove of the pool into a MIDI clip.
    CommitGroove(usize, ClipRef, GrooveAmounts),
}

impl SongAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Tempo(bpm) => controller.set_tempo(bpm),
            Self::Signature(signature) => controller.set_signature(signature),
            Self::Scale(scale) => controller.set_project_scale(scale),
            Self::Section(edit) => {
                edit.apply(controller)?;
            }
            Self::AddLocator(tick) => {
                controller.add_locator(tick, "");
            }
            Self::RenameLocator(index, name) => controller.rename_locator(index, &name)?,
            Self::MoveLocator(index, tick) => {
                controller.move_locator(index, tick)?;
            }
            Self::RemoveLocator(index) => controller.remove_locator(index)?,
            Self::GoToLocator(index) => controller.locate_locator(index)?,
            Self::JumpLocator(next) => {
                controller.jump_to_locator(next)?;
            }
            Self::AddTempoPoint(tick, bpm, ramp) => {
                controller.add_tempo_point(tick, bpm, ramp)?;
            }
            Self::MoveTempoPoint(index, tick, bpm) => {
                controller.move_tempo_point(index, tick, bpm)?;
            }
            Self::SetTempoRamp(index, ramp) => controller.set_tempo_ramp(index, ramp)?,
            Self::RemoveTempoPoint(index) => controller.remove_tempo_point(index)?,
            Self::AddSignatureChange(tick, signature) => {
                controller.add_signature_change(tick, signature)?;
            }
            Self::RemoveSignatureChange(index) => controller.remove_signature_change(index)?,
            Self::AddFactoryGroove(index) => {
                controller.add_factory_groove(index)?;
            }
            Self::ExtractGroove(clip, grid, steps) => {
                controller.extract_groove(clip, grid, steps)?;
            }
            Self::RemoveGroove(index) => controller.remove_groove(index)?,
            Self::CommitGroove(index, clip, amounts) => {
                controller.commit_groove(index, clip, amounts)?;
            }
        }
        Ok(())
    }
}

/// An edit of a section of the song, by its index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionEdit {
    /// Move the section before another one (the number of sections is the end).
    Move(usize, usize),
    /// Put a copy of the section before another one.
    Duplicate(usize, usize),
    /// Remove the section with its time.
    Delete(usize),
}

impl SectionEdit {
    /// Do the edit. Give the text for the status bar, and the section at its
    /// new place (a deleted section has none).
    ///
    /// # Errors
    ///
    /// Gives a message if a section does not exist.
    pub fn apply(self, controller: &mut Controller) -> Result<(String, Option<Section>), String> {
        match self {
            Self::Move(index, before) => Ok(match controller.move_section(index, before)? {
                Some(section) => (
                    format!("Moved the section {} with all tracks.", section.name),
                    Some(section),
                ),
                None => ("The section is already there.".to_owned(), None),
            }),
            Self::Duplicate(index, before) => {
                let section = controller.duplicate_section(index, before)?;
                Ok((
                    format!("Copied the section {} with all tracks.", section.name),
                    Some(section),
                ))
            }
            Self::Delete(index) => {
                let section = controller.delete_section(index)?;
                Ok((
                    format!("Deleted the section {} with its time.", section.name),
                    None,
                ))
            }
        }
    }
}
