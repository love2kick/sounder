//! What a drag puts into a slot: a block of slots, a clip of the timeline, an item of the browser or
//! a device.

use eframe::egui::{DragAndDrop, Rect, Response, Ui};
use sounder_engine::ChannelTarget;
use sounder_model::{ChainRef, TimelineContent};

use super::cell_paint::drop_frame;
use super::grid::shown_tracks;
use super::slot_cell::Slot;
use super::{Cell, SessionUi};
use crate::controller::{Controller, DropPlan, Place};
use crate::gui::actions::{Action, SlotAction};
use crate::gui::arrangement::ClipPayload;
use crate::gui::{browser, dnd};

/// Give the step (visible tracks, rows) from one slot to another, or `None`
/// if a track does not show.
fn block_step(controller: &Controller, from: Cell, to: Cell) -> Option<(isize, isize)> {
    let shown = shown_tracks(controller.project());
    let column = |cell: Cell| Some(shown.iter().position(|&t| t == cell.0)? as isize);
    Some((column(to)? - column(from)?, to.1 as isize - from.1 as isize))
}

/// Take what the user drops on the slot `at`, or tell what a drop does. `whole` is the cell
/// with all its parts.
pub(super) fn slot_drops(
    ui: &Ui,
    at: Slot<'_>,
    (whole, rect): (&Response, Rect),
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    if let Some(from) = dnd::take::<Cell>(whole) {
        let copy = ui.input(|input| input.modifiers.command);
        actions.push(move_slots(at, *from, copy, state));
    }
    if whole.dnd_hover_payload::<Cell>().is_some() {
        drop_frame(ui, rect);
    }
    clip_drop(ui, at, whole, actions);
    let place = Place::Slot(at.track.id, at.scene);
    browser::accept_drop(ui, whole, at.controller, place, actions);
    // A device dropped on a slot goes to the end of the device chain of its track.
    let chain = ChainRef::Channel(ChannelTarget::Track(at.track.id));
    dnd::device_target(ui, whole, at.controller, chain, None, actions);
}

/// Give the action that moves or copies the slot `from`, or the selected block with it, to the
/// slot `at`.
fn move_slots(at: Slot<'_>, from: Cell, copy: bool, state: &mut SessionUi) -> Action {
    let cell = at.cell();
    let step = block_step(at.controller, from, cell);
    match (state.selection.block_with(from), step) {
        (Some((tracks, rows)), Some(step)) => {
            SlotAction::MoveBlock(tracks, rows, step, copy).into()
        }
        _ => {
            state.selection.select(cell);
            SlotAction::Move(from, cell, copy).into()
        }
    }
}

/// Frame the slots that a drag of the selected block fills.
pub(super) fn block_drop_frames(ui: &Ui, controller: &Controller, state: &SessionUi) {
    let Some(from) = DragAndDrop::payload::<Cell>(ui.ctx()) else {
        return;
    };
    let pointer = ui.ctx().pointer_latest_pos();
    let target = pointer.and_then(|p| state.places.slot_at(p));
    let (Some(target), true) = (target, state.selection.block_with(*from).is_some()) else {
        return;
    };
    let Some((columns, down)) = block_step(controller, *from, target) else {
        return;
    };
    let shown = shown_tracks(controller.project());
    for &(rect, (track, row)) in state.places.slots() {
        // The slot of the block that comes here.
        let source = shown
            .iter()
            .position(|&t| t == track)
            .and_then(|column| shown.get(column.checked_add_signed(-columns)?))
            .zip(row.checked_add_signed(-down));
        if source.is_some_and(|(&track, row)| state.selection.contains((track, row))) {
            drop_frame(ui, rect);
        }
    }
}

/// Make the slot cell `whole` a target for a clip that the user drags from
/// the Arrangement view: a drop puts a copy of the clip into the slot.
fn clip_drop(ui: &Ui, at: Slot<'_>, whole: &Response, actions: &mut Vec<Action>) {
    let Slot { track, scene, .. } = at;
    dnd::target::<ClipPayload>(ui, whole, |&ClipPayload(id)| {
        let clip = at.controller.project().clip(id);
        let (_, clip) = clip.ok_or("The clip is gone.")?;
        let midi = matches!(clip.content, TimelineContent::Midi(_));
        if midi != track.is_midi() {
            return Err(format!(
                "{} {} does not take this clip: MIDI clips go to MIDI tracks, audio clips to \
                 audio tracks.",
                track.id, track.name
            ));
        }
        let what = format!("\"{}\"", clip.name);
        let place = format!("{} {}, scene {}", track.id, track.name, scene + 1);
        Ok(DropPlan {
            doing: format!("Copy {what} into the slot of {place}"),
            done: format!("{what} copied to {place}"),
        })
    });
    if let Some(payload) = dnd::take::<ClipPayload>(whole) {
        actions.push(SlotAction::FromClip(payload.0, track.id, scene).into());
    }
}
