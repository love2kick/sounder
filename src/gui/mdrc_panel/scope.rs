//! The scopes: two periods of a wave that stand still.

use std::time::Duration;

use eframe::egui::{Rect, Shape, Stroke, Ui, pos2};
use sounder_mdrc::SCOPE_POINTS;
use sounder_ui::widgets::dim_color;

/// The time between two frames while a chip sounds: 30 frames a second.
pub(super) const FRAME: Duration = Duration::from_millis(33);

/// The points of a wave from left to right.
pub(super) type Points = [f32; SCOPE_POINTS];

/// The least peak that fills the picture. A softer sound is lower.
const FULL: f32 = 0.35;

/// Give the factor that shows a live wave in a good height: the wave of a soft note stays readable.
pub(super) fn gain(points: &Points) -> f32 {
    let peak = points.iter().fold(FULL, |peak, x| peak.max(x.abs()));
    0.95 / peak
}

/// Paint a wave in `rect`: a live one in the accent color, a calculated one dim.
pub(super) fn paint(ui: &Ui, rect: Rect, points: &Points, gain: f32, is_live: bool) {
    let visuals = ui.visuals();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let grid = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
    painter.hline(rect.x_range(), rect.center().y, grid);
    painter.vline(rect.center().x, rect.y_range(), grid);
    let height = rect.height() / 2.0 - 3.0;
    let step = rect.width() / (SCOPE_POINTS - 1) as f32;
    let line = points.iter().enumerate().map(|(n, value)| {
        let value = (value * gain).clamp(-1.0, 1.0);
        pos2(
            rect.left() + step * n as f32,
            rect.center().y - height * value,
        )
    });
    let stroke = if is_live {
        Stroke::new(1.5, visuals.selection.stroke.color)
    } else {
        Stroke::new(1.0, dim_color(visuals))
    };
    painter.add(Shape::line(line.collect(), stroke));
}
