//! The cell of a control: its size, its name and its contents.

use eframe::egui::{self, Align, Layout, Response, RichText, Sense, Ui, UiBuilder};
use sounder_ui::knob::{self, KNOB_CELL};

/// The space between two knob cells of a row in points.
pub(super) const CELL_GAP: f32 = 4.0;

/// Give the size of a knob cell of `scale` that takes `span` knob columns.
pub(super) fn cell_size(span: usize, scale: f32) -> egui::Vec2 {
    let span = span.max(1) as f32;
    let cell = KNOB_CELL * scale;
    egui::vec2(cell.x * span + CELL_GAP * (span - 1.0), cell.y)
}

/// Show a knob cell of `size` with a name (if not empty) and the contents
/// below it. Give the response of the contents.
pub(super) fn cell(
    ui: &mut Ui,
    size: egui::Vec2,
    name: &str,
    contents: impl FnOnce(&mut Ui) -> Response,
) -> Response {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Center)),
        |ui| {
            if !name.is_empty() {
                let font = knob::name_font(ui, name, size.x);
                ui.add(egui::Label::new(RichText::new(name).font(font)).truncate());
                ui.add_space(6.0);
            }
            contents(ui)
        },
    )
    .inner
}
