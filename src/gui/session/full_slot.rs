//! A slot with a clip.

use eframe::egui::{self, Pos2, Rect, Response, Sense, Ui};
use sounder_model::{SlotClip, SlotModel, SlotState};

use super::SessionUi;
use super::cell_paint::{
    CORNER, LENGTH_WIDTH, Plate, SELECTED_WIDTH, cell_parts, info_area, paint_kind, paint_plate,
    paint_progress, paint_text, paint_wait, picture_area, slot_fill, small_job, state_mark,
    text_area,
};
use super::cell_text::{
    kind_text, launch_hover, slot_hover, slot_label, slot_length_text, slot_name,
};
use super::repeat::{free_part, repeat_button};
use super::slot_cell::Slot;
use super::slot_menu::END_OVERDUB_HINT;
use crate::gui::actions::{Action, ShowAction, SlotAction};
use crate::gui::info::Hint;
use crate::gui::theme::Palette;
use crate::gui::{audio_panel, drums};

/// The width of the overdub mark (●) of a MIDI clip that gets notes.
const OVERDUB_WIDTH: f32 = 18.0;

/// A slot with a clip in its cell.
pub(super) struct FullSlot<'a> {
    pub(super) at: Slot<'a>,
    pub(super) model: &'a SlotModel,
    /// What the engine does with the clip in this frame.
    now: SlotState,
    /// The whole cell.
    rect: Rect,
    /// The launch area at the left of the cell.
    launch: Rect,
    /// The cell right of the launch area.
    pub(super) body: Rect,
}

impl<'a> FullSlot<'a> {
    /// Put the clip `model` of the slot `at` into the cell `rect`.
    pub(super) fn new(at: Slot<'a>, model: &'a SlotModel, rect: Rect) -> Self {
        let (launch, body) = cell_parts(rect);
        Self {
            at,
            model,
            now: at.state(),
            rect,
            launch,
            body,
        }
    }
}

/// Show a full slot: the launch area with the state mark, the
/// body with the clip name and the note or step picture. Give the action of
/// a press on the launch area and the response of the whole cell.
pub(super) fn full_slot(
    ui: &Ui,
    full: &FullSlot<'_>,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) -> (Option<Action>, Response) {
    let cell = full.at.cell();
    let (launch, name) = launch_and_name(ui, full);
    let palette = Palette::of_ui(ui);
    let plate = plate(full, &palette, launch.hovered() || name.hovered(), state);
    paint(ui, full, &palette, plate);
    // The overdub mark needs the right end of the slot.
    let overdub = full.at.controller.clip_overdub() == Some(cell);
    let repeat = (!overdub).then(|| repeat_button(ui, full, &state.selection, actions));
    if name.double_clicked() {
        actions.push(ShowAction::Editor(full.at.clip_ref()).into());
    } else if name.clicked() {
        state.selection.select(cell);
        actions.push(ShowAction::Clip(full.at.clip_ref()).into());
    }
    // A Shift drag selects a rectangle, the clip stays.
    if !state.selection.has_shift_band() {
        name.dnd_set_drag_payload(cell);
    }
    let press = launch
        .is_pointer_button_down_on()
        .then_some(Action::Slot(SlotAction::Press(cell.0, cell.1)));
    let mut whole = launch.union(name);
    if let Some(repeat) = repeat {
        whole = whole.union(repeat);
    }
    if overdub {
        whole = whole.union(overdub_mark(ui, full, actions));
    }
    (press, whole)
}

/// Make the launch area and the body of the cell with their hints.
fn launch_and_name(ui: &Ui, full: &FullSlot<'_>) -> (Response, Response) {
    let FullSlot { at, model, now, .. } = *full;
    let id = at.id();
    let launch = ui
        .interact(full.launch, id.with("launch"), Sense::click_and_drag())
        .hint_with(|| launch_hover(model.mode, now));
    let name = ui.interact(full.body, id.with("name"), Sense::click_and_drag());
    launch.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, state_mark(now)));
    name.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, slot_name(model)));
    // The render state only for the slot under the pointer.
    let render = model
        .clip
        .audio()
        .filter(|_| name.hovered())
        .map(|audio| audio_panel::render_state(at.controller, at.clip_ref(), audio))
        .unwrap_or_default();
    let name = name.hint_with(|| {
        let length = slot_length_text(at.controller, at.cell(), model);
        slot_hover(model, &length, now, render)
    });
    (launch, name)
}

/// The plate in the color of the state, or of the clip that stands. A selected slot has a border.
fn plate(full: &FullSlot<'_>, palette: &Palette, hovered: bool, state: &SessionUi) -> Plate {
    let fill = match (full.now, full.model.color) {
        (SlotState::Stopped, Some(color)) => palette.clip_fill(color),
        _ => slot_fill(palette, full.now).unwrap_or(palette.cell_stopped),
    };
    let mut plate = Plate::full(palette, fill, hovered);
    if state.selection.contains(full.at.cell()) {
        plate.stroke = palette.stroke(SELECTED_WIDTH, palette.selected);
    }
    plate
}

/// Paint the cell: the state, the texts, the play position and the notes.
fn paint(ui: &Ui, full: &FullSlot<'_>, palette: &Palette, plate: Plate) {
    let FullSlot { at, model, now, .. } = *full;
    let (rect, body) = (full.rect, full.body);
    paint_plate(ui.painter(), rect, plate);
    if now == SlotState::Queued {
        paint_wait(
            ui,
            at.controller,
            rect,
            at.controller.lane_status(at.track.id),
        );
    }
    let ink = palette.cell_text;
    paint_kind(ui, rect, state_mark(now), kind_text(&model.clip), ink);
    paint_text(ui, text_area(body), slot_label(model, ui.style(), ink));
    let length = slot_length_text(at.controller, at.cell(), model);
    let place = free_part(info_area(body));
    let place = if model.clip.midi().is_some() {
        place.with_max_x(place.left() + LENGTH_WIDTH - 2.0)
    } else {
        place
    };
    paint_text(ui, place, small_job(ui, &length, ink.gamma_multiply(0.8)));
    if matches!(now, SlotState::Playing | SlotState::Stopping)
        && let Some(part) = played_part(at)
    {
        paint_progress(ui, body, part, ink);
    }
    if let SlotClip::Midi(midi) = &model.clip {
        let pads = at.controller.pad_notes(at.track.id);
        let color = ink.gamma_multiply(0.45);
        drums::clip_picture(ui.painter(), picture_area(body), midi, pads.as_ref(), color);
    }
}

/// The part of the clip that played, from 0 to 1, or `None` without a position.
fn played_part(at: Slot<'_>) -> Option<f32> {
    let (track, scene) = at.cell();
    let bars = at.controller.slot_bars(track, scene).unwrap_or(0.0);
    let ticks = bars * at.controller.line_bar_ticks(scene);
    let position = at.controller.clip_play_position(at.clip_ref());
    let position = position.filter(|_| ticks > 0.0)?;
    Some((position / ticks).clamp(0.0, 1.0) as f32)
}

/// Show the overdub mark at the right end of the body of the MIDI clip that gets the
/// notes of the keys. A click ends the overdub. Give the response of the mark.
fn overdub_mark(ui: &Ui, full: &FullSlot<'_>, actions: &mut Vec<Action>) -> Response {
    let (body, cell) = (full.body, full.at.cell());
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
