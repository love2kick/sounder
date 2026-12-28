//! Edits of slots that the keys and the menus share.

use std::ops::Range;

use sounder_engine::TrackId;

use super::selection::SlotSelection;
use super::{Block, Cell, SessionUi};
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::{Action, SceneAction, SelectAction, ShowAction, SlotAction};

/// Give the full slots of a block.
pub(super) fn block_cells(
    controller: &Controller,
    tracks: &[TrackId],
    rows: &Range<usize>,
) -> Vec<Cell> {
    let cells = rows
        .clone()
        .flat_map(|row| tracks.iter().map(move |&t| (t, row)));
    cells
        .filter(|&(track, row)| controller.project().slot(track, row).is_some())
        .collect()
}

/// Make an empty MIDI clip with the length of its line and open it. Its track gets
/// the keys, so that the person hears its sound at once.
pub(super) fn new_clip(cell: Cell, selection: &mut SlotSelection, actions: &mut Vec<Action>) {
    selection.select(cell);
    actions.push(SelectAction::Track(cell.0).into());
    actions.push(SlotAction::InsertMidiClip(cell.0, cell.1).into());
    actions.push(SceneAction::Select(cell.1).into());
    actions.push(ShowAction::Editor(ClipRef::Slot(cell.0, cell.1)).into());
}

/// Duplicate a block of slots and select the copy: the next duplicate goes on from there.
pub(super) fn duplicate(
    controller: &Controller,
    state: &mut SessionUi,
    (tracks, rows): &Block,
    actions: &mut Vec<Action>,
) {
    let project = controller.project();
    let full = |row: usize| tracks.iter().any(|&t| project.slot(t, row).is_some());
    actions.push(SlotAction::DuplicateBlock(tracks.clone(), rows.clone()).into());
    if rows.clone().any(full) {
        let to = controller.duplicate_row(tracks, rows.clone());
        state.selection.select_block(tracks, to..to + rows.len());
        (state.reveal).show_slot(tracks.first().map(|&track| (track, to)));
    }
}
