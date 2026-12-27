//! The fonts of painted labels and the width of a button.

use eframe::egui::{self, Color32, Ui};

/// Give the width of a button with `text` in points.
pub(super) fn button_width(ui: &Ui, text: &str, style: egui::TextStyle) -> f32 {
    let font = style.resolve(ui.style());
    let galley = (ui.painter()).layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    galley.size().x + 2.0 * ui.spacing().button_padding.x
}

/// Give the font of small painted labels: the size of the `Small` text
/// style, so that "Larger text" makes the labels larger too.
pub(super) fn small_font(style: &egui::Style) -> egui::FontId {
    egui::TextStyle::Small.resolve(style)
}

/// Give the font of painted labels and values: one point larger than the
/// `Small` text style (10 points at the default text size).
pub(super) fn label_font(style: &egui::Style) -> egui::FontId {
    egui::FontId::proportional(small_font(style).size + 1.0)
}

/// Give the monospace font of painted labels and values (see [`label_font`]).
pub(super) fn label_mono(style: &egui::Style) -> egui::FontId {
    egui::FontId::monospace(label_font(style).size)
}

/// Give the monospace font of small painted labels (see [`small_font`]).
pub(super) fn small_mono(style: &egui::Style) -> egui::FontId {
    egui::FontId::monospace(small_font(style).size)
}
