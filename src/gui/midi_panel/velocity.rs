//! The panel of the velocity effect: a curve from the velocity that goes in to the one that comes
//! out. A person draws it with one drag. The notes are dots on it.

use eframe::egui::{Align2, Id, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2, vec2};
use sounder_engine::midi_effects::velocity::{CURVE, HIGH, LOW, POINTS, RANDOM, output};
use sounder_ui::handle::GRIP;

use super::{Kind, Live, button, hover_in, label};
use crate::gui::actions::Action;
use crate::gui::drawn_steps;
use crate::gui::info::Hint;
use crate::gui::lfo_panel;
use crate::gui::lfo_picture::{self, Axes, Drag, LfoHandle};
use crate::gui::panel_parts::{PanelKnobs, Parts, menu_item};
use crate::gui::picture::Keys;
use crate::gui::theme::Palette;

/// How strong "Softer" and "Louder" bend the curve.
const BEND: f32 = 1.3;

/// The time in which the dot of a note goes away in seconds.
const DOT_SECONDS: f64 = 4.0;

/// The buttons over the picture with their widths in points and their hints.
const SHAPES: [(&str, f32, &str); 4] = [
    ("Softer", 44.0, "Bend the curve down: soft notes get softer"),
    ("Louder", 46.0, "Bend the curve up: soft notes get louder"),
    (
        "Contrast",
        54.0,
        "Make soft notes softer and loud notes louder",
    ),
    ("Line", 34.0, "Make the curve a line: it changes nothing"),
];

/// The panel of a velocity effect.
pub(super) struct Panel<'a> {
    parts: &'a Parts<'a>,
    live: Live<'a>,
}

impl<'a> Panel<'a> {
    pub(super) fn new(parts: &'a Parts<'a>, live: Live<'a>) -> Self {
        Self { parts, live }
    }

    fn curve(&self) -> &[f32] {
        &self.parts.values[CURVE..CURVE + POINTS]
    }

    /// Give the action of a button or a menu item with a name.
    fn edit(&self, name: &'static str) -> Option<Action> {
        let line = |n: usize| n as f32 / (POINTS - 1) as f32;
        let mut curve = self.curve().to_vec();
        for (n, value) in curve.iter_mut().enumerate() {
            *value = match name {
                "Softer" => value.powf(BEND),
                "Louder" => value.powf(1.0 / BEND),
                "Contrast" => *value * *value * (3.0 - 2.0 * *value),
                "Upside down" => 1.0 - *value,
                _ => line(n),
            };
        }
        let label = match name {
            "Softer" => "Softer velocity curve",
            "Louder" => "Louder velocity curve",
            "Contrast" => "More velocity contrast",
            "Upside down" => "Velocity curve upside down",
            _ => "Straight velocity curve",
        };
        let changes = curve.into_iter().enumerate();
        let changes = changes.map(|(n, value)| (CURVE + n, value)).collect();
        lfo_panel::edit(self.parts, label, changes)
    }

    /// Show the menu of the picture.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        for (name, ..) in SHAPES {
            menu_item(ui, name, self.edit(name), actions);
        }
        menu_item(ui, "Upside down", self.edit("Upside down"), actions);
        ui.separator();
        let name = "Reset range";
        let action = self.parts.reset(name, &[LOW, HIGH, RANDOM]);
        menu_item(ui, name, action, actions);
    }

    fn point_at(axes: Axes, x: f32) -> usize {
        let place = axes.part(x).clamp(0.0, 1.0) * (POINTS - 1) as f32;
        place.round() as usize
    }

    fn hot_id(&self) -> Id {
        self.parts.part_id("hot point")
    }

    /// Set the points of the curve under the pointer.
    fn draw(&self, ui: &Ui, axes: Axes, response: &Response, actions: &mut Vec<Action>) {
        let point_at = |x: f32| Self::point_at(axes, x);
        if response.double_clicked() {
            if let Some(at) = response.interact_pointer_pos() {
                let index = CURVE + point_at(at.x);
                actions.extend(self.parts.reset("Reset point", &[index]));
            }
            return;
        }
        let id = self.parts.part_id("last place");
        let Some(drawn) = drawn_steps::drawn(ui, id, axes.rect, response) else {
            return;
        };
        let values = &self.parts.values;
        let (low, high) = (values[LOW], values[HIGH]);
        if low == high {
            // All notes have the same velocity: the curve has no height.
            return;
        }
        let grid = if ui.input(|i| i.modifiers.shift) {
            200.0
        } else {
            40.0
        };
        let changes: Vec<(usize, f32)> = (drawn.steps(point_at).into_iter())
            .map(|(n, y)| {
                let part = ((axes.value(y) - low) / (high - low)).clamp(0.0, 1.0);
                (CURVE + n, (part * grid).round() / grid)
            })
            .filter(|(index, value)| values[*index] != *value)
            .collect();
        if !changes.is_empty() {
            actions.push(Action::DrawDeviceParams(
                self.parts.id,
                drawn.stroke,
                changes,
            ));
        }
    }

    /// Give the place of a velocity that goes in.
    fn x(axes: Axes, velocity: f32) -> f32 {
        axes.x((velocity - 1.0) / 126.0)
    }

    fn paint(&self, ui: &Ui, rect: Rect, axes: Axes, hot: Option<usize>) {
        let lines = [(64.0, "64"), (32.0, ""), (96.0, "")];
        lfo_picture::paint_grid(ui, rect, axes, &lines);
        let visuals = ui.visuals();
        let accent = visuals.selection.stroke.color;
        let line = visuals.widgets.noninteractive.bg_stroke.color;
        let painter = ui.painter_at(axes.clip());
        for n in [32.0, 64.0, 96.0] {
            let faint = Stroke::new(1.0, line.gamma_multiply(0.5));
            painter.vline(Self::x(axes, n), axes.rect.y_range(), faint);
        }
        let still = [
            pos2(axes.rect.left(), axes.y(1.0)),
            pos2(axes.rect.right(), axes.y(127.0)),
        ];
        painter.extend(Shape::dashed_line(&still, Stroke::new(1.0, line), 4.0, 4.0));
        let values = &self.parts.values;
        let curve = |by: f32| {
            let point = |velocity: u8| {
                let out = (output(values, velocity) + by).clamp(1.0, 127.0);
                pos2(Self::x(axes, f32::from(velocity)), axes.y(out))
            };
            (1..=127).map(point).collect::<Vec<_>>()
        };
        let spread = values[RANDOM];
        if spread > 0.0 {
            let band = accent.gamma_multiply(0.2);
            sounder_ui::graphs::fill_between(&painter, &curve(spread), &curve(-spread), band);
        }
        painter.add(Shape::line(curve(0.0), Stroke::new(1.5, accent)));
        let (low, high) = (values[LOW], values[HIGH]);
        for (n, value) in self.curve().iter().enumerate() {
            let at = pos2(
                axes.x(n as f32 / (POINTS - 1) as f32),
                axes.y(low + (high - low) * value),
            );
            let radius = if hot == Some(n) { 4.0 } else { 2.0 };
            painter.circle_filled(at, radius, accent);
        }
        let Some(history) = self.live.history else {
            return;
        };
        let warning = Palette::of_ui(ui).warning;
        for (input, output) in history.pairs() {
            let part = 1.0 - ((history.clock() - input.start) / DOT_SECONDS) as f32;
            if part > 0.0 {
                let velocity = |note: u8| f32::from(note);
                let at = pos2(
                    Self::x(axes, velocity(input.velocity)),
                    axes.y(velocity(output.velocity)),
                );
                painter.circle_filled(at, lfo_picture::DOT, warning.gamma_multiply(part));
            }
        }
    }
}

impl Kind for Panel<'_> {
    fn buttons(&self, ui: &mut Ui, _: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        for (name, width, hint) in SHAPES {
            if button(ui, (name, width), false, hint) {
                actions.extend(self.edit(name));
            }
        }
    }

    fn picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, clicks) = lfo_picture::area(ui, size, "Velocity picture");
        let side = GRIP.x + 6.0;
        let room = Rect::from_min_max(rect.min + vec2(side, 6.0), rect.max - vec2(side, 6.0));
        let axes = Axes::new(room, 127.0, 1.0).within(rect);
        let id = self.parts.part_id("curve");
        let response = clicks | ui.interact(axes.rect, id, Sense::click_and_drag());
        self.draw(ui, axes, &response, actions);
        response.context_menu(|ui| self.menu(ui, actions));
        let hot = hover_in(&response, axes.rect).map(|at| Self::point_at(axes, at.x));
        ui.data_mut(|d| d.insert_temp(self.hot_id(), hot));
        if let Some(point) = hot {
            (self.parts).turn(ui, &response, CURVE + point, actions);
        }
        if ui.is_rect_visible(rect) {
            self.paint(ui, rect, axes, hot);
            let painter = ui.painter_at(rect);
            let at = (axes.rect.right() - 2.0, axes.rect.bottom());
            label(ui, &painter, at, Align2::RIGHT_BOTTOM, "In");
        }
        response.hint_with(|| {
            let point = hot.map_or_else(String::new, |n| {
                let input = 1.0 + 126.0 * n as f32 / (POINTS - 1) as f32;
                let out = output(&self.parts.values, input.round() as u8);
                format!("In {input:.0}: out {out:.0}\n")
            });
            format!(
                "{point}The velocity that goes in from left to right, the one that comes out from \
                 bottom to top. Draw the curve: drag over it. Shift: fine steps. Wheel: the point \
                 under the pointer. Double-click: the value of the start. Dots: the last \
                 notes.\nRight-click for the menu."
            )
        });
        let value = |y: f32| axes.value(y);
        let handle = |name, text, index: usize, x, help| LfoHandle {
            name,
            text,
            index,
            at: pos2(x, axes.y(self.parts.values[index])),
            is_off: false,
            help,
            drag: Drag::Up(&value),
        };
        let left = rect.left() + 2.0 + GRIP.x / 2.0;
        let right = rect.right() - 2.0 - GRIP.x / 2.0;
        let list = [
            handle(
                "Low handle",
                "L",
                LOW,
                left,
                "the velocity for the bottom of the curve",
            ),
            handle(
                "High handle",
                "H",
                HIGH,
                right,
                "the velocity for the top of the curve",
            ),
        ];
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        lfo_picture::handles(ui, self.parts, rect, &list, actions, menu);
    }

    fn lower(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let list = [(LOW, "Out low"), (HIGH, "Out high"), (RANDOM, "Random")];
        self.parts.knobs(ui, knobs, &list, knob_hint, actions);
    }

    /// Left and Right bend the curve, Up and Down move the point under the pointer, Page Up and
    /// Page Down change the random part.
    fn keys(&self, ui: &Ui, keys: &Keys, actions: &mut Vec<Action>) {
        let [along, up, page] = keys.steps;
        let parts = self.parts;
        if along != 0.0 {
            actions.extend(self.edit(if along < 0.0 { "Louder" } else { "Softer" }));
        }
        let hot = ui.data(|d| d.get_temp::<Option<usize>>(self.hot_id()));
        if let Some(point) = hot.flatten().filter(|_| up != 0.0) {
            let by = if keys.fine { 0.005 } else { 0.05 };
            let index = CURVE + point;
            actions.push(parts.set(index, parts.values[index] + up * by));
        }
        if page != 0.0 {
            actions.push(parts.set(RANDOM, parts.values[RANDOM] + page));
        }
    }
}

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Out low" => "Out low: the velocity for the bottom of the curve",
        "Out high" => "Out high: the velocity for the top of the curve",
        _ => "Random: each note is louder or softer by up to this amount",
    }
}
