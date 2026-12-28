//! The length of a line under its name.

use eframe::egui::{self, Rect, Response, Sense, Ui, vec2};

use super::cell_paint::{CORNER, MARGIN, info_area, paint_text, small_job};
use super::cell_text::bars_text;
use super::line_items::line_length_items;
use super::scene_cell::Line;
use crate::gui::actions::Action;
use crate::gui::info::Hint;

/// The width of the length of a line. The state of the order starts after it.
pub(super) const LINE_LENGTH_WIDTH: f32 = 60.0;

/// Show the length and the repeats of a line under its name in the cell body `body`: weak for the
/// length of the longest clip, strong for a length that the user set. A click opens the lengths.
pub(super) fn line_length(
    ui: &Ui,
    line: Line<'_>,
    body: Rect,
    actions: &mut Vec<Action>,
) -> Response {
    let area = info_area(body);
    let area = area.with_max_x(area.left() + LINE_LENGTH_WIDTH - 4.0);
    let set = line.model.fixed_bars().is_some();
    let mut text = bars_text(f64::from(line.controller.line_bars(line.scene)), 4);
    let repeats = line.model.repeat_count();
    if repeats > 1 {
        text.push_str(&format!(" ×{repeats}"));
    }
    let length = ui
        .interact(
            area.expand2(vec2(MARGIN - 1.0, 1.0)),
            egui::Id::unique(("session scene length", line.scene)),
            Sense::click(),
        )
        .hint_with(|| length_hint(&text, set, repeats));
    length.widget_info(|| {
        let label = format!("Line length {text}");
        egui::WidgetInfo::labeled(egui::Role::Button, true, label)
    });
    let color = if set || length.hovered() {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color()
    };
    if length.hovered() {
        let stroke = ui.visuals().widgets.hovered.bg_stroke;
        ui.painter()
            .rect_stroke(length.rect, CORNER, stroke, egui::StrokeKind::Inside);
    }
    paint_text(ui, area, small_job(ui, &text, color));
    egui::Popup::menu(&length).show(|ui| line_length_items(ui, line, actions));
    length
}

/// Tell where the length `text` comes from and what it does. `set` tells if the user set it.
fn length_hint(text: &str, set: bool, repeats: u32) -> String {
    let from = if set {
        "You set it."
    } else {
        "It is the length of the longest clip."
    };
    format!(
        "Length of the line: {text}. {from} New clips and recordings get this length. \
         A longer clip keeps its own length. In order and in the song the line plays \
         {repeats} times. Click to change it."
    )
}
