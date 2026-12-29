//! The picture of the reflections and the tail over the time, with its handles.

use eframe::egui::{self, CursorIcon, Rect, Response, Sense, Ui, Vec2, pos2, vec2};
use sounder_dsp::effects::reverb;
use sounder_ui::graphs::{TimeAxes, TimePlot};
use sounder_ui::handle::{self, GRIP};
use sounder_ui::wheel;

use super::{DECAY_DB, FLOOR_DB, LINES_HZ, Panel};
use crate::gui::actions::{Action, DeviceAction};
use crate::gui::info::Hint;
use crate::gui::picture::{self, Spot};
use crate::gui::small_mono;

/// The bend of the time axis: the early reflections get more room.
const BEND: f32 = 0.5;

/// The shortest time axis in seconds.
const SHORTEST_SPAN: f32 = 0.5;

/// The size of the room for one point of the wheel: 2 % for a step.
const SIZE_PER_POINT: f32 = 0.0005;

/// The size of the room for one point of a drag.
const SIZE_PER_DRAG: f32 = 0.005;

impl Panel<'_> {
    /// Give the time axis in seconds. While a button of the mouse is down the
    /// axis stays, so a handle follows the pointer.
    fn span(&self, ui: &Ui) -> f32 {
        let id = self.parts.part_id("span");
        let is_down = ui.input(|i| i.pointer.any_down());
        if is_down && let Some(span) = ui.data(|d| d.get_temp::<f32>(id)) {
            return span;
        }
        let decays = LINES_HZ.map(|hz| self.response.decay_seconds(hz));
        let longest = decays.into_iter().fold(self.length(), f32::max);
        let span = (1.25 * (self.response.first_seconds() + longest)).max(SHORTEST_SPAN);
        ui.data_mut(|d| d.insert_temp(id, span));
        span
    }

    /// Show the reflections and the tail over the time, with the handles
    /// "P" (pre-delay), "B" (balance and size) and "D" (decay: here the tail has lost 60 dB).
    pub(super) fn time_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let plot = TimePlot {
            size,
            seconds: self.span(ui),
            bend: BEND,
            range_db: (0.0, FLOOR_DB),
            levels: &[-20.0, -40.0, -60.0, -80.0],
            grid: None,
            sense: Sense::click_and_drag(),
            font: small_mono(ui.style()),
        };
        let (response, axes) = plot.show(ui);
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Reverb time picture")
        });
        if ui.is_rect_visible(axes.rect) {
            self.paint_time(ui, &axes);
        }
        self.turn_size(ui, &response, actions);
        self.drag_size(ui, &response, actions);
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "The sound of a short click. Lines: early reflections. Area: the tail. L and H: the \
             tail at 100 Hz and 8 kHz. Left bar: the wet level now. Right bar: the ducking now.\n\
             Wheel or Alt and drag: size. Right-click for the menu.",
        );

        let mut tags = Vec::new();
        self.length_handle(ui, &axes, &mut tags, actions);
        if !self.is_classic() {
            self.balance_handle(ui, &axes, &mut tags, actions);
        }
        self.pre_delay_handle(ui, &axes, &mut tags, actions);
        for (grip, text) in tags {
            picture::tag(ui, axes.rect, grip, text);
        }
    }

    /// Show the handle at the end of the decay: left and right moves the length of the tail.
    fn length_handle(
        &self,
        ui: &Ui,
        axes: &TimeAxes,
        tags: &mut Vec<(Rect, String)>,
        actions: &mut Vec<Action>,
    ) {
        let index = self.length_param();
        let start = self.response.first_seconds();
        // On the curve, where the tail has lost 60 dB.
        let level = self.response.tail_start().map_or(FLOOR_DB, |(_, db)| db);
        let at = pos2(axes.x(start + self.length()), axes.y(level + DECAY_DB));
        let spot = Spot {
            name: "Decay handle",
            text: "D",
            at,
            index,
            is_off: self.reason(index).is_some(),
            cursor: CursorIcon::ResizeHorizontal,
        };
        let shown = self.handle(ui, axes.rect, &spot, at, actions);
        self.turn_size(ui, &shown.response, actions);
        if let Some(place) = shown.place {
            let seconds = axes.seconds_at(place.x) - start;
            let value = self.length_value(seconds);
            actions.extend(self.parts.drag_to(ui, self.length_param(), value));
        }
        let [low, _, high] = LINES_HZ.map(|hz| self.response.decay_seconds(hz));
        let length = self.length();
        let name = self.parts.infos[index].name;
        let value = self.parts.text(index);
        if shown.hot {
            let text = if self.is_classic() {
                format!("Size {value} · {length:.2} s")
            } else {
                format!("Decay {value}")
            };
            tags.push((shown.grip, text));
        }
        shown.response.hint_with(|| {
            format!(
                "{name} {value} (100 Hz {low:.1} s, 8 kHz {high:.1} s)\nDrag: {}. Wheel: size. \
                 Shift: fine steps. Double-click: {}.",
                name.to_lowercase(),
                self.parts.infos[index].format(self.parts.infos[index].default),
            )
        });
    }

    /// Show the handle of the pre-delay at the top of the picture.
    fn pre_delay_handle(
        &self,
        ui: &Ui,
        axes: &TimeAxes,
        tags: &mut Vec<(Rect, String)>,
        actions: &mut Vec<Action>,
    ) {
        let index = reverb::PRE_DELAY;
        let at = pos2(
            axes.x(self.parts.values[index]),
            axes.rect.top() + GRIP.y / 2.0,
        );
        let spot = Spot {
            name: "Pre-delay handle",
            text: "P",
            at,
            index,
            is_off: false,
            cursor: CursorIcon::ResizeHorizontal,
        };
        let shown = self.handle(ui, axes.rect, &spot, at, actions);
        self.turn_size(ui, &shown.response, actions);
        if let Some(place) = shown.place {
            actions.extend(self.parts.drag_to(ui, index, axes.seconds_at(place.x)));
        }
        if shown.hot {
            tags.push((shown.grip, format!("Pre-delay {}", self.parts.text(index))));
        }
        shown.response.hint_with(|| {
            format!(
                "Pre-delay {}: the time before the first reflection\nDrag: pre-delay. Wheel: \
                 size. Shift: fine steps. Double-click: {}.",
                self.parts.text(index),
                self.parts.infos[index].format(self.parts.infos[index].default),
            )
        });
    }

    /// Show the handle at the start of the tail: up and down moves the
    /// balance (the middle is 0 %), left and right the size.
    fn balance_handle(
        &self,
        ui: &Ui,
        axes: &TimeAxes,
        tags: &mut Vec<(Rect, String)>,
        actions: &mut Vec<Action>,
    ) {
        let (balance, size) = (
            self.parts.values[reverb::BALANCE],
            self.parts.values[reverb::SIZE],
        );
        // The range has a distance to the handles "P" and "D".
        let room = axes.rect.shrink2(vec2(0.0, 1.5 * GRIP.y));
        let y = room.center().y - balance * room.height() / 2.0;
        let spot = Spot {
            name: "Balance handle",
            text: "B",
            at: pos2(axes.x(self.response.first_seconds()), y),
            index: reverb::BALANCE,
            is_off: self.is_early_only(),
            cursor: CursorIcon::Move,
        };
        // The size moves the handle only a little: the drag has its own scale.
        let place = pos2(size / SIZE_PER_DRAG, y);
        let shown = self.handle(ui, axes.rect, &spot, place, actions);
        self.turn_size(ui, &shown.response, actions);
        if let Some(place) = shown.place {
            let balance = (room.center().y - place.y) / (room.height() / 2.0);
            let changes = [
                (reverb::BALANCE, balance),
                (reverb::SIZE, place.x * SIZE_PER_DRAG),
            ]
            .map(|(index, value)| (index, self.parts.settle(ui, index, value)));
            actions.push(DeviceAction::Params(self.parts.id, changes.to_vec()).into());
        }
        let [balance, size] = [reverb::BALANCE, reverb::SIZE].map(|index| self.parts.text(index));
        if shown.hot {
            tags.push((shown.grip, format!("Balance {balance} · size {size}")));
        }
        shown.response.hint_with(|| {
            format!(
                "Balance {balance}, size {size}\nDrag up: more tail, down: more early \
                 reflections, left and right: size. Wheel: size. Shift: fine steps. \
                 Double-click: balance 0 %."
            )
        });
    }

    /// Change the size with a drag with Alt on the picture.
    fn drag_size(&self, ui: &Ui, response: &Response, actions: &mut Vec<Action>) {
        if response.dragged() && ui.input(|i| i.modifiers.alt) {
            let step = handle::drag_step(ui, response).x;
            if step != 0.0 {
                let size = self.parts.values[reverb::SIZE] + step * SIZE_PER_DRAG;
                actions.extend(self.parts.move_to(ui, reverb::SIZE, size));
            }
        }
    }

    /// Change the size with the wheel over `response`.
    fn turn_size(&self, ui: &Ui, response: &Response, actions: &mut Vec<Action>) {
        let wheel = wheel::turn_points(ui, response, self.parts.part_id("wheel"));
        let size = self.parts.values[reverb::SIZE] + wheel * SIZE_PER_POINT;
        actions.extend(self.parts.roll_to(ui, reverb::SIZE, size));
    }
}
