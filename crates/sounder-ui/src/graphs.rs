//! Graphs of the device panel: envelope shapes and frequency plots.
//!
//! A frequency plot has a log frequency axis from 20 Hz to 20 kHz and a
//! linear dB axis. The caller gives the curve as a function of the
//! frequency, and optionally a spectrum behind it.

use egui::{Color32, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2};

/// The lowest frequency of a frequency plot in Hz.
pub const MIN_HZ: f32 = 20.0;

/// The highest frequency of a frequency plot in Hz.
pub const MAX_HZ: f32 = 20_000.0;

/// The number of points of a response curve.
const CURVE_POINTS: usize = 160;

/// The dB range of the spectrum behind a curve: from this level to 0 dB.
const SPECTRUM_FLOOR_DB: f32 = -90.0;

/// The frequencies with a grid line in Hz.
const GRID_HZ: [f32; 3] = [100.0, 1_000.0, 10_000.0];

/// The axes of a frequency plot: the rectangle and the dB range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrequencyAxes {
    /// The plot area.
    pub rect: Rect,
    /// The dB value at the top of the plot.
    pub top_db: f32,
    /// The dB value at the bottom of the plot.
    pub bottom_db: f32,
}

impl FrequencyAxes {
    /// Give the x position of a frequency in Hz.
    pub fn x(&self, hz: f32) -> f32 {
        let fraction = (hz.clamp(MIN_HZ, MAX_HZ) / MIN_HZ).ln() / (MAX_HZ / MIN_HZ).ln();
        self.rect.left() + self.rect.width() * fraction
    }

    /// Give the frequency in Hz at an x position.
    pub fn hz(&self, x: f32) -> f32 {
        let fraction = ((x - self.rect.left()) / self.rect.width()).clamp(0.0, 1.0);
        MIN_HZ * (MAX_HZ / MIN_HZ).powf(fraction)
    }

    /// Give the y position of a level in dB. Levels outside the range go to the edge.
    pub fn y(&self, db: f32) -> f32 {
        let fraction = (self.top_db - db) / (self.top_db - self.bottom_db);
        self.rect.top() + self.rect.height() * fraction.clamp(0.0, 1.0)
    }

    /// Give the level in dB at a y position.
    pub fn db(&self, y: f32) -> f32 {
        let fraction = ((y - self.rect.top()) / self.rect.height()).clamp(0.0, 1.0);
        self.top_db - fraction * (self.top_db - self.bottom_db)
    }

    /// Give the position of a point at a frequency and a level.
    pub fn point(&self, hz: f32, db: f32) -> Pos2 {
        pos2(self.x(hz), self.y(db))
    }
}

/// Show a frequency plot of `size`: the grid, the spectrum (if any) and the curve.
///
/// `curve` gives the level in dB at a frequency. `spectrum` gives the level
/// of the signal in dB (0 dB at the top) at a frequency and the width of a
/// pixel column as a frequency ratio. Give the response and the axes, for the
/// handles of the caller.
pub fn frequency_plot(
    ui: &mut Ui,
    size: Vec2,
    range_db: (f32, f32),
    curve: impl Fn(f32) -> f32,
    spectrum: Option<&dyn Fn(f32, f32) -> f32>,
) -> (Response, FrequencyAxes) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let axes = FrequencyAxes {
        rect,
        top_db: range_db.0,
        bottom_db: range_db.1,
    };
    let visuals = ui.visuals();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let grid = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
    for hz in GRID_HZ {
        let x = axes.x(hz);
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], grid);
    }
    let zero = axes.y(0.0);
    painter.line_segment([pos2(rect.left(), zero), pos2(rect.right(), zero)], grid);

    if let Some(level) = spectrum {
        let color = visuals.selection.bg_fill.gamma_multiply(0.5);
        let columns = rect.width().max(1.0) as usize;
        let ratio = (MAX_HZ / MIN_HZ).powf(1.0 / columns as f32);
        for column in 0..columns {
            let x = rect.left() + column as f32 + 0.5;
            let db = level(axes.hz(x), ratio);
            let fraction = ((db - SPECTRUM_FLOOR_DB) / -SPECTRUM_FLOOR_DB).clamp(0.0, 1.0);
            let top = rect.bottom() - rect.height() * fraction;
            painter.line_segment(
                [pos2(x, top), pos2(x, rect.bottom())],
                Stroke::new(1.0, color),
            );
        }
    }

    let points: Vec<Pos2> = (0..CURVE_POINTS)
        .map(|n| {
            let x = rect.left() + rect.width() * n as f32 / (CURVE_POINTS - 1) as f32;
            pos2(x, axes.y(curve(axes.hz(x))))
        })
        .collect();
    painter.add(Shape::line(
        points,
        Stroke::new(1.5, visuals.selection.stroke.color),
    ));
    (response, axes)
}

/// Show the shape of an ADSR envelope in `size`.
///
/// `stages` has the attack, decay, sustain and release as knob positions
/// from 0 to 1: the widths of the time stages follow the knob positions, so
/// the shape stays readable for short and long times.
pub fn envelope(ui: &mut Ui, size: Vec2, stages: [f32; 4]) -> Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let visuals = ui.visuals();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let [attack, decay, sustain, release] = stages.map(|s| s.clamp(0.0, 1.0));
    // Four parts: attack, decay, a fixed hold of the sustain level, release.
    let unit = rect.width() / 4.0;
    let level = |value: f32| rect.bottom() - 2.0 - (rect.height() - 4.0) * value;
    let x0 = rect.left() + 1.0;
    let x1 = x0 + unit * (0.05 + 0.95 * attack);
    let x2 = x1 + unit * (0.05 + 0.95 * decay);
    let x3 = x2 + unit * 0.8;
    let x4 = x3 + unit * (0.05 + 0.95 * release);
    let points = vec![
        pos2(x0, level(0.0)),
        pos2(x1, level(1.0)),
        pos2(x2, level(sustain)),
        pos2(x3, level(sustain)),
        pos2(x4, level(0.0)),
    ];
    let color = visuals.selection.stroke.color;
    painter.add(Shape::line(points, Stroke::new(1.5, color)));
    response
}

/// Give a color for a filled handle of a plot: the selection color, or a
/// stronger one while the handle is active.
pub fn handle_color(ui: &Ui, active: bool) -> Color32 {
    if active {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().selection.stroke.color
    }
}

#[cfg(test)]
mod tests {
    use egui::vec2;

    use super::*;

    fn axes() -> FrequencyAxes {
        FrequencyAxes {
            rect: Rect::from_min_size(Pos2::ZERO, vec2(300.0, 100.0)),
            top_db: 18.0,
            bottom_db: -18.0,
        }
    }

    #[test]
    fn frequency_axis_is_logarithmic_and_reversible() {
        let axes = axes();
        assert_eq!(axes.x(MIN_HZ), 0.0);
        assert!((axes.x(MAX_HZ) - 300.0).abs() < 1e-3);
        // 632 Hz is the geometric middle of 20 Hz and 20 kHz.
        assert!((axes.x(632.5) - 150.0).abs() < 0.1);
        for hz in [50.0, 440.0, 9_000.0] {
            assert!((axes.hz(axes.x(hz)) - hz).abs() / hz < 1e-3);
        }
    }

    #[test]
    fn level_axis_is_linear_and_clamped() {
        let axes = axes();
        assert_eq!(axes.y(18.0), 0.0);
        assert_eq!(axes.y(0.0), 50.0);
        assert_eq!(axes.y(-40.0), 100.0);
        assert!((axes.db(25.0) - 9.0).abs() < 1e-4);
    }
}
