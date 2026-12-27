//! The picture of a curve from the lowest to the highest sample: the output
//! over the input, both also below 0. The panels of the distortion and of the
//! saturator paint their curves with it.

use eframe::egui::{Color32, Pos2, Rect, Shape, Stroke, Ui, vec2};

/// The axes of the picture.
#[derive(Clone, Copy)]
pub struct ShapeAxes {
    rect: Rect,
    /// The output at the top. At the bottom it is the negative one.
    peak: f32,
}

impl ShapeAxes {
    /// The space over and under the curve in points.
    const MARGIN: f32 = 4.0;

    /// Give the place of an input from -1 to 1 and its output.
    pub fn point(&self, x: f32, y: f32) -> Pos2 {
        let half = self.half();
        self.rect.center() + vec2(x * half.x, -y / self.peak * half.y)
    }

    /// Give the output at a y position, also outside the picture.
    pub fn output(&self, y: f32) -> f32 {
        (self.rect.center().y - y) / self.half().y * self.peak
    }

    fn half(&self) -> eframe::egui::Vec2 {
        self.rect.size() / 2.0 - vec2(0.0, Self::MARGIN)
    }
}

/// Paint the background, the axes and the `curve` for the inputs from -1 to 1
/// in `rect`. The part of the inputs up to `reach` is thick: the level now.
pub fn paint(
    ui: &Ui,
    rect: Rect,
    color: Color32,
    reach: Option<f32>,
    curve: impl Fn(f32) -> f32,
) -> ShapeAxes {
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
    painter.hline(rect.x_range(), rect.center().y, line);
    painter.vline(rect.center().x, rect.y_range(), line);

    // Two points for each pixel column: folds and steps stay sharp.
    let count = 2 * rect.width() as usize;
    let samples: Vec<(f32, f32)> = (0..=count)
        .map(|step| 2.0 * step as f32 / count as f32 - 1.0)
        .map(|x| (x, curve(x)))
        .collect();
    // A bias or an offset can lift the curve over 1: it always fits.
    let peak = samples
        .iter()
        .fold(1.0_f32, |peak, (_, y)| peak.max(y.abs()));
    let axes = ShapeAxes { rect, peak };
    let points: Vec<Pos2> = samples.iter().map(|(x, y)| axes.point(*x, *y)).collect();
    painter.add(Shape::line(points, Stroke::new(1.5, color)));
    if let Some(reach) = reach {
        let used = samples.into_iter().filter(|(x, _)| x.abs() <= reach);
        let points: Vec<Pos2> = used.map(|(x, y)| axes.point(x, y)).collect();
        painter.add(Shape::line(points, Stroke::new(3.5, color)));
    }
    axes
}
