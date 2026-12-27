//! The picture of the movement of an auto filter in octaves: one cycle of the LFO for both
//! sides, the envelope at the right edge, and where they are now.

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2,
};
use sounder_dsp::effects::auto_filter as auto;
use sounder_dsp::lfo::{Lfo, LfoShape};
use sounder_dsp::transport::TransportInfo;
use sounder_ui::handle::GRIP;

use super::Panel;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::picture::Spot;
use crate::gui::small_mono;

/// The octaves at the top. At the bottom are the negative ones.
const TOP: f32 = 4.6;

/// The octaves with a line and a number.
const LINES: [f32; 5] = [4.0, 2.0, 0.0, -2.0, -4.0];

/// The place of the handle of the LFO amount in the cycle: the crest of a sine.
const CREST: f32 = 0.25;

/// The cycles of the example of a random shape.
const EXAMPLE: usize = 8;

/// The width of the bar of the envelope in points.
const BAR: f32 = 5.0;

/// The radius of the dots in points.
const DOT: f32 = 3.5;

/// Give the colors of the LFO and of the envelope.
pub(super) fn colors(ui: &Ui) -> [Color32; 2] {
    let visuals = ui.visuals();
    [visuals.selection.stroke.color, visuals.text_color()]
}

/// Give `count` values of the LFO over the picture: a cycle that starts at the phase `offset`,
/// or an example of a random shape.
fn cycle(shape: LfoShape, offset: f32, count: usize) -> Vec<f32> {
    let mut lfo = Lfo::new(0.0, 5);
    let cycles = if is_random(shape) {
        EXAMPLE as f32
    } else {
        1.0
    };
    let still = TransportInfo::default();
    (0..count)
        .map(|_| {
            let value = lfo.value_at(shape, offset);
            lfo.advance(cycles, None, &still, count as f32);
            value
        })
        .collect()
}

fn is_random(shape: LfoShape) -> bool {
    matches!(shape, LfoShape::SampleHold | LfoShape::Random)
}

/// The axes of the picture.
#[derive(Clone, Copy)]
struct Axes(Rect);

impl Axes {
    fn y(self, octaves: f32) -> f32 {
        self.0.center().y - octaves / TOP * self.0.height() / 2.0
    }

    fn octaves(self, y: f32) -> f32 {
        (self.0.center().y - y) / (self.0.height() / 2.0) * TOP
    }

    fn x(self, part: f32) -> f32 {
        self.0.left() + self.0.width() * part
    }
}

impl Panel<'_> {
    /// Show the movement of the cutoff.
    pub(super) fn move_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| {
            let text = "Filter movement picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "How far the cutoff moves in octaves, over one cycle of the LFO. Strong line: the left \
             side. Weak line: the right side, if Phase is not 0°. Dots: now. S&H and Random: an \
             example, and a line at the value of now. Bar at the right edge: the envelope of \
             now.\nRight-click for the menu.",
        );
        let axes = Axes(rect);
        if ui.is_rect_visible(rect) {
            self.paint_move(ui, axes);
        }
        self.move_handles(ui, axes, actions);
    }

    /// Paint the grid, the cycle and the state of now.
    fn paint_move(&self, ui: &Ui, axes: Axes) {
        let rect = axes.0;
        let values = &self.parts.values;
        let visuals = ui.visuals();
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
        let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
        let faint = Stroke::new(1.0, line.color.gamma_multiply(0.5));
        let ink = visuals.text_color().gamma_multiply(0.8);
        for octaves in LINES {
            let stroke = if octaves == 0.0 { line } else { faint };
            painter.hline(rect.x_range(), axes.y(octaves), stroke);
            // The handle of the phase is there.
            if octaves == LINES[4] {
                continue;
            }
            let at = pos2(rect.left() + 3.0, axes.y(octaves));
            let text = if octaves == 0.0 {
                "0".to_owned()
            } else {
                format!("{octaves:+.0}")
            };
            painter.text(at, Align2::LEFT_CENTER, text, small_mono(ui.style()), ink);
        }
        let [accent, envelope_color] = colors(ui);
        let shape = LfoShape::from_step(values[auto::SHAPE]);
        let (amount, offset) = (values[auto::LFO_AMOUNT], values[auto::PHASE] / 360.0);
        let count = rect.width().max(2.0) as usize;
        let curve = |offset: f32| -> Vec<Pos2> {
            let points = cycle(shape, offset, count).into_iter().enumerate();
            points
                .map(|(n, value)| pos2(rect.left() + n as f32 + 0.5, axes.y(amount * value)))
                .collect()
        };
        // The random shapes have the same value on both sides or an unknown one.
        if offset.fract() != 0.0 && !is_random(shape) {
            let weak = Stroke::new(1.0, accent.gamma_multiply(0.5));
            painter.add(Shape::line(curve(offset), weak));
        }
        let part = if is_random(shape) { 0.5 } else { 1.0 };
        let strong = Stroke::new(1.5, accent.gamma_multiply(part));
        painter.add(Shape::line(curve(0.0), strong));
        let Some(now) = self.now else {
            return;
        };
        let dot = visuals.strong_text_color();
        for (lfo, part) in [(now.lfo[1], 0.5), (now.lfo[0], 1.0)] {
            let (y, color) = (axes.y(amount * lfo), dot.gamma_multiply(part));
            if is_random(shape) {
                painter.hline(rect.x_range(), y, Stroke::new(1.0, color));
            } else {
                painter.circle_filled(pos2(axes.x(now.phase), y), DOT, color);
            }
        }
        let to = axes.y(now.envelope * values[auto::ENV_AMOUNT]);
        let bar = Rect::from_two_pos(
            pos2(rect.right() - BAR, axes.y(0.0)),
            pos2(rect.right(), to),
        );
        painter.rect_filled(bar, 0.0, envelope_color);
    }

    /// Show the handles "A" (amount of the LFO), "P" (phase) and "E" (amount of the envelope).
    fn move_handles(&self, ui: &Ui, axes: Axes, actions: &mut Vec<Action>) {
        let (parts, rect) = (&self.parts, axes.0);
        let values = &parts.values;
        let (amount, envelope) = (values[auto::LFO_AMOUNT], values[auto::ENV_AMOUNT]);
        let handles = [
            (
                "Phase handle",
                "P",
                auto::PHASE,
                pos2(
                    axes.x(values[auto::PHASE] / 360.0),
                    rect.bottom() - GRIP.y / 2.0,
                ),
                CursorIcon::ResizeHorizontal,
                "how far the LFO of the right side runs ahead",
            ),
            (
                "Env amount handle",
                "E",
                auto::ENV_AMOUNT,
                pos2(rect.right() - BAR - GRIP.x / 2.0, axes.y(envelope)),
                CursorIcon::ResizeVertical,
                "how far a loud input moves the cutoff",
            ),
            (
                "LFO amount handle",
                "A",
                auto::LFO_AMOUNT,
                pos2(axes.x(CREST), axes.y(amount)),
                CursorIcon::ResizeVertical,
                "how far the LFO moves the cutoff up and down",
            ),
        ];
        for (name, text, index, at, cursor, help) in handles {
            let spot = Spot {
                name,
                text,
                at,
                index,
                is_off: if index == auto::PHASE {
                    amount == 0.0
                } else {
                    values[index] == 0.0
                },
                cursor,
            };
            let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
            let shown = parts.handle(ui, rect, &spot, at, actions, menu);
            if let Some(place) = shown.place {
                let value = if index == auto::PHASE {
                    (place.x - rect.left()) / rect.width() * 360.0
                } else {
                    axes.octaves(place.y)
                };
                actions.push(parts.set(index, value));
            }
            parts.explain(ui, rect, shown, &spot, help);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cycle_has_the_shape_and_the_phase() {
        let sine = cycle(LfoShape::Sine, 0.0, 100);
        assert!(sine[0].abs() < 1e-3 && sine[25] > 0.999 && sine[75] < -0.999);
        let ahead = cycle(LfoShape::Sine, 0.25, 100);
        assert!(ahead[0] > 0.999);
        // The example of a random shape has a value for each of its cycles.
        let mut random = cycle(LfoShape::SampleHold, 0.0, 200);
        random.dedup();
        assert_eq!(random.len(), EXAMPLE);
    }
}
