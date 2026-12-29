//! The picture of the decay time over the frequency, with its handles.

use eframe::egui::{self, CursorIcon, Pos2, Rect, Sense, Shape, Ui, Vec2, pos2};
use sounder_dsp::effects::reverb;
use sounder_ui::graphs::{FrequencyAxes, FrequencyPlot};
use sounder_ui::handle::GRIP;

use super::Panel;
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::picture::{self, Spot};
use crate::gui::small_mono;

/// The points of the decay curve that the panel calculates.
const CURVE_POINTS: usize = 72;

/// The lowest and the highest frequency of the pictures in Hz.
const HZ: (f32, f32) = (20.0, 20_000.0);

/// The plot units for a factor of 2 of the decay time.
const OCTAVE: f32 = 6.0;

/// The top and the bottom of the frequency picture in plot units.
const FACTORS: (f32, f32) = (8.0, -18.0);

/// The cut in dB at the bottom of the frequency picture.
const CUT_FLOOR_DB: f32 = -24.0;

impl Panel<'_> {
    /// Show the decay time over the frequency and the cuts, with their handles.
    pub(super) fn tone_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let unit = if self.is_classic() {
            self.length()
        } else {
            self.parts.values[reverb::DECAY]
        };
        let factor = |hz: f32| OCTAVE * (self.response.decay_seconds(hz) / unit).log2();
        // The curve is smooth: some points and straight lines are enough.
        let ratio = (HZ.1 / HZ.0).ln();
        let points: Vec<f32> = (0..CURVE_POINTS)
            .map(|n| factor(HZ.0 * (ratio * n as f32 / (CURVE_POINTS - 1) as f32).exp()))
            .collect();
        let curve = |hz: f32| {
            let place = (hz / HZ.0).ln() / ratio * (CURVE_POINTS - 1) as f32;
            let place = place.clamp(0.0, (CURVE_POINTS - 1) as f32);
            let n = (place as usize).min(CURVE_POINTS - 2);
            points[n] + (points[n + 1] - points[n]) * (place - n as f32)
        };
        let plot = FrequencyPlot {
            sense: Sense::click(),
            labels: Some(small_mono(ui.style())),
            levels: &[OCTAVE, 0.0, -OCTAVE, -2.0 * OCTAVE],
            level_text: factor_text,
            foot: GRIP.y + 1.0,
            part: Some(&curve),
            ..FrequencyPlot::new(size, FACTORS)
        };
        let (response, axes) = plot.show(ui, curve);
        response.widget_info(|| {
            let text = "Reverb frequency picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(if self.is_classic() {
            "The decay time at each frequency, as a factor of the time at 1 kHz.\n\
             Right-click for the menu."
        } else {
            "The decay time at each frequency, as a factor of Decay. The dotted line is the \
             response of the two cuts (0 to -24 dB).\nRight-click for the menu."
        });
        if self.is_classic() {
            return;
        }
        if ui.is_rect_visible(axes.rect) {
            self.paint_cuts(ui, &axes);
        }
        let mut tags = Vec::new();
        self.cut_handles(ui, &axes, &mut tags, actions);
        self.low_handle(ui, &axes, &mut tags, actions);
        let level = factor(self.parts.values[reverb::HIGH_FREQ]);
        self.damping_handle(ui, &axes, level, &mut tags, actions);
        for (grip, text) in tags {
            picture::tag(ui, axes.rect, grip, text);
        }
    }

    /// Paint the response of the two cuts as a dotted line.
    fn paint_cuts(&self, ui: &Ui, axes: &FrequencyAxes) {
        let is_off = |index: usize| self.reset_value(index) == self.parts.values[index];
        if is_off(reverb::LOW_CUT) && is_off(reverb::HIGH_CUT) {
            return;
        }
        let rect = axes.rect;
        let line: Vec<Pos2> = (0..=rect.width() as usize / 2)
            .map(|step| rect.left() + (step * 2) as f32)
            .map(|x| (x, self.response.cut_db(axes.hz(x)) / CUT_FLOOR_DB))
            .filter(|(_, part)| *part <= 1.0)
            .map(|(x, part)| pos2(x, rect.top() + 1.0 + part * (rect.height() - 1.0)))
            .collect();
        let color = ui.visuals().text_color();
        let dots = Shape::dotted_line(&line, color, 4.0, 1.0);
        ui.painter_at(rect).extend(dots);
    }

    fn reset_value(&self, index: usize) -> f32 {
        self.parts.infos[index].default
    }

    /// Show the handles of the two cuts at the bottom of the picture.
    fn cut_handles(
        &self,
        ui: &Ui,
        axes: &FrequencyAxes,
        tags: &mut Vec<(Rect, String)>,
        actions: &mut Vec<Action>,
    ) {
        let cuts = [
            (reverb::LOW_CUT, "Low cut handle", "<"),
            (reverb::HIGH_CUT, "High cut handle", ">"),
        ];
        for (index, name, text) in cuts {
            let is_off = self.parts.values[index] == self.reset_value(index);
            let at = pos2(
                axes.x(self.parts.values[index]),
                axes.rect.bottom() - GRIP.y / 2.0,
            );
            let spot = Spot {
                name,
                text,
                at,
                index,
                is_off,
                cursor: CursorIcon::ResizeHorizontal,
            };
            let shown = self.handle(ui, axes.rect, &spot, at, actions);
            if let Some(place) = shown.place {
                actions.extend(self.parts.drag_to(ui, index, axes.hz(place.x)));
            }
            let value = if is_off {
                "off".to_owned()
            } else {
                self.parts.text(index)
            };
            let name = self.parts.infos[index].name;
            if shown.hot {
                tags.push((shown.grip, format!("{name} {value}")));
            }
            shown.response.hint_with(|| {
                format!(
                    "{name} of the wet sound: {value}\nDrag: frequency. At the edge of the \
                     picture it is off. Shift: fine steps. Double-click: off."
                )
            });
        }
    }

    /// Show the handle "L": the frequency and the decay of the low sound.
    fn low_handle(
        &self,
        ui: &Ui,
        axes: &FrequencyAxes,
        tags: &mut Vec<(Rect, String)>,
        actions: &mut Vec<Action>,
    ) {
        let (freq, decay) = (reverb::LOW_FREQ, reverb::LOW_DECAY);
        let at = axes.point(
            self.parts.values[freq],
            OCTAVE * self.parts.values[decay].log2(),
        );
        let spot = Spot {
            name: "Low decay handle",
            text: "L",
            at,
            index: decay,
            is_off: self.reason(decay).is_some(),
            cursor: CursorIcon::Move,
        };
        let shown = self.handle(ui, axes.rect, &spot, at, actions);
        if let Some(place) = shown.place {
            let changes = [
                (freq, axes.hz(place.x)),
                (decay, 2.0_f32.powf(units(axes, place.y) / OCTAVE)),
            ];
            let changes =
                changes.map(|(index, value)| (index, self.parts.settle(ui, index, value)));
            actions.push(DeviceAction::Params(self.parts.id, changes.to_vec()).into());
        }
        let [hz, value] = [freq, decay].map(|index| self.parts.text(index));
        if shown.hot {
            tags.push((shown.grip, format!("Low decay {value} · {hz}")));
        }
        shown.response.hint_with(|| {
            format!(
                "Low decay {value} under {hz}\nDrag: frequency and decay of the low sound. \
                 Shift: fine steps. Double-click: {}.",
                self.parts.infos[decay].format(self.parts.infos[decay].default)
            )
        });
    }

    /// Show the handle "H" at `level` on the curve: the frequency and the damping of the high
    /// sound.
    fn damping_handle(
        &self,
        ui: &Ui,
        axes: &FrequencyAxes,
        level: f32,
        tags: &mut Vec<(Rect, String)>,
        actions: &mut Vec<Action>,
    ) {
        let (freq, damping) = (reverb::HIGH_FREQ, reverb::DAMPING);
        let at = axes.point(self.parts.values[freq], level);
        let spot = Spot {
            name: "Damping handle",
            text: "H",
            at,
            index: damping,
            is_off: self.reason(damping).is_some(),
            cursor: CursorIcon::Move,
        };
        let shown = self.handle(ui, axes.rect, &spot, at, actions);
        if let Some(place) = shown.place {
            let hz = self.parts.settle(ui, freq, axes.hz(place.x));
            let wanted =
                self.parts.values[reverb::DECAY] * 2.0_f32.powf(units(axes, place.y) / OCTAVE);
            // The handle is on the curve: find the damping that brings the curve to it.
            let values = with_value(&self.parts.values, freq, hz);
            let under = |response: &reverb::Response| response.decay_seconds(hz) > wanted;
            let value = self.search_from(values, damping, under);
            let value = self.parts.settle(ui, damping, value);
            let changes = vec![(freq, hz), (damping, value)];
            actions.push(DeviceAction::Params(self.parts.id, changes).into());
        }
        let [hz, value] = [freq, damping].map(|index| self.parts.text(index));
        if shown.hot {
            tags.push((shown.grip, format!("Damping {value} · {hz}")));
        }
        shown.response.hint_with(|| {
            format!(
                "Damping {value} above {hz}\nDrag: frequency and decay of the high sound. \
                 Shift: fine steps. Double-click: {}.",
                self.parts.infos[damping].format(self.parts.infos[damping].default)
            )
        });
    }
}

/// Give the values with another one at `index`.
fn with_value(values: &[f32], index: usize, value: f32) -> Vec<f32> {
    let mut values = values.to_vec();
    values[index] = value;
    values
}

/// Give the plot units at a y position, also outside the picture.
fn units(axes: &FrequencyAxes, y: f32) -> f32 {
    axes.top_db - (y - axes.rect.top()) / axes.rect.height() * (axes.top_db - axes.bottom_db)
}

/// Give the text of a factor of the decay time at the grid.
fn factor_text(units: f32) -> String {
    let octaves = units / OCTAVE;
    if octaves >= 0.0 {
        format!("{:.0}x", octaves.exp2())
    } else {
        format!("1/{:.0}", (-octaves).exp2())
    }
}
