//! A slot with a clip.

use eframe::egui::{self, Pos2, Rect, Response, Sense, Ui};
use sounder_model::SlotState;

use super::cell_paint::{
    CORNER, LENGTH_WIDTH, Plate, SELECTED_WIDTH, cell_parts, info_area, paint_kind, paint_plate,
    paint_progress, paint_text, paint_wait, picture_area, slot_fill, small_job, state_mark,
    text_area,
};
use super::cell_text::{
    kind_text, launch_hover, slot_hover, slot_label, slot_length_text, slot_name,
};
use super::repeat::{free_part, repeat_button};
use super::slot_menu::END_OVERDUB_HINT;
use super::{Cell, SessionUi};
use crate::controller::{ClipRef, Controller};
use crate::gui::actions::{Action, ShowAction, SlotAction};
use crate::gui::info::Hint;
use crate::gui::theme::Palette;
use crate::gui::{audio_panel, drums};

/// The width of the overdub mark (●) of a MIDI clip that gets notes.
const OVERDUB_WIDTH: f32 = 18.0;

/// Show a full slot in `rect`: the launch area with the state mark, the
/// body with the clip name and the note or step picture. Give the action of
/// a press on the launch area and the response of the whole cell.
#[allow(clippy::too_many_arguments)]
pub(super) fn full_slot(
    ui: &mut Ui,
    controller: &Controller,
    rect: Rect,
    cell: Cell,
    slot: &sounder_model::SlotModel,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) -> (Option<Action>, Response) {
    let (track, scene) = cell;
    let slot_state = controller.slot_state(track, scene);
    let (launch_rect, body) = cell_parts(rect);
    let id = egui::Id::unique(("session slot", track.0, scene));
    let launch = ui
        .interact(launch_rect, id.with("launch"), Sense::click_and_drag())
        .hint_with(|| launch_hover(slot.mode, slot_state));
    let name = ui.interact(body, id.with("name"), Sense::click_and_drag());
    launch.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Button, true, state_mark(slot_state))
    });
    name.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, slot_name(slot)));
    // The render state only for the slot under the pointer.
    let render = slot
        .clip
        .audio()
        .filter(|_| name.hovered())
        .map(|audio| audio_panel::render_state(controller, ClipRef::Slot(track, scene), audio))
        .unwrap_or_default();
    let name = name.hint_with(|| {
        let length = slot_length_text(controller, cell, slot);
        slot_hover(slot, &length, slot_state, render)
    });
    let palette = Palette::of_ui(ui);
    let fill = match (slot_state, slot.color) {
        (SlotState::Stopped, Some(color)) => palette.clip_fill(color),
        _ => slot_fill(&palette, slot_state).unwrap_or(palette.cell_stopped),
    };
    let mut plate = Plate::full(&palette, fill, launch.hovered() || name.hovered());
    if state.is_selected(cell) {
        plate.stroke = palette.stroke(SELECTED_WIDTH, palette.selected);
    }
    paint_plate(ui.painter(), rect, plate);
    if slot_state == SlotState::Queued {
        paint_wait(ui, controller, rect, controller.lane_status(track));
    }
    let mark = state_mark(slot_state);
    paint_kind(ui, rect, mark, kind_text(&slot.clip), palette.cell_text);
    paint_text(
        ui,
        text_area(body),
        slot_label(slot, ui.style(), palette.cell_text),
    );
    let length = slot_length_text(controller, cell, slot);
    let ink = palette.cell_text.gamma_multiply(0.8);
    let place = free_part(info_area(body));
    let place = if slot.clip.midi().is_some() {
        place.with_max_x(place.left() + LENGTH_WIDTH - 2.0)
    } else {
        place
    };
    paint_text(ui, place, small_job(ui, &length, ink));
    if matches!(slot_state, SlotState::Playing | SlotState::Stopping) {
        let clip = ClipRef::Slot(track, scene);
        let ticks =
            controller.slot_bars(track, scene).unwrap_or(0.0) * controller.line_bar_ticks(scene);
        if let Some(at) = controller.clip_play_position(clip).filter(|_| ticks > 0.0) {
            let part = (at / ticks).clamp(0.0, 1.0) as f32;
            paint_progress(ui, body, part, palette.cell_text);
        }
    }
    if let sounder_model::SlotClip::Midi(midi) = &slot.clip {
        let pads = controller.pad_notes(track);
        drums::clip_picture(
            ui.painter(),
            picture_area(body),
            midi,
            pads.as_ref(),
            palette.cell_text.gamma_multiply(0.45),
        );
    }
    // The overdub mark needs the right end of the slot.
    let overdub = controller.clip_overdub() == Some(cell);
    let repeat =
        (!overdub).then(|| repeat_button(ui, controller, (body, cell), slot, state, actions));
    if name.double_clicked() {
        actions.push(ShowAction::Editor(ClipRef::Slot(track, scene)).into());
    } else if name.clicked() {
        state.select(cell);
        actions.push(ShowAction::Clip(ClipRef::Slot(track, scene)).into());
    }
    // A Shift drag selects a rectangle, the clip stays.
    if !state.band.is_some_and(|band| band.shift) {
        name.dnd_set_drag_payload(cell);
    }
    let press = launch
        .is_pointer_button_down_on()
        .then_some(Action::Slot(SlotAction::Press(track, scene)));
    let mut whole = launch.union(name);
    if let Some(repeat) = repeat {
        whole = whole.union(repeat);
    }
    if overdub {
        whole = whole.union(overdub_mark(ui, body, cell, actions));
    }
    (press, whole)
}

/// Show the overdub mark at the right end of the body of the MIDI clip that gets the
/// notes of the keys. A click ends the overdub. Give the response of the mark.
fn overdub_mark(ui: &Ui, body: Rect, cell: Cell, actions: &mut Vec<Action>) -> Response {
    let area = Rect::from_min_max(
        Pos2::new(body.right() - OVERDUB_WIDTH, body.top()),
        body.max,
    )
    .shrink(1.0);
    let id = egui::Id::unique(("session slot overdub", cell.0.0, cell.1));
    let mark = ui.interact(area, id, Sense::click()).hint(END_OVERDUB_HINT);
    mark.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, true, "● Overdub clip")
    });
    let palette = Palette::of_ui(ui);
    ui.painter().rect_filled(area, CORNER, palette.record);
    if mark.hovered() {
        let stroke = ui.visuals().widgets.hovered.fg_stroke;
        ui.painter()
            .rect_stroke(area, CORNER, stroke, egui::StrokeKind::Inside);
    }
    ui.painter().text(
        area.center(),
        egui::Align2::CENTER_CENTER,
        "●",
        egui::TextStyle::Button.resolve(ui.style()),
        palette.cell_text,
    );
    if mark.clicked() {
        actions.push(SlotAction::Overdub(cell.0, cell.1).into());
    }
    mark
}
