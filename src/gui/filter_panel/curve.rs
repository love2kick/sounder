//! The picture of the frequencies: the spectrum of the output, the curve of the filter with
//! its handle, the curve of now, and the ranges of the LFO and of the envelope.

use eframe::egui::{self, Align2, Color32, CursorIcon, Rect, Sense, Shape, Stroke, Ui, Vec2, pos2};
use sounder_dsp::FilterShape;
use sounder_dsp::effects::auto_filter as auto;
use sounder_ui::graphs::{FrequencyAxes, FrequencyPlot, MAX_HZ, MIN_HZ};

use super::Panel;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::picture::{self, FilterSpot, Spot};
use crate::gui::small_mono;

/// The top and the bottom of the picture in dB.
const RANGE_DB: (f32, f32) = (24.0, -36.0);

/// The height of the bar of a range in points, and the space over it.
const BAR: (f32, f32) = (4.0, 2.0);

/// The vowels in the order of the cutoff.
const VOWELS: [&str; 5] = ["A", "E", "I", "O", "U"];

/// The part of the cutoff under which a movement does not show.
const STILL: f32 = 0.003;

/// The space between two points of the curve of now in points.
const STEP: f32 = 2.0;

impl Panel<'_> {
    /// Show the gain of the filter over the frequency.
    pub(super) fn curve_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (shape, rate) = (self.shape, self.rate);
        let spectrum = self.parts.controller.spectrum(self.parts.id);
        let level = spectrum.map(|s| move |hz: f32, width: f32| s.level_at(hz, width, rate));
        let font = small_mono(ui.style());
        let bars = if self.is_auto {
            2.0 * (BAR.0 + BAR.1)
        } else {
            0.0
        };
        let letters = if shape.is_vowel() { font.size } else { 0.0 };
        let plot = FrequencyPlot {
            sense: Sense::click(),
            labels: Some(font),
            levels: &[12.0, 0.0, -12.0, -24.0],
            foot: bars + letters,
            spectrum: level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32),
            ..FrequencyPlot::new(size, RANGE_DB)
        };
        let (response, axes) = plot.show(ui, |hz| shape.db(hz, rate));
        response.widget_info(|| {
            let text = "Filter frequency picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(self.help());
        if ui.is_rect_visible(axes.rect) {
            if shape.is_vowel() {
                paint_vowels(ui, &axes, bars);
            }
            if self.is_auto {
                self.paint_ranges(ui, &axes);
            }
            self.paint_now(ui, &axes);
        }
        self.cutoff_handle(ui, &axes, actions);
    }

    fn help(&self) -> &'static str {
        if self.is_auto {
            "Line: the filter without a movement. Thin lines: the filter of now, the left and the \
             right side. Filled area: the spectrum after the device. Bars at the bottom: the range \
             of the LFO, and under it the range of the envelope. The drive is not in the \
             curve.\nRight-click for the menu."
        } else {
            "Line: the gain of the filter. Thin line: the filter of now, if a modulator or the \
             automation moves it. Filled area: the spectrum after the device. The drive is not in \
             the curve.\nRight-click for the menu."
        }
    }

    /// Paint the curve of each side where the filter is now, if it is not at its values.
    fn paint_now(&self, ui: &Ui, axes: &FrequencyAxes) {
        let Some(now) = self.now else {
            return;
        };
        let is_far = |a: f32, b: f32| (a / b - 1.0).abs() > STILL;
        let [left, right] = now.cutoff;
        let strong = ui.visuals().strong_text_color();
        // The right side is weaker.
        for (cutoff, part, is_shown) in [
            (right, 0.35, is_far(right, left)),
            (
                left,
                0.7,
                is_far(left, self.shape.cutoff) || is_far(right, left),
            ),
        ] {
            if is_shown && cutoff > 0.0 {
                let shape = FilterShape {
                    cutoff,
                    ..self.shape
                };
                self.paint_curve(ui, axes, &shape, strong.gamma_multiply(part));
            }
        }
    }

    fn paint_curve(&self, ui: &Ui, axes: &FrequencyAxes, shape: &FilterShape, color: Color32) {
        let rect = axes.rect;
        let count = (rect.width() / STEP) as usize;
        let line = (0..=count)
            .map(|n| rect.left() + n as f32 * STEP)
            .map(|x| pos2(x, axes.y(shape.db(axes.hz(x), self.rate))));
        let line = Shape::line(line.collect(), Stroke::new(1.0, color));
        ui.painter_at(rect).add(line);
    }

    /// Paint how far the LFO and the envelope can move the cutoff.
    fn paint_ranges(&self, ui: &Ui, axes: &FrequencyAxes) {
        let values = &self.parts.values;
        let (lfo, envelope) = (values[auto::LFO_AMOUNT], values[auto::ENV_AMOUNT]);
        let x = |octaves: f32| axes.x((self.shape.cutoff * octaves.exp2()).clamp(MIN_HZ, MAX_HZ));
        let painter = ui.painter_at(axes.rect);
        let [first, second] = super::movement::colors(ui);
        for (row, from, to, color) in [
            (1.0, -lfo, lfo, first),
            (0.0, envelope.min(0.0), envelope.max(0.0), second),
        ] {
            if from == to {
                continue;
            }
            let bottom = axes.rect.bottom() - 1.0 - row * (BAR.0 + BAR.1);
            let bar = Rect::from_min_max(pos2(x(from), bottom - BAR.0), pos2(x(to), bottom));
            painter.rect_filled(bar, 1.0, color.gamma_multiply(0.7));
        }
    }

    /// Show the handle "F" of the cutoff (left and right) and the resonance (up and down).
    fn cutoff_handle(&self, ui: &Ui, axes: &FrequencyAxes, actions: &mut Vec<Action>) {
        let (parts, places) = (&self.parts, self.places);
        let values = (self.shape.cutoff, self.shape.resonance);
        let at = FilterSpot::place(axes, values);
        let spot = Spot {
            name: "Filter handle",
            text: "F",
            at,
            index: places.cutoff,
            is_off: false,
            cursor: CursorIcon::Move,
        };
        let both = [places.cutoff, places.resonance];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        let shown = parts.handle_of(ui, axes.rect, &spot, (at, &both), actions, menu);
        if let Some(place) = shown.place {
            let (cutoff, resonance) = FilterSpot::values(axes, values, place);
            let changes = [(both[0], cutoff), (both[1], resonance)]
                .map(|(index, value)| (index, parts.infos[index].clamp(value)));
            actions.push(Action::DeviceParams(parts.id, changes.to_vec()));
        }
        let text = format!("{} · {}", parts.text(both[0]), parts.text(both[1]));
        if shown.hot {
            picture::tag(ui, axes.rect, shown.grip, text.clone());
        }
        shown.response.hint_with(|| {
            format!(
                "Cutoff and resonance: {text}\nDrag left and right for the cutoff, up and down for \
                 the resonance. Shift: fine steps. Double-click: the default values."
            )
        });
    }
}

/// Paint the vowels at their cutoffs, `foot` points over the bottom.
fn paint_vowels(ui: &Ui, axes: &FrequencyAxes, foot: f32) {
    let painter = ui.painter_at(axes.rect);
    let (font, color) = (small_mono(ui.style()), ui.visuals().text_color());
    let edge = font.size / 2.0;
    for (n, vowel) in VOWELS.into_iter().enumerate() {
        let x = axes.x(FilterShape::vowel_hz(n));
        let x = x.clamp(axes.rect.left() + edge, axes.rect.right() - edge);
        let at = pos2(x, axes.rect.bottom() - 1.0 - foot);
        painter.text(at, Align2::CENTER_BOTTOM, vowel, font.clone(), color);
    }
}
