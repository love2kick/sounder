//! The loudness of the output next to the history of the limiter.

use eframe::egui::{self, Align, Layout, Ui, vec2};
use sounder_engine::Loudness;
use sounder_ui::cell;

use crate::gui::curves::lufs_text;
use crate::gui::info::Hint;

/// The width of the values in points.
pub(super) const WIDTH: f32 = 150.0;

/// The characters of a value: `-100.0 LUFS`.
const CHARS: usize = 11;

/// Show the values in `height` points. Without a value, a dash is in its place.
pub(super) fn show(ui: &mut Ui, height: f32, values: Option<Loudness>) {
    let values = values.unwrap_or_default();
    let rows = [
        (
            "Momentary",
            values.momentary,
            "LUFS",
            "The loudness of the last 400 ms",
        ),
        (
            "Short-term",
            values.short_term,
            "LUFS",
            "The loudness of the last 3 s",
        ),
        (
            "Integrated",
            values.integrated,
            "LUFS",
            "The loudness of the output since \"Reset loudness\", or since this panel shows it",
        ),
        (
            "Peak",
            values.true_peak,
            "dBTP",
            "The true peak: the highest peak of the output, also between the samples, since \"Reset loudness\". \
             Over -1 dBTP lossy encoders can clip",
        ),
    ];
    let row = vec2(WIDTH, (height / rows.len() as f32).min(24.0));
    ui.allocate_ui_with_layout(vec2(WIDTH, height), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (name, value, unit, hint) in rows {
            ui.allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_size(row);
                ui.small(name).hint(hint);
                ui.with_layout(Layout::right_to_left(egui::Align::Center), |ui| {
                    let text = format!("{} {unit}", lufs_text(value));
                    cell::value_text(ui, &text, CHARS).hint(hint);
                });
            });
        }
    });
}
