//! A slot without a clip: the stop mark, the button that fills it, and a recording.

use eframe::egui::{self, Rect, Response, Sense, Ui, vec2};
use sounder_model::{SlotState, TrackModel};

use super::cell_paint::{
    CORNER, MARGIN, Plate, SELECTED_WIDTH, cell_parts, info_area, mark_color, paint_mark,
    paint_plate, paint_progress, paint_text, paint_wait, plain_job, slot_fill, small_job,
    text_area,
};
use super::cell_text::{RecordText, bars_text, record_text};
use super::edits::new_clip;
use super::{Cell, SessionUi};
use crate::controller::Controller;
use crate::gui::actions::{Action, DialogAction, SceneAction, SlotAction};
use crate::gui::info::Hint;
use crate::gui::theme::Palette;

/// The width of the button "+ 4 bars" or "+ file…" at the right of an empty slot.
const ADD_WIDTH: f32 = 61.0;

/// The free space around the plate of this button, in points.
const ADD_GAP: f32 = 3.0;

/// The strength of the stop marks of the empty slots outside the selected line.
const FAINT: f32 = 0.55;

/// Show an empty slot in `rect`: the stop mark (■) in the launch area, and "Empty" in
/// the body. A click on the body selects the slot. Under the pointer and in the
/// selected slot, the right part of the body is the button that fills the slot
/// ("+ 4 bars" or "+ file…"). Give the action of a press on the stop mark and the
/// response of the whole cell.
#[allow(clippy::too_many_arguments)]
pub(super) fn empty_slot(
    ui: &mut Ui,
    controller: &Controller,
    rect: Rect,
    track_model: &TrackModel,
    scene: usize,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) -> (Option<Action>, Response) {
    let track = track_model.id;
    let cell = (track, scene);
    let slot_state = controller.slot_state(track, scene);
    if let Some(text) = record_text(controller, track, slot_state) {
        return record_slot(ui, controller, rect, cell, slot_state, &text, state);
    }
    let midi = track_model.is_midi();
    // A group has no clips of its own: its cells have only the stop mark.
    let group = track_model.routing.group;
    let (launch_rect, body) = cell_parts(rect);
    let id = egui::Id::unique(("session slot", track.0, scene));
    let stop = ui
        .interact(launch_rect, id.with("launch"), Sense::click_and_drag())
        .hint("Stop this track at the next grid step. It is silent then.");
    stop.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "■"));

    let split = body.right() - if group { 0.0 } else { ADD_WIDTH };
    let select = ui
        .interact(
            body.with_max_x(split),
            id.with("select"),
            Sense::click_and_drag(),
        )
        .hint(if group {
            "A group has no clips. Its tracks have them."
        } else if midi {
            "Empty. A click selects the cell: then ● of the transport bar (Ctrl+R) or R records \
             into it, and N makes a clip."
        } else {
            "Empty. A click selects the cell: then Ctrl+V pastes a clip and N loads a file."
        });
    let kind = if group { "" } else { "Empty" };
    select.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, kind));
    let add = (!group).then(|| add_button(ui, controller, body.with_min_x(split), id, midi, scene));

    let hovered = [Some(&stop), Some(&select), add.as_ref()]
        .into_iter()
        .flatten()
        .any(Response::hovered);
    let line = state
        .selected_slot
        .map_or(controller.selected_scene(), |(_, row)| row);
    let palette = Palette::of_ui(ui);
    let mut plate = Plate::empty(ui, hovered);
    if state.is_selected(cell) {
        plate.stroke = palette.stroke(SELECTED_WIDTH, palette.strong);
    }
    paint_plate(ui.painter(), rect, plate);
    let mark = mark_color(ui, stop.hovered());
    let mark = if hovered || line == scene {
        mark
    } else {
        mark.gamma_multiply(FAINT)
    };
    paint_mark(ui, rect, "■", mark);
    let ink = ui.visuals().weak_text_color();
    let word = middle(select.rect).with_max_x(select.rect.right() + ADD_GAP);
    paint_text(ui, word, small_job(ui, kind, ink));
    if let Some(add) = &add
        && (hovered || state.selected_slot == Some(cell))
    {
        paint_add(ui, add, &add_text(controller, midi, scene));
    }

    if select.clicked() {
        state.select(cell);
        if scene < controller.project().scenes().len() {
            actions.push(SceneAction::Select(scene).into());
        }
    }
    if add.as_ref().is_some_and(Response::clicked) {
        if midi {
            new_clip(cell, state, actions);
        } else {
            state.select(cell);
            actions.push(DialogAction::Slot(track, scene).into());
        }
    }
    let press = stop
        .is_pointer_button_down_on()
        .then_some(Action::Slot(SlotAction::Press(track, scene)));
    let whole = stop.union(select);
    let whole = add.into_iter().fold(whole, |whole, add| whole.union(add));
    (press, whole)
}

/// Give the text of the button that fills an empty slot.
fn add_text(controller: &Controller, midi: bool, scene: usize) -> String {
    if midi {
        format!("+ {}", bars_text(f64::from(controller.line_bars(scene)), 4))
    } else {
        "+ file…".to_owned()
    }
}

/// Make the button that fills an empty slot. `id` is the ID of the slot.
fn add_button(
    ui: &Ui,
    controller: &Controller,
    area: Rect,
    id: egui::Id,
    midi: bool,
    scene: usize,
) -> Response {
    let add = ui
        .interact(area, id.with("add"), Sense::click_and_drag())
        .hint_with(|| {
            if midi {
                let length = bars_text(f64::from(controller.line_bars(scene)), 4);
                format!(
                    "Make an empty clip of {length} and open it (N). A click on the length under \
                     the name of the line changes the length."
                )
            } else {
                "Load an audio file or a MIDI file (N). You can also drop a sample from the \
                 browser or the file manager here."
                    .to_owned()
            }
        });
    add.widget_info(|| {
        let text = add_text(controller, midi, scene);
        egui::WidgetInfo::labeled(egui::Role::Button, true, text)
    });
    add
}

/// Paint the button that fills an empty slot. Its plate shows where a click makes a
/// clip and where it only selects.
fn paint_add(ui: &Ui, add: &Response, text: &str) {
    let visuals = &ui.visuals().widgets;
    let look = if add.hovered() {
        &visuals.hovered
    } else {
        &visuals.inactive
    };
    let area = add.rect.shrink(ADD_GAP);
    ui.painter().rect_filled(area, CORNER, look.weak_bg_fill);
    let job = small_job(ui, text, look.text_color());
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let at = area.center() - galley.size() / 2.0;
    ui.painter().galley(at, galley, look.text_color());
}

/// Give the area of one text line in the middle of the height of a cell part.
fn middle(area: Rect) -> Rect {
    area.shrink2(vec2(MARGIN, 0.0))
}

/// Show an empty slot that records or waits for it: the state, what a click does, and
/// the part that is over. The whole cell is one button.
fn record_slot(
    ui: &Ui,
    controller: &Controller,
    rect: Rect,
    cell: Cell,
    slot_state: SlotState,
    text: &RecordText,
    state: &SessionUi,
) -> (Option<Action>, Response) {
    let (_, body) = cell_parts(rect);
    let id = egui::Id::unique(("session slot", cell.0.0, cell.1)).with("record");
    let whole = ui.interact(rect, id, Sense::click_and_drag()).hint(
        "A click ends the recording at the next bar, or cancels it before its start. \
         Delete cancels it at any time. The notes that you play go only into this slot.",
    );
    whole.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text.state));
    let palette = Palette::of_ui(ui);
    let fill = slot_fill(&palette, slot_state).unwrap_or(palette.cell_recording);
    let mut plate = Plate::full(&palette, fill, whole.hovered());
    if state.is_selected(cell) {
        plate.stroke = palette.stroke(SELECTED_WIDTH, palette.selected);
    }
    paint_plate(ui.painter(), rect, plate);
    if slot_state == SlotState::Queued {
        paint_wait(ui, controller, rect, controller.lane_status(cell.0));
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
        .then_some(Action::Slot(SlotAction::Press(cell.0, cell.1)));
    (press, whole)
}
