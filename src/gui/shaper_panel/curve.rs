//! The picture of the time shaper over its pattern: the time curve, the level of the gate and of
//! the volume curve, the read position of now, and the handles.

use eframe::egui::{Pos2, Rect, Shape, Stroke, Ui, Vec2, pos2, vec2};
use sounder_dsp::effects::time_shaper::{GATE, GATE_WIDTH};
use sounder_ui::graphs::fill_between;
use sounder_ui::handle::GRIP;
use sounder_ui::widgets::dim_color;

use super::{Panel, Tab};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::lfo_picture::{self, Drag, LfoHandle, at_bottom};

/// The rows of the grid of the time curve.
const ROWS: u8 = 4;

/// The space over the curves and the row of the handle under them in points.
const EDGES: (f32, f32) = (GRIP.y / 2.0, GRIP.y + 4.0);

/// The strength of the curve without handles.
const WEAK: f32 = 0.45;

/// Give the area of the curves in the area of a picture.
pub(super) fn room(rect: Rect) -> Rect {
    Rect::from_min_max(rect.min + vec2(0.0, EDGES.0), rect.max - vec2(0.0, EDGES.1))
}

/// Give the place of a part of the pattern length back in time. Now is at the top.
pub(super) fn back_y(room: Rect, back: f32) -> f32 {
    room.top() + room.height() * back
}

/// Give the place of a level from 0 to 1. The full level is at the top.
fn level_y(room: Rect, level: f32) -> f32 {
    room.bottom() - room.height() * level
}

impl Panel<'_> {
    /// Give the place of a value of the curve of the tab.
    pub(super) fn y(&self, room: Rect, value: f32) -> f32 {
        match self.tab {
            Tab::Time => back_y(room, value),
            Tab::Volume => level_y(room, value),
        }
    }

    /// Show the curves over the pattern with their handles.
    pub(super) fn curve_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (rect, response) = lfo_picture::area(ui, size, "Time curve picture");
        let room = room(rect);
        let hot = self.hot_point(ui);
        self.turn_mix(ui, &response, actions);
        response.context_menu(|ui| self.menu(ui, None, actions));
        if response.clicked() {
            self.select(ui, None);
        }
        self.add_point(ui, &response, room, actions);
        response.hint(match (self.tab, self.points.is_empty()) {
            (Tab::Time, true) => {
                "The pattern over its bars. Line: how far back in time the sound is. The top is \
                 now, the bottom is the full pattern length back. A flat line is the normal \
                 speed, a line down is slower, a steep one plays backward. Filled area: the level of the gate \
                 and of the volume curve.\nDraw this makes points from the pattern. Wheel: mix. \
                 Right-click for the menu."
            }
            (Tab::Time, false) => {
                "Your time curve. The top is now, the bottom is the full pattern length back. A \
                 line down plays slower, a steep one backward, a step down plays a part again. Drag a point to move it, \
                 double-click the picture to add one (up to 16), double-click a point to remove \
                 it.\nWheel: mix. Right-click for the menu."
            }
            (Tab::Volume, _) => {
                "Your volume curve. The top is the full level, the bottom is silence. Drag a \
                 point to move it, double-click the picture to add one (up to 16), double-click a \
                 point to remove it.\nWheel: mix. Right-click for the menu."
            }
        });
        if ui.is_rect_visible(rect) {
            self.paint(ui, rect, room);
        }
        self.point_handles(ui, rect, room, hot, actions);
        self.gate_handle(ui, rect, room, actions);
    }

    fn paint(&self, ui: &Ui, rect: Rect, room: Rect) {
        let painter = ui.painter_at(rect);
        let visuals = ui.visuals();
        painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
        let line = visuals.widgets.noninteractive.bg_stroke.color;
        let x = |part: f32| room.left() + room.width() * part;

        // Two places for each point of the width: a step stays sharp.
        let count = 2 * room.width() as usize;
        let parts = (0..count).map(|n| (n as f32 + 0.5) / count as f32);
        let levels: Vec<Pos2> = (parts.clone())
            .map(|part| pos2(x(part), level_y(room, self.curves.level(part))))
            .collect();
        let floor: Vec<Pos2> = levels.iter().map(|at| pos2(at.x, room.bottom())).collect();
        let accent = visuals.selection.stroke.color;
        fill_between(&painter, &levels, &floor, accent.gamma_multiply(0.12));

        for n in 0..=ROWS {
            let y = back_y(room, f32::from(n) / f32::from(ROWS));
            painter.hline(
                room.x_range(),
                y,
                Stroke::new(1.0, line.gamma_multiply(0.5)),
            );
        }
        let length = self.curves.length();
        let step = self.grid(ui).beats().max(0.25);
        for n in 0..=(length / step).round() as u32 {
            let beat = f64::from(n) * step;
            let strength = if beat % self.bar_beats == 0.0 {
                1.0
            } else if beat.fract() == 0.0 {
                0.7
            } else {
                0.3
            };
            let stroke = Stroke::new(1.0, line.gamma_multiply(strength));
            painter.vline(x((beat / length) as f32), room.y_range(), stroke);
        }

        let strength = |tab: Tab| if self.tab == tab { 1.0 } else { WEAK };
        let curve = parts.map(|part| pos2(x(part), back_y(room, self.curves.back(part))));
        let stroke = Stroke::new(1.5, accent.gamma_multiply(strength(Tab::Time)));
        painter.add(Shape::line(curve.collect(), stroke));
        if self.tab == Tab::Volume || self.is_volume_on() {
            let level = |n: usize| {
                let part = (n as f32 + 0.5) / count as f32;
                pos2(x(part), level_y(room, self.curves.drawn_volume(part)))
            };
            let part = if self.is_off() {
                WEAK
            } else {
                strength(Tab::Volume)
            };
            let stroke = Stroke::new(1.5, visuals.text_color().gamma_multiply(part));
            painter.add(Shape::line((0..count).map(level).collect(), stroke));
        }

        if let Some(now) = self.now {
            let at = pos2(x(now.place), back_y(room, now.back));
            painter.vline(at.x, room.y_range(), Stroke::new(1.0, dim_color(visuals)));
            let read = Stroke::new(1.0, dim_color(visuals).gamma_multiply(0.6));
            painter.hline(rect.left()..=at.x, at.y, read);
            lfo_picture::paint_dot(ui, &painter, at, 1.0);
        }
    }

    /// Show the handle of the width of the gate at the end of its first open part.
    fn gate_handle(&self, ui: &Ui, rect: Rect, room: Rect, actions: &mut Vec<Action>) {
        let values = &self.parts.values;
        let gate = values[GATE] as usize;
        // Without a gate the handle has the place of 1/4.
        let step = [1.0, 1.0, 0.5, 0.25, 0.125][gate.min(4)];
        let width = (step / self.curves.length()) as f32 * room.width();
        let handle = LfoHandle {
            name: "Gate width handle",
            text: "W",
            index: GATE_WIDTH,
            at: at_bottom(rect, room.left() + width * values[GATE_WIDTH]),
            is_off: gate == 0,
            help: "how long the gate is open in each of its steps",
            drag: Drag::Along(&|x| (x - room.left()) / width),
        };
        lfo_picture::handles(ui, &self.parts, rect, &[handle], actions, |ui, actions| {
            self.menu(ui, None, actions);
        });
    }
}
