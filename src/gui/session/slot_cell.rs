//! One slot of the grid: its presses, its drops and its menu.

use eframe::egui::{Rect, Ui};
use sounder_engine::ChannelTarget;
use sounder_model::{ChainRef, TrackModel};

use super::cell_paint::{cell_rect, drop_frame};
use super::empty_slot::empty_slot;
use super::full_slot::full_slot;
use super::selection::Band;
use super::slot_drops::{block_step, clip_drop};
use super::slot_menu::slot_menu;
use super::{Cell, SessionUi};
use crate::controller::{Controller, Place};
use crate::gui::actions::{Action, SlotAction};
use crate::gui::{browser, dnd};

/// Show one slot cell with its menu. Give the action of a press that starts
/// in this frame (the launch area of a full slot, the stop mark of an empty slot, or a
/// slot that records) and the rectangle of the cell.
pub(super) fn slot_cell(
    ui: &mut Ui,
    controller: &Controller,
    track_model: &TrackModel,
    scene: usize,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) -> (Option<Action>, Rect) {
    let track = track_model.id;
    let cell = (track, scene);
    let rect = cell_rect(ui);
    let (shift, pressed) = ui.input(|i| (i.modifiers.shift, i.pointer.primary_pressed()));
    // A Shift press selects: it does not launch, record or make a clip.
    let selects = state.held != Some(cell)
        && state
            .band
            .map_or(shift && ui.input(|i| i.pointer.primary_down()), |b| b.shift);
    let selection = (state.selected_slot, state.anchor);
    let mut unused = Vec::new();
    let target = if selects { &mut unused } else { &mut *actions };
    let slot = controller.project().slot(track, scene);
    let (mut press, whole) = match slot {
        Some(slot) => full_slot(ui, controller, rect, cell, slot, state, target),
        None => empty_slot(ui, controller, rect, track_model, scene, state, target),
    };
    if selects {
        press = None;
        (state.selected_slot, state.anchor) = selection;
    }
    // A drag from the body of an empty slot, and a Shift press on any
    // slot, select a rectangle. The other parts act at the press.
    if pressed
        && whole.is_pointer_button_down_on()
        && (selects || (slot.is_none() && press.is_none()))
    {
        state.band = Some(Band {
            from: cell,
            shift: selects,
            drag: false,
        });
    }
    if let Some(from) = dnd::take::<Cell>(&whole) {
        let copy = ui.input(|input| input.modifiers.command);
        match (state.block_with(*from), block_step(controller, *from, cell)) {
            (Some((tracks, rows)), Some(step)) => {
                actions.push(SlotAction::MoveBlock(tracks, rows, step, copy).into());
            }
            _ => {
                actions.push(SlotAction::Move(*from, cell, copy).into());
                state.select(cell);
            }
        }
    }
    if whole.dnd_hover_payload::<Cell>().is_some() {
        drop_frame(ui, rect);
    }
    clip_drop(ui, controller, &whole, track_model, scene, actions);
    browser::accept_drop(ui, &whole, controller, Place::Slot(track, scene), actions);
    // A device dropped on a slot goes to the end of the device chain of its track.
    dnd::device_target(
        ui,
        &whole,
        controller,
        ChainRef::Channel(ChannelTarget::Track(track)),
        None,
        actions,
    );
    whole.context_menu(|ui| slot_menu(ui, controller, track_model, scene, state, actions));
    (press, rect)
}
