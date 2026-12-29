//! The picture of the loop filter, with the handles of its two cuts.

use eframe::egui::{self, Align2, CursorIcon, Pos2, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2};
use sounder_dsp::effects::echo;
use sounder_ui::graphs::{FrequencyAxes, FrequencyPlot};
use sounder_ui::handle::GRIP;

use super::Panel;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::picture::{self, Spot};
use crate::gui::{label_font, small_mono};

/// The top and the bottom of the filter picture in dB.
const FILTER_DB: (f32, f32) = (3.0, -24.0);

/// The number of turns through the loop filter of the two curves. Repeat 1 has none.
const TURNS: [usize; 2] = [1, 4];

impl Panel<'_> {
    /// Show the filter of the loop for one and for four turns, with the
    /// handles of the two cuts.
    pub(super) fn filter_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let plot = FrequencyPlot {
            sense: Sense::click(),
            labels: Some(small_mono(ui.style())),
            levels: &[-6.0, -12.0, -18.0],
            foot: GRIP.y + 1.0,
            ..FrequencyPlot::new(size, FILTER_DB)
        };
        let (response, axes) = plot.show(ui, |hz| self.response.loop_db(hz, TURNS[0]));
        response.widget_info(|| {
            let text = "Delay filter picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "The filter of the loop: repeat 2 went through it once (2), repeat 5 four times \
             (5). Repeat 1 has no filter.\nRight-click for the menu.",
        );
        if ui.is_rect_visible(axes.rect) {
            self.paint_filter(ui, &axes);
        }
        let mut tags = Vec::new();
        for (index, name, text) in [
            (echo::LOW_CUT, "Low cut handle", "<"),
            (echo::HIGH_CUT, "High cut handle", ">"),
        ] {
            let cut = (index, name, text);
            self.cut_handle(ui, &axes, cut, &mut tags, actions);
        }
        for (grip, text) in tags {
            picture::tag(ui, axes.rect, grip, text);
        }
    }

    /// Show the handle of a cut: the parameter, the name and the text of the handle.
    fn cut_handle(
        &self,
        ui: &Ui,
        axes: &FrequencyAxes,
        (index, name, text): (usize, &'static str, &'static str),
        tags: &mut Vec<(Rect, String)>,
        actions: &mut Vec<Action>,
    ) {
        let info = &self.parts.infos[index];
        let value = self.parts.values[index];
        let edge = if index == echo::LOW_CUT {
            info.min
        } else {
            info.max
        };
        let at = pos2(axes.x(value), axes.rect.bottom() - GRIP.y / 2.0);
        let spot = Spot {
            name,
            text,
            at,
            index,
            is_off: value == edge || self.is_on(echo::FREEZE),
            cursor: CursorIcon::ResizeHorizontal,
        };
        let shown = self.handle(ui, axes.rect, &spot, at, actions);
        if let Some(place) = shown.place {
            actions.extend(self.parts.drag_to(ui, index, axes.hz(place.x)));
        }
        let text = format!("{} {}", info.name, self.parts.text(index));
        if shown.hot {
            tags.push((shown.grip, text.clone()));
        }
        shown.response.hint_with(|| {
            self.or_frozen(format!(
                "{text}: it acts on each turn through the loop\nDrag: frequency. Shift: \
                 fine. Double-click: {}.",
                info.format(info.default)
            ))
        });
    }

    /// Paint the thin curve of four turns and the numbers of the repeats.
    fn paint_filter(&self, ui: &Ui, axes: &FrequencyAxes) {
        let rect = axes.rect;
        let painter = ui.painter_at(rect);
        let ink = ui.visuals().text_color();
        // Not limited to the picture: the line leaves it at its edge.
        let height = rect.height() / (axes.top_db - axes.bottom_db);
        let y = |db: f32| rect.top() + (axes.top_db - db) * height;
        let line: Vec<Pos2> = (0..=rect.width() as usize / 2)
            .map(|step| rect.left() + (step * 2) as f32)
            .map(|x| pos2(x, y(self.response.loop_db(axes.hz(x), TURNS[1]))))
            .collect();
        painter.add(Shape::line(line, Stroke::new(1.0, ink.gamma_multiply(0.7))));
        // The numbers are at the falling side of the high cut.
        let font = label_font(ui.style());
        let middle = axes.x(self.response.middle_hz());
        for (turns, db, align) in [
            (TURNS[0], -4.0, Align2::LEFT_BOTTOM),
            (TURNS[1], -10.0, Align2::RIGHT_TOP),
        ] {
            let level = |x: f32| self.response.loop_db(axes.hz(x), turns);
            let steps = (rect.right() - middle).max(0.0) as usize;
            let falls = (0..steps).map(|n| middle + n as f32);
            let x = falls.into_iter().find(|x| level(*x) < db);
            let x = x.unwrap_or(rect.right() - 10.0);
            let at = pos2(x, y(level(x)));
            painter.text(at, align, (turns + 1).to_string(), font.clone(), ink);
        }
    }
}
