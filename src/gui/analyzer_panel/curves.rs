//! The painted curves of the spectrum analyzer.

use eframe::egui::{Align2, Color32, Pos2, Rect, Shape, Stroke, Ui, pos2, vec2};
use sounder_ui::analyzer::{Analyzer, Curve};
use sounder_ui::graphs::{self, FrequencyAxes};
use sounder_ui::widgets::dim_color;

use super::tilt_db;
use crate::controller::analyzers::KeptCurve;
use crate::gui::label_font;
use crate::gui::theme::Palette;

/// The names of the two curves for each step of the channels. The sum has one curve.
const NAMES: [Option<[&str; 2]>; 3] = [None, Some(["Left", "Right"]), Some(["Mid", "Side"])];

/// The curves over the plot, which has the first curve.
pub struct Picture<'a> {
    pub axes: &'a FrequencyAxes,
    pub analyzer: &'a Analyzer,
    /// The width of a pixel column as a ratio of two frequencies.
    pub ratio: f32,
    /// The step of the channels.
    pub channels: usize,
    pub has_hold: bool,
    pub kept: Option<&'a KeptCurve>,
    /// The tilt in dB for each octave.
    pub tilt: f32,
}

impl Picture<'_> {
    /// Give the line of a curve, one point for each pixel column. A level under the picture goes
    /// out of it.
    fn line(&self, curve: &Curve) -> Vec<Pos2> {
        let axes = self.axes;
        let rect = axes.rect;
        let height = rect.height() / (axes.top_db - axes.bottom_db);
        (0..rect.width().max(1.0) as usize)
            .map(|column| {
                let x = rect.left() + column as f32 + 0.5;
                let hz = axes.hz(x);
                let db = curve.level_at(hz, self.ratio) + tilt_db(self.tilt, hz);
                let y = rect.top() + (axes.top_db - db) * height;
                pos2(x, y.min(rect.bottom() + 4.0))
            })
            .collect()
    }

    pub fn paint(&self, ui: &Ui) {
        let rect = self.axes.rect;
        let painter = ui.painter_at(rect);
        let accent = ui.visuals().selection.stroke.color;
        let palette = Palette::of_ui(ui);
        let second = palette.modulation[4];
        let names = NAMES[self.channels.min(NAMES.len() - 1)];
        let [curve, other] = self.analyzer.curves();
        let first = self.line(curve);
        graphs::fill_below(&painter, rect, &first, accent.gamma_multiply(0.25));
        let line = |curve: &Curve, width: f32, color: Color32| {
            let stroke = Stroke::new(width, color);
            painter.add(Shape::line(self.line(curve), stroke));
        };
        if names.is_some() {
            line(other, 1.5, second);
        }
        if self.has_hold {
            let [held, held_other] = self.analyzer.held();
            line(held, 1.0, accent.gamma_multiply(0.7));
            if names.is_some() {
                line(held_other, 1.0, second.gamma_multiply(0.7));
            }
        }
        let mut labels: Vec<(String, Color32)> = Vec::new();
        if let Some([first, other]) = names {
            labels.push((first.to_owned(), accent));
            labels.push((other.to_owned(), second));
        }
        if let Some(kept) = self.kept {
            let color = palette.marker;
            line(&kept.curve, 1.0, color);
            labels.push((format!("Kept: {}", kept.name), color));
        }
        // The names of the lines, one under the other at the right edge.
        let font = label_font(ui.style());
        let mut at = rect.right_top() + vec2(-6.0, 4.0);
        for (text, color) in labels {
            let used = painter.text(at, Align2::RIGHT_TOP, text, font.clone(), color);
            at.y = used.bottom() + 1.0;
        }
    }
}

/// Paint a weak line of dashes.
pub fn dashes(ui: &Ui, rect: Rect, ends: [Pos2; 2]) {
    let stroke = Stroke::new(1.0, dim_color(ui.visuals()));
    let shapes = Shape::dashed_line(&ends, stroke, 4.0, 4.0);
    ui.painter_at(rect).extend(shapes);
}
