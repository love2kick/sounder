//! The edits of the sections of the song.

use sounder_model::Section;

use crate::controller::Controller;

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
