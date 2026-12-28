//! The rectangle of a cell and how it looks: the plate, the marks and the texts.

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Ui, vec2};
use sounder_engine::LaneStatus;
use sounder_model::SlotState;

use super::repeat::free_part;
use crate::controller::Controller;
use crate::gui::small_font;
use crate::gui::theme::Palette;

/// The width of a slot cell in points. Eight track columns and the scene
/// column fit a window of 1400 points with the browser open, and the track
/// header keeps room for the start of the name.
pub(super) const CELL_WIDTH: f32 = 120.0;

/// The height of a slot cell in points: the clip name, then the length and the
/// note or step picture side by side, then the progress line. Eight lines and the
/// stop buttons fit a window of 1400 × 860 points with the detail area open.
pub(super) const CELL_HEIGHT: f32 = 30.0;

/// The height of the first text line of a cell (the name).
const NAME_HEIGHT: f32 = 15.0;

/// The height of the small second text line of a cell (the length).
const INFO_HEIGHT: f32 = 11.0;

/// The width of the length text of a full cell. The picture starts after it, at a
/// place that does not depend on the text.
pub(super) const LENGTH_WIDTH: f32 = 52.0;

/// The height of the progress line at the bottom of a cell.
const PROGRESS_HEIGHT: f32 = 2.0;

/// The width of the launch area of a cell in points: the word "Audio" fits under the mark.
const LAUNCH_WIDTH: f32 = 28.0;

/// The corner radius of a cell in points.
pub(super) const CORNER: f32 = 3.0;

/// The inner margin of the texts and the picture of a cell in points.
pub(super) const MARGIN: f32 = 4.0;

/// The width of the border of a selected slot in points.
pub(super) const SELECTED_WIDTH: f32 = 2.0;

/// The look of a cell: the fill and the border.
#[derive(Debug, Clone, Copy)]
pub(super) struct Plate {
    pub(super) fill: Color32,
    pub(super) stroke: Stroke,
}

impl Plate {
    /// A dim plate with a thin border: an empty slot, a free row, a stop
    /// button. It is lighter under the pointer.
    pub(super) fn empty(ui: &Ui, hovered: bool) -> Self {
        let visuals = ui.visuals();
        let fill = if hovered {
            visuals.widgets.hovered.weak_bg_fill
        } else {
            visuals.faint_bg_color
        };
        Self {
            fill,
            stroke: visuals.widgets.noninteractive.bg_stroke,
        }
    }

    /// A plate in the clip or state color. It has a border in the text color
    /// under the pointer.
    pub(super) fn full(palette: &Palette, fill: Color32, hovered: bool) -> Self {
        let stroke = if hovered {
            palette.stroke(1.0, palette.cell_text.gamma_multiply(0.5))
        } else {
            Stroke::NONE
        };
        Self { fill, stroke }
    }
}

/// Allocate the rectangle of one cell: all cells have the same size.
pub(super) fn cell_rect(ui: &mut Ui) -> Rect {
    ui.allocate_exact_size(vec2(CELL_WIDTH, CELL_HEIGHT), Sense::hover())
        .0
}

/// Split a cell into the launch area on the left and the body.
pub(super) fn cell_parts(rect: Rect) -> (Rect, Rect) {
    let split = rect.left() + LAUNCH_WIDTH;
    (
        Rect::from_min_max(rect.min, Pos2::new(split, rect.bottom())),
        Rect::from_min_max(Pos2::new(split, rect.top()), rect.max),
    )
}

/// Give the area of the first text line of a cell body (the name).
pub(super) fn text_area(body: Rect) -> Rect {
    Rect::from_min_size(
        Pos2::new(body.left() + MARGIN, body.top() + 1.0),
        vec2(body.width() - 2.0 * MARGIN, NAME_HEIGHT),
    )
}

/// Give the area of the small second text line of a cell body (the length).
pub(super) fn info_area(body: Rect) -> Rect {
    Rect::from_min_size(
        text_area(body).left_bottom(),
        vec2(body.width() - 2.0 * MARGIN, INFO_HEIGHT),
    )
}

/// Give the area of the note or step picture of a cell body, right of the length.
pub(super) fn picture_area(body: Rect) -> Rect {
    let info = free_part(info_area(body)).shrink2(vec2(0.0, 1.5));
    info.with_min_x(info.left() + LENGTH_WIDTH)
}

/// Paint the thin progress line at the bottom of a cell body, `part` from 0 to 1.
pub(super) fn paint_progress(ui: &Ui, body: Rect, part: f32, color: Color32) {
    let line = Rect::from_min_size(
        Pos2::new(body.left() + MARGIN, body.bottom() - PROGRESS_HEIGHT - 1.0),
        vec2((body.width() - 2.0 * MARGIN) * part, PROGRESS_HEIGHT),
    );
    ui.painter().rect_filled(line, 0.0, color);
}

/// Paint the plate of a cell.
pub(super) fn paint_plate(painter: &egui::Painter, rect: Rect, plate: Plate) {
    painter.rect(
        rect,
        CORNER,
        plate.fill,
        plate.stroke,
        egui::StrokeKind::Inside,
    );
}

/// Paint a cell: the plate, a thin line between the launch area and the
/// body, and `mark` in the middle of the launch area. Full slots, empty
/// slots and scene buttons use it, so they line up.
pub(super) fn paint_cell(ui: &Ui, rect: Rect, plate: Plate, mark: &str, mark_color: Color32) {
    paint_plate(ui.painter(), rect, plate);
    paint_mark(ui, rect, mark, mark_color);
}

/// Paint the parts of [`paint_cell`] that are over the plate.
pub(super) fn paint_mark(ui: &Ui, rect: Rect, mark: &str, mark_color: Color32) {
    let (launch, _) = cell_parts(rect);
    paint_mark_at(ui, launch, launch.center(), mark, mark_color);
}

/// Paint the state mark of a full slot and under it the kind of its clip, in the
/// two text lines of the body.
pub(super) fn paint_kind(ui: &Ui, rect: Rect, mark: &str, kind: &str, ink: Color32) {
    let (launch, body) = cell_parts(rect);
    let at = |line: Rect| Pos2::new(launch.center().x, line.center().y);
    paint_mark_at(ui, launch, at(text_area(body)), mark, ink);
    ui.painter().text(
        at(info_area(body)),
        egui::Align2::CENTER_CENTER,
        kind,
        small_font(ui.style()),
        ink,
    );
}

/// Paint the line at the right of a launch area, and `mark` with its middle at `at`.
fn paint_mark_at(ui: &Ui, launch: Rect, at: Pos2, mark: &str, mark_color: Color32) {
    let painter = ui.painter();
    painter.vline(
        launch.right(),
        launch.y_range().shrink(MARGIN),
        Stroke::new(1.0, Palette::of_ui(ui).cell_text.gamma_multiply(0.3)),
    );
    painter.text(
        at,
        egui::Align2::CENTER_CENTER,
        mark,
        egui::TextStyle::Button.resolve(ui.style()),
        mark_color,
    );
}

/// Give the part of a wait from `from` to `to` (ticks) that is over at `now`.
/// A wait with no length is full.
fn wait_part(from: f64, to: f64, now: f64) -> f32 {
    if to <= from {
        return 1.0;
    }
    ((now - from) / (to - from)).clamp(0.0, 1.0) as f32
}

/// Paint the rest of the wait of a queued cell in the color of a stopped
/// cell: the queued color grows from the left and is full at the launch tick.
pub(super) fn paint_wait(ui: &Ui, controller: &Controller, rect: Rect, lane: Option<LaneStatus>) {
    let Some(lane) = lane.filter(|_| controller.settings().playing) else {
        return;
    };
    let part = wait_part(lane.queued_at, lane.fires_at, controller.play_position());
    let rest = rect.with_min_x(rect.left() + rect.width() * part);
    if rest.is_positive() {
        let color = Palette::of_ui(ui).cell_stopped;
        ui.painter().rect_filled(rest, CORNER, color);
    }
}

/// Give the color of the mark of an empty cell: weak, strong under the pointer.
pub(super) fn mark_color(ui: &Ui, hovered: bool) -> Color32 {
    if hovered {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    }
}

/// Give a layout job of `text` in the button font.
pub(super) fn plain_job(ui: &Ui, text: &str, color: Color32) -> egui::text::LayoutJob {
    egui::text::LayoutJob::simple_singleline(
        text.to_owned(),
        egui::TextStyle::Button.resolve(ui.style()),
        color,
    )
}

/// Give a layout job of `text` in the small font.
pub(super) fn small_job(ui: &Ui, text: &str, color: Color32) -> egui::text::LayoutJob {
    egui::text::LayoutJob::simple_singleline(text.to_owned(), small_font(ui.style()), color)
}

/// Paint `job` at the left of `area`, in the middle of its height. A text
/// that is too wide ends with "…".
pub(super) fn paint_text(ui: &Ui, area: Rect, mut job: egui::text::LayoutJob) {
    job.wrap = egui::text::TextWrapping::truncate_at_width(area.width());
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
    let at = Pos2::new(area.left(), area.center().y - galley.size().y / 2.0);
    ui.painter().galley(at, galley, Color32::PLACEHOLDER);
}

/// Paint the frame of a drop target on a cell.
pub(super) fn drop_frame(ui: &Ui, rect: Rect) {
    ui.painter().rect_stroke(
        rect,
        CORNER,
        Stroke::new(2.0, Palette::of_ui(ui).drop),
        egui::StrokeKind::Inside,
    );
}

/// Give the state mark of a clip slot.
pub(super) fn state_mark(state: SlotState) -> &'static str {
    match state {
        SlotState::Empty => "",
        SlotState::Stopped => "▷",
        SlotState::Queued => "◌",
        SlotState::Playing => "▶",
        SlotState::Stopping => "■",
        SlotState::Recording => "●",
    }
}

/// Give the cell color of a slot state, or `None` for the default color.
///
/// A queued cell fills up with its color to the start (see [`paint_wait`]).
pub(super) fn slot_fill(palette: &Palette, state: SlotState) -> Option<Color32> {
    match state {
        SlotState::Empty => None,
        SlotState::Stopped => Some(palette.cell_stopped),
        SlotState::Queued => Some(palette.cell_queued),
        SlotState::Playing => Some(palette.cell_playing),
        SlotState::Stopping => Some(palette.cell_stopping),
        SlotState::Recording => Some(palette.cell_recording),
    }
}

#[cfg(test)]
mod tests;
