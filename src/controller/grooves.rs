//! The groove pool of the project, and the groove of a clip. Each edit is one undo step.

use sounder_model::{ClipGroove, Groove, GrooveAmounts};

use super::clip_notes::ClipRef;
use super::undo::Step;
use super::{Controller, NoticeKind};

/// The longest groove pattern in grid steps.
pub const MAX_GROOVE_STEPS: usize = 64;

impl Controller {
    /// Add a factory groove (see [`Groove::factory`]) to the groove pool. Give its index.
    ///
    /// # Errors
    ///
    /// Gives a message if the factory groove does not exist.
    pub fn add_factory_groove(&mut self, index: usize) -> Result<usize, String> {
        let groove = Groove::factory().into_iter().nth(index).ok_or_else(|| {
            format!(
                "Factory groove {} is not known. Select another groove.",
                index + 1
            )
        })?;
        let index = self.edit(Step::quiet("Add groove"), |project| {
            let grooves = &mut project.song_mut().grooves;
            grooves.push(groove);
            grooves.len() - 1
        });
        Ok(index)
    }

    /// Make a groove from the notes of a MIDI clip on a grid of `base` ticks
    /// with a pattern of `steps` grid steps, and add it to the groove pool.
    /// Give its index.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip is not a MIDI clip or has no notes near the grid.
    pub fn extract_groove(
        &mut self,
        clip: ClipRef,
        base: f64,
        steps: usize,
    ) -> Result<usize, String> {
        if base <= 0.0 || steps == 0 || steps > MAX_GROOVE_STEPS {
            return Err(format!(
                "The grid must be more than 0 and the pattern 1 to {MAX_GROOVE_STEPS} steps."
            ));
        }
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let name = format!("Groove {}", self.project.song().grooves.len() + 1);
        let groove = Groove::extract(&name, midi.notes(), base, steps)
            .ok_or("The clip has no notes near the grid.")?;
        let index = self.edit(Step::quiet("Extract groove"), |project| {
            let grooves = &mut project.song_mut().grooves;
            grooves.push(groove);
            grooves.len() - 1
        });
        Ok(index)
    }

    /// Remove the groove at `index` from the groove pool.
    ///
    /// # Errors
    ///
    /// Gives a message if the groove does not exist.
    pub fn remove_groove(&mut self, index: usize) -> Result<(), String> {
        if index >= self.project.song().grooves.len() {
            return Err(format!(
                "Groove {} is not in the pool. Add a groove first.",
                index + 1
            ));
        }
        self.edit(Step::quiet("Remove groove"), |project| {
            project.song_mut().grooves.remove(index);
        });
        Ok(())
    }

    /// Give a MIDI clip the groove at pool index `index` as its live groove,
    /// or remove its live groove (`None`). The notes do not change: the engine
    /// plays them with the groove. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the groove does not exist or the clip is not a MIDI clip.
    pub fn set_live_groove(
        &mut self,
        clip: ClipRef,
        index: Option<usize>,
        amounts: GrooveAmounts,
    ) -> Result<(), String> {
        let groove = index
            .map(|index| {
                self.project
                    .song()
                    .grooves
                    .get(index)
                    .cloned()
                    .ok_or_else(|| {
                        format!(
                            "Groove {} is not in the pool. Add a groove first.",
                            index + 1
                        )
                    })
            })
            .transpose()?;
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let live = groove.map(|groove| ClipGroove { groove, amounts });
        let new = midi.with_groove(live);
        self.replace_midi_clip(clip, new, "Live groove");
        Ok(())
    }

    /// Write the groove at `index` into the notes of a MIDI clip ("commit").
    ///
    /// # Errors
    ///
    /// Gives a message if the groove does not exist or the clip is not a MIDI clip.
    pub fn commit_groove(
        &mut self,
        index: usize,
        clip: ClipRef,
        amounts: GrooveAmounts,
    ) -> Result<(), String> {
        let groove = self
            .project
            .song()
            .grooves
            .get(index)
            .cloned()
            .ok_or_else(|| {
                format!(
                    "Groove {} is not in the pool. Add a groove first.",
                    index + 1
                )
            })?;
        let (_, midi) = self.midi_clip(clip).ok_or("The clip is not a MIDI clip.")?;
        let mut notes = midi.notes().to_vec();
        groove.apply(&mut notes, amounts);
        self.set_notes(clip, notes, "Commit groove")?;
        self.notice(
            NoticeKind::Info,
            format!("The groove \"{}\" is in the clip now.", groove.name),
        );
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests;
