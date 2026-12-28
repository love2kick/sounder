//! A slot without a clip: the stop mark and the button that fills it.

use eframe::egui::{self, Id, Rect, Response, Sense, Ui, vec2};

use super::SessionUi;
use super::cell_paint::{
    CORNER, MARGIN, Plate, SELECTED_WIDTH, cell_parts, mark_color, paint_mark, paint_plate,
    paint_text, small_job,
};
use super::cell_text::{bars_text, record_text};
use super::edits::new_clip;
use super::record_slot::record_slot;
use super::slot_cell::Slot;
use crate::gui::actions::{Action, DialogAction, SceneAction, SlotAction};
use crate::gui::info::Hint;
use crate::gui::theme::Palette;

/// The width of the button "+ 4 bars" or "+ file…" at the right of an empty slot.
const ADD_WIDTH: f32 = 61.0;

/// The free space around the plate of this button, in points.
const ADD_GAP: f32 = 3.0;

/// The strength of the stop marks of the empty slots outside the selected line.
const FAINT: f32 = 0.55;

/// The parts of an empty slot.
struct Parts {
    /// The stop mark in the launch area.
    stop: Response,
    /// The part of the body that selects the slot.
    select: Response,
    /// The button that fills the slot. A group has no clips of its own and no button.
    add: Option<Response>,
}

impl Parts {
    /// Make the parts of the slot `at` in the cell `rect`.
    fn new(ui: &Ui, at: Slot<'_>, rect: Rect) -> Self {
        let group = at.track.routing.group;
        let (launch_rect, body) = cell_parts(rect);
        let id = at.id();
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
            .hint(select_hint(at));
        select.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, word(at)));
        let add = (!group).then(|| add_button(ui, at, body.with_min_x(split), id));
        Self { stop, select, add }
    }

    /// Tell if the pointer is on a part.
    fn hovered(&self) -> bool {
        self.stop.hovered()
            || self.select.hovered()
            || self.add.as_ref().is_some_and(Response::hovered)
    }

    /// The response of the whole cell.
    fn whole(self) -> Response {
        let whole = self.stop.union(self.select);
        self.add
            .into_iter()
            .fold(whole, |whole, add| whole.union(add))
    }
}

/// What a click on the body of an empty slot does.
fn select_hint(at: Slot<'_>) -> &'static str {
    if at.track.routing.group {
        "A group has no clips. Its tracks have them."
    } else if at.track.is_midi() {
        "Empty. A click selects the cell: then ● of the transport bar (Ctrl+R) or R records \
         into it, and N makes a clip."
    } else {
        "Empty. A click selects the cell: then Ctrl+V pastes a clip and N loads a file."
    }
}

/// The word in an empty slot. The cells of a group have only the stop mark.
fn word(at: Slot<'_>) -> &'static str {
    if at.track.routing.group { "" } else { "Empty" }
}

/// Show an empty slot in `rect`: the stop mark (■) in the launch area, and "Empty" in
/// the body. A click on the body selects the slot. Under the pointer and in the
/// selected slot, the right part of the body is the button that fills the slot
/// ("+ 4 bars" or "+ file…"). Give the action of a press on the stop mark and the
/// response of the whole cell.
pub(super) fn empty_slot(
    ui: &Ui,
    at: Slot<'_>,
    rect: Rect,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) -> (Option<Action>, Response) {
    let (track, scene) = at.cell();
    let selected = state.selection.contains(at.cell());
    if let Some(text) = record_text(at.controller, track, at.state()) {
        return record_slot(ui, at, rect, &text, selected);
    }
    let parts = Parts::new(ui, at, rect);
    paint(ui, at, rect, &parts, state);
    if parts.select.clicked() {
        state.selection.select(at.cell());
        if scene < at.controller.project().scenes().len() {
            actions.push(SceneAction::Select(scene).into());
        }
    }
    if parts.add.as_ref().is_some_and(Response::clicked) {
        if at.track.is_midi() {
            new_clip(at.cell(), &mut state.selection, actions);
        } else {
            state.selection.select(at.cell());
            actions.push(DialogAction::Slot(track, scene).into());
        }
    }
    let press = parts
        .stop
        .is_pointer_button_down_on()
        .then_some(Action::Slot(SlotAction::Press(track, scene)));
    (press, parts.whole())
}

/// Paint an empty slot. The stop marks of the selected line are stronger.
fn paint(ui: &Ui, at: Slot<'_>, rect: Rect, parts: &Parts, state: &SessionUi) {
    let hovered = parts.hovered();
    let selected = state.selection.slot();
    let line = selected.map_or(at.controller.selected_scene(), |(_, row)| row);
    let mut plate = Plate::empty(ui, hovered);
    if state.selection.contains(at.cell()) {
        let palette = Palette::of_ui(ui);
        plate.stroke = palette.stroke(SELECTED_WIDTH, palette.strong);
    }
    paint_plate(ui.painter(), rect, plate);
    let mark = mark_color(ui, parts.stop.hovered());
    let mark = if hovered || line == at.scene {
        mark
    } else {
        mark.gamma_multiply(FAINT)
    };
    paint_mark(ui, rect, "■", mark);
    let ink = ui.visuals().weak_text_color();
    let free = parts.select.rect;
    let place = middle(free).with_max_x(free.right() + ADD_GAP);
    paint_text(ui, place, small_job(ui, word(at), ink));
    if let Some(add) = &parts.add
        && (hovered || selected == Some(at.cell()))
    {
        paint_add(ui, add, &add_text(at));
    }
}

/// Give the text of the button that fills an empty slot.
fn add_text(at: Slot<'_>) -> String {
    if at.track.is_midi() {
        format!("+ {}", line_text(at))
    } else {
        "+ file…".to_owned()
    }
}

/// The length of the line of a slot.
fn line_text(at: Slot<'_>) -> String {
    bars_text(f64::from(at.controller.line_bars(at.scene)), 4)
}

/// Make the button that fills an empty slot. `id` is the ID of the slot.
fn add_button(ui: &Ui, at: Slot<'_>, area: Rect, id: Id) -> Response {
    let add = ui
        .interact(area, id.with("add"), Sense::click_and_drag())
        .hint_with(|| {
            if at.track.is_midi() {
                let length = line_text(at);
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
    add.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, add_text(at)));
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
