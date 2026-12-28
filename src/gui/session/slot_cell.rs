//! One slot of the grid: its presses, its drops and its menu.

use eframe::egui::{Id, Rect, Ui};
use sounder_model::{SlotModel, SlotState, TrackModel};

use super::cell_paint::cell_rect;
use super::empty_slot::empty_slot;
use super::full_slot::{FullSlot, full_slot};
use super::slot_drops::slot_drops;
use super::slot_menu::slot_menu;
use super::{Cell, SessionUi};
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::Action;

/// A slot of the grid.
#[derive(Clone, Copy)]
pub(super) struct Slot<'a> {
    pub(super) controller: &'a Controller,
    pub(super) track: &'a TrackModel,
    /// The scene index. It can be a free row under the last scene.
    pub(super) scene: usize,
}

impl<'a> Slot<'a> {
    pub(super) fn cell(self) -> Cell {
        (self.track.id, self.scene)
    }

    /// The clip of the slot for the actions, also if the slot is empty now.
    pub(super) fn clip_ref(self) -> ClipRef {
        ClipRef::Slot(self.track.id, self.scene)
    }

    /// The clip with its launch settings, or `None` for an empty slot.
    pub(super) fn model(self) -> Option<&'a SlotModel> {
        self.controller.project().slot(self.track.id, self.scene)
    }

    /// What the engine does with the slot now.
    pub(super) fn state(self) -> SlotState {
        self.controller.slot_state(self.track.id, self.scene)
    }

    /// The base of the IDs of the parts of the cell.
    pub(super) fn id(self) -> Id {
        Id::unique(("session slot", self.track.id.0, self.scene))
    }
}

/// Show one slot cell with its menu. Give the action of a press that starts
/// in this frame (the launch area of a full slot, the stop mark of an empty slot, or a
/// slot that records) and the rectangle of the cell.
pub(super) fn slot_cell(
    ui: &mut Ui,
    at: Slot<'_>,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) -> (Option<Action>, Rect) {
    let cell = at.cell();
    let rect = cell_rect(ui);
    // A Shift press selects: it does not launch, record or make a clip.
    let selects = !state.presses.holds(cell) && state.selection.takes_press(ui);
    let ends = state.selection.ends();
    let mut unused = Vec::new();
    let target = if selects { &mut unused } else { &mut *actions };
    let model = at.model();
    let (mut press, whole) = match model {
        Some(slot) => full_slot(ui, &FullSlot::new(at, slot, rect), state, target),
        None => empty_slot(ui, at, rect, state, target),
    };
    if selects {
        press = None;
        state.selection.set_ends(ends);
    }
    // A drag from the body of an empty slot, and a Shift press on any
    // slot, select a rectangle. The other parts act at the press.
    if ui.input(|i| i.pointer.primary_pressed())
        && whole.is_pointer_button_down_on()
        && (selects || (model.is_none() && press.is_none()))
    {
        state.selection.start_band(cell, selects);
    }
    slot_drops(ui, at, (&whole, rect), state, actions);
    whole.context_menu(|ui| slot_menu(ui, at, state, actions));
    (press, rect)
}
