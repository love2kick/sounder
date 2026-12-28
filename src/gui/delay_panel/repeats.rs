//! The look of the repeats and the text of the repeat under the pointer.

use eframe::egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, Ui, pos2};
use sounder_core::level::{db_to_gain, gain_to_db};
use sounder_dsp::effects::echo::{self, Repeat};
use sounder_ui::graphs::TimeAxes;

use super::{FLOOR_DB, Panel};
use crate::gui::label_font;
use crate::gui::picture::{self, BAR};
use crate::gui::time_grid::Lanes;

/// The width of the bar of a repeat in points.
const REPEAT: f32 = 5.0;

impl Panel<'_> {
    /// Give the text of the repeat under the pointer.
    pub(super) fn repeat_at(&self, axes: &TimeAxes, at: Pos2) -> Option<String> {
        if self.is_on(echo::FREEZE) || !axes.rect.contains(at) {
            return None;
        }
        let side = usize::from(at.y > axes.rect.center().y);
        let limit = db_to_gain(FLOOR_DB);
        let far = |repeat: &&Repeat| (axes.x(repeat.seconds) - at.x).abs();
        let repeat = (self.repeats.iter())
            .filter(|repeat| repeat.gains[side] > limit)
            .min_by(|a, b| far(a).total_cmp(&far(b)))
            .filter(|repeat| far(repeat) < REPEAT)?;
        let place = if repeat.gains[0] == repeat.gains[1] {
            "both sides"
        } else {
            ["left", "right"][side]
        };
        Some(format!(
            "Repeat {}: {:.3} s, {:.1} dB, {place}, {} to {}",
            repeat.number,
            repeat.seconds,
            gain_to_db(repeat.gains[side]),
            hz_text(repeat.band.0),
            hz_text(repeat.band.1),
        ))
    }

    /// Paint the repeats, the dry sound, the names of the lanes and the live bars.
    pub(super) fn paint_time(&self, ui: &Ui, axes: &TimeAxes, lanes: Lanes) {
        let rect = axes.rect;
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        let (accent, ink) = (visuals.selection.stroke.color, visuals.text_color());
        let font = label_font(ui.style());
        let centre = rect.center().y;
        if self.is_on(echo::FREEZE) {
            self.paint_frozen(ui, &painter, axes);
        } else {
            self.paint_repeats(&painter, axes, lanes, accent);
        }
        painter.hline(
            rect.x_range(),
            centre,
            Stroke::new(1.0, ink.gamma_multiply(0.5)),
        );
        // The dry sound is next to the live bar.
        let dry = lanes.y(0, self.response.dry())..=lanes.y(1, self.response.dry());
        painter.vline(rect.left() + BAR + 1.0, dry, Stroke::new(1.5, ink));
        let x = rect.right() - BAR - 4.0;
        for (name, y, align) in [
            ("L", rect.top() + 2.0, Align2::RIGHT_TOP),
            ("R", rect.bottom() - 2.0, Align2::RIGHT_BOTTOM),
        ] {
            painter.text(pos2(x, y), align, name, font.clone(), ink);
        }
        picture::live_bars(ui, self.parts.controller, self.parts.id, rect, |db| {
            axes.y(db)
        });
    }
    /// Paint the held loop of each side with the text "Frozen".
    fn paint_frozen(&self, ui: &Ui, painter: &Painter, axes: &TimeAxes) {
        let rect = axes.rect;
        let visuals = ui.visuals();
        let (accent, ink) = (visuals.selection.stroke.color, visuals.text_color());
        let font = label_font(ui.style());
        let centre = rect.center().y;
        let color = accent.gamma_multiply(0.25);
        let held = self.response.held();
        for (side, end) in held.map(|seconds| axes.x(seconds)).into_iter().enumerate() {
            let edge = [rect.top(), rect.bottom()][side];
            let y = centre + 0.7 * (edge - centre);
            let band = Rect::from_two_pos(pos2(rect.left(), y), pos2(end, centre));
            painter.rect_filled(band, 0.0, color);
            painter.hline(band.x_range(), y, Stroke::new(1.5, accent));
            painter.vline(end, band.y_range(), Stroke::new(1.5, accent));
        }
        let middle = (rect.left() + axes.x(held[0]).min(rect.right())) / 2.0;
        let at = pos2(middle, (centre + rect.top()) / 2.0);
        painter.text(at, Align2::CENTER_CENTER, "Frozen", font, ink);
    }

    /// Paint a bar for each repeat of each side, or a ramp for the repeats of Reverse.
    fn paint_repeats(&self, painter: &Painter, axes: &TimeAxes, lanes: Lanes, accent: Color32) {
        let rect = axes.rect;
        let centre = rect.center().y;
        let windows = (self.is_on(echo::REVERSE)).then(|| self.response.windows());
        for repeat in &self.repeats {
            for side in 0..2 {
                let y = lanes.y(side, repeat.gains[side]);
                if (y - centre).abs() < 0.5 {
                    continue;
                }
                let color = accent.gamma_multiply(brightness(repeat.band.1));
                let x = axes.x(repeat.seconds);
                let shape = if let Some(windows) = windows {
                    let end = axes.x(repeat.seconds + windows[side]);
                    // Each turn through the loop turns the sound around again.
                    let peak = if repeat.number % 2 == 1 { end } else { x };
                    vec![pos2(x, centre), pos2(peak, y), pos2(end, centre)]
                } else {
                    let half = REPEAT / 2.0;
                    let soft = half + axes.x(2.0 * repeat.spread) - rect.left();
                    vec![
                        pos2(x - soft, centre),
                        pos2(x - half, y),
                        pos2(x + half, y),
                        pos2(x + soft, centre),
                    ]
                };
                painter.add(Shape::convex_polygon(shape, color, Stroke::NONE));
            }
        }
    }
}

/// Give the strength of the color for the upper end of the band of a repeat:
/// 500 Hz is weak, 20 kHz is full.
pub(super) fn brightness(hz: f32) -> f32 {
    let part = (hz / 500.0).ln() / 40.0_f32.ln();
    0.35 + 0.65 * part.clamp(0.0, 1.0)
}

/// Give a frequency as a short text: `150 Hz`, `5.7 kHz`.
pub(super) fn hz_text(hz: f32) -> String {
    if hz < 1_000.0 {
        format!("{hz:.0} Hz")
    } else {
        format!("{:.1} kHz", hz / 1_000.0)
    }
}
