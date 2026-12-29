//! The filter display: the curve with its handle, the moved curve and the spectrum behind them.

use eframe::egui::{self, Id, Rect, Response, Sense, Ui, pos2, vec2};
use sounder_ui::graphs::{self, FrequencyAxes};
use sounder_ui::handle;

use crate::gui::info::Hint;

/// The size of the filter display in points.
pub const FILTER_SIZE: [f32; 2] = [240.0, 120.0];

/// The dB range of the filter display.
const FILTER_RANGE: (f32, f32) = (24.0, -48.0);

/// The part of the filter display height that the resonance handle uses, from the bottom.
const RESONANCE_SPAN: (f32, f32) = (0.1, 0.9);

/// The filter display: the curve, the curve that the filter envelope moves
/// it to, and the spectrum of the synth behind them.
pub struct FilterView<'a> {
    /// The gain in dB at a frequency in Hz.
    pub response: &'a dyn Fn(f32) -> f32,
    /// The gain in dB at a frequency of the filter that the envelope of the
    /// newest voice moves now, or `None` while no voice sounds.
    pub moved: Option<&'a dyn Fn(f32) -> f32>,
    /// The level of the output spectrum at a frequency and a band width, or `None`.
    pub spectrum: Option<&'a dyn Fn(f32, f32) -> f32>,
}

/// Show the filter display in `size` with a handle at the cutoff `cutoff`
/// (Hz) and the resonance `resonance` (0 to 1). Give the response of the handle, and the new
/// cutoff and resonance while the user drags it.
pub fn filter(
    ui: &mut Ui,
    id: Id,
    size: egui::Vec2,
    view: &FilterView<'_>,
    cutoff: f32,
    resonance: f32,
) -> (Response, Option<(f32, f32)>) {
    let plot = graphs::FrequencyPlot {
        spectrum: view.spectrum,
        ..graphs::FrequencyPlot::new(size, FILTER_RANGE)
    };
    let (_, axes) = plot.show(ui, view.response);
    if let Some(moved) = view.moved {
        moved_curve(ui, &axes, moved);
    }
    let (low, high) = RESONANCE_SPAN;
    let rect = axes.rect;
    let y = rect.bottom() - rect.height() * (low + (high - low) * resonance.clamp(0.0, 1.0));
    let center = pos2(axes.x(cutoff), y);
    let handle = ui
        .interact(Rect::from_center_size(center, vec2(16.0, 16.0)), id, Sense::drag())
        .hint("Drag left and right for the cutoff, up and down for the resonance. The thin line: the filter that the envelope of the newest voice moves now.");
    let active = handle.hovered() || handle.dragged();
    ui.painter()
        .circle_filled(center, 5.0, graphs::handle_color(ui, active));
    let place = (handle.dragged()).then(|| handle::drag_place(ui, &handle, center));
    let moved = place.flatten().map(|place| {
        let fraction = (rect.bottom() - place.y) / rect.height();
        let value = ((fraction - low) / (high - low)).clamp(0.0, 1.0);
        (axes.hz(place.x), value)
    });
    (handle, moved)
}

/// Paint the thin line of the moved filter curve `curve` on `axes`.
pub fn moved_curve(ui: &Ui, axes: &FrequencyAxes, curve: &dyn Fn(f32) -> f32) {
    let rect = axes.rect;
    let points: Vec<egui::Pos2> = (0..=96)
        .map(|n| {
            let x = rect.left() + rect.width() * n as f32 / 96.0;
            let y = axes.y(curve(axes.hz(x))).clamp(rect.top(), rect.bottom());
            pos2(x, y)
        })
        .collect();
    let color = ui.visuals().strong_text_color().gamma_multiply(0.5);
    ui.painter_at(rect)
        .add(egui::Shape::line(points, egui::Stroke::new(1.0, color)));
}
