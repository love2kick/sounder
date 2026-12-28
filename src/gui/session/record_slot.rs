//! An empty slot that records or waits for its recording.

use eframe::egui::{self, Rect, Response, Sense, Ui};
use sounder_model::SlotState;

use super::cell_paint::{
    Plate, SELECTED_WIDTH, cell_parts, info_area, paint_mark, paint_plate, paint_progress,
    paint_text, paint_wait, plain_job, slot_fill, small_job, text_area,
};
use super::cell_text::RecordText;
use super::slot_cell::Slot;
use crate::gui::actions::{Action, SlotAction};
use crate::gui::info::Hint;
use crate::gui::theme::Palette;

/// Show an empty slot that records or waits for it: the state, what a click does, and
/// the part that is over. The whole cell is one button.
pub(super) fn record_slot(
    ui: &Ui,
    at: Slot<'_>,
    rect: Rect,
    text: &RecordText,
    selected: bool,
) -> (Option<Action>, Response) {
    let (_, body) = cell_parts(rect);
    let id = at.id().with("record");
    let whole = ui.interact(rect, id, Sense::click_and_drag()).hint(
        "A click ends the recording at the next bar, or cancels it before its start. \
         Delete cancels it at any time. The notes that you play go only into this slot.",
    );
    whole.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text.state));
    let slot_state = at.state();
    let palette = Palette::of_ui(ui);
    let fill = slot_fill(&palette, slot_state).unwrap_or(palette.cell_recording);
    let mut plate = Plate::full(&palette, fill, whole.hovered());
    if selected {
        plate.stroke = palette.stroke(SELECTED_WIDTH, palette.selected);
    }
    paint_plate(ui.painter(), rect, plate);
    if slot_state == SlotState::Queued {
        paint_wait(
            ui,
            at.controller,
            rect,
            at.controller.lane_status(at.track.id),
        );
    }
    let ink = palette.cell_text;
    paint_mark(ui, rect, "■", ink);
    paint_text(ui, text_area(body), plain_job(ui, &text.state, ink));
    let click = small_job(ui, text.click, ink.gamma_multiply(0.8));
    paint_text(ui, info_area(body), click);
    if let Some(part) = text.part {
        paint_progress(ui, body, part, ink);
    }
    let press = whole
        .is_pointer_button_down_on()
        .then_some(Action::Slot(SlotAction::Press(at.track.id, at.scene)));
    (press, whole)
}
