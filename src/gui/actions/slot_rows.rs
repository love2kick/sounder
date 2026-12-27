//! The new scenes for an action that puts a clip under the last scene.

use super::Action;
use crate::browser::BrowserItem;
use crate::controller::{Controller, Place};

/// Add the scenes down to the free row of the slot that `action` fills with
/// a clip. Give `true` if scenes were added.
pub fn add_slot_row(controller: &mut Controller, action: &Action) -> bool {
    // A paste fills the rows of the copied block.
    let rows = match action {
        Action::PasteSlot(..) => controller.slot_clipboard_rows().max(1),
        Action::MoveSlots(_, rows, ..) => rows.len(),
        _ => 1,
    };
    new_slot_row(action).is_some_and(|scene| controller.add_scenes_until(scene + rows))
}

/// Remove the scenes of [`add_slot_row`] again after the action failed.
pub fn remove_slot_row(controller: &mut Controller, added: bool) {
    // The undo step of the new scenes is the last step: the action failed
    // before its own step. A failed undo leaves empty scenes, no harm.
    if added {
        let _ = controller.undo();
    }
}

/// Give the scene row of the slot that `action` fills with a clip, or `None`.
fn new_slot_row(action: &Action) -> Option<usize> {
    match action {
        Action::InsertMidiClip(_, scene)
        | Action::CaptureMidiToSlot(_, scene)
        | Action::RecordSlot(_, scene)
        | Action::RecordSlotOpen(_, scene)
        | Action::PasteSlot(_, scene)
        | Action::MoveSlot(_, (_, scene), _)
        | Action::LoadSlot(_, _, scene)
        | Action::CopyArrangementToSlot(_, scene)
        | Action::ClipToSlot(_, _, scene)
        | Action::UseItem(BrowserItem::Sample(_), Place::Slot(_, scene)) => Some(*scene),
        Action::MoveSlots(_, rows, (_, down), _) => rows.start.checked_add_signed(*down),
        _ => None,
    }
}
