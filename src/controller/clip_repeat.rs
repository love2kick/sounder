//! How often the clips of the slots play in their lines.

use sounder_engine::TrackId;
use sounder_model::{ClipRepeat, SlotClip, SlotModel};

use super::Controller;

/// Give the repeats of a clip that starts to repeat: an audio clip fills its line, because the
/// length of a sample is rarely whole beats. A MIDI clip repeats with its own length.
fn repeat_on(clip: &SlotClip) -> ClipRepeat {
    match clip {
        SlotClip::Audio(_) => ClipRepeat::Fill,
        SlotClip::Midi(_) => ClipRepeat::Loop,
    }
}

impl Controller {
    /// Set how often the clips of `cells` (track, scene index) play. The empty slots do not
    /// change. One undo step for all.
    ///
    /// # Errors
    ///
    /// Gives a message if no slot has a clip.
    pub fn set_slots_repeat(
        &mut self,
        cells: &[(TrackId, usize)],
        repeat: ClipRepeat,
    ) -> Result<(), String> {
        self.change_repeats(cells, |_| repeat)
    }

    /// Let the clips of `cells` repeat, or play one time. One undo step for all. A clip that
    /// repeats already keeps the way it repeats.
    ///
    /// # Errors
    ///
    /// Gives a message if no slot has a clip.
    pub fn set_slots_looped(
        &mut self,
        cells: &[(TrackId, usize)],
        looped: bool,
    ) -> Result<(), String> {
        self.change_repeats(cells, |slot| match slot.repeat() {
            _ if !looped => ClipRepeat::Once,
            ClipRepeat::Once => repeat_on(&slot.clip),
            repeat => repeat,
        })
    }

    /// Let the clip of a slot repeat, or play one time (see [`Controller::set_slots_looped`]).
    ///
    /// # Errors
    ///
    /// Gives a message if the slot is empty or does not exist.
    pub fn set_slot_looped(
        &mut self,
        track: TrackId,
        scene: usize,
        looped: bool,
    ) -> Result<(), String> {
        self.slot_mut(track, scene)?;
        self.set_slots_looped(&[(track, scene)], looped)
    }

    /// Give each clip of `cells` the repeats that `repeat` tells. The clips that play go on.
    fn change_repeats(
        &mut self,
        cells: &[(TrackId, usize)],
        repeat: impl Fn(&SlotModel) -> ClipRepeat,
    ) -> Result<(), String> {
        let mut full = 0;
        let mut changes = Vec::new();
        for &(track, scene) in cells {
            let Some(slot) = self.project.slot(track, scene) else {
                continue;
            };
            full += 1;
            let new = repeat(slot);
            if new != slot.repeat() {
                changes.push(((track, scene), new));
            }
        }
        if full == 0 {
            return Err("The slot is empty. Select a slot with a clip.".into());
        }
        if changes.is_empty() {
            return Ok(());
        }
        self.checkpoint("Slot loop", None);
        for &((track, scene), repeat) in &changes {
            self.slot_mut(track, scene)?.set_repeat(repeat);
        }
        let edited: Vec<_> = changes.into_iter().map(|(cell, _)| cell).collect();
        self.rebuild_graph_with_edits(&edited);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
