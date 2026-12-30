//! The panel of the gate, of the limiter and of the clipper: their levels over
//! the last seconds with the threshold or the ceiling to drag, and the knobs.
//!
//! The rows: the switches with Large, the pictures, and the knobs. The gate has a line over its
//! picture that tells why it is closed ([`gate_status`]). The history
//! ([`super::history_picture`]) shows the state of the gate, or the peaks that
//! the limiter and the clipper cut. The limiter has the loudness of its output
//! next to it ([`loudness`]), the clipper its transfer curve ([`clip_curve`]).
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{self, Button, CursorIcon, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};
use sounder_dsp::effects::{clipper, gate, limiter};
use sounder_engine::{DeviceKind, GateState};
use sounder_model::DeviceModel;
use sounder_ui::graphs::TimeAxes;
use sounder_ui::handle::GRIP;

use super::actions::{Action, MixerAction};
use super::info::Hint;
use super::panel_parts::{PanelKnobs, Parts, menu_item, menu_item_with, panel_width};
use super::panel_window::DevicePanel;
use super::picture::{self, Shown, Spot};
use super::shortcuts::KeyCommand;
use super::{history_picture, panel_window};
use crate::controller::Controller;

mod clip_curve;
mod gate_status;
mod loudness;
mod places;

use places::{Line, Places, control_hint};

/// The width of the panel in points.
const WIDTH: f32 = 500.0;

/// The part of the width that the transfer curve of the clipper takes.
const CURVE_PART: f32 = 0.4;

/// The space between the pictures in points.
const GAP: f32 = 6.0;

/// The size of a switch in points.
const SWITCH: Vec2 = vec2(50.0, 20.0);

/// The size of a switch with a long name in points.
const WIDE_SWITCH: Vec2 = vec2(100.0, 20.0);

/// The time in seconds whose most open state the lamp of the gate shows.
const LAMP_SECONDS: f32 = 0.04;

/// The panel and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [900.0, 420.0], 320.0).quiet();

/// Show the panel of a gate, a limiter or a clipper. In the large view
/// (`large`) the pictures fill the window. Another device shows nothing.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let Some(places) = Places::of(device.kind) else {
        return;
    };
    let width = panel_width(ui, large, WIDTH);
    let panel = Panel {
        parts: Parts::new(controller, device, large, "level panel", "Reset value"),
        places,
    };
    let is_gate = device.kind == DeviceKind::Gate;
    let line = if is_gate {
        Panel::status_height(ui)
    } else {
        0.0
    };
    let height = panel.parts.picture_height(ui, SWITCH.y + line, 1.0);
    let shown = ui.vertical(|ui| {
        panel.parts.with_knobs(|knobs| {
            panel.switches(ui, width, knobs, actions);
            if is_gate {
                panel.gate_status(ui, width);
            }
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                panel.pictures(ui, vec2(width, height), actions);
            });
            panel.knob_row(ui, knobs, actions);
        });
    });
    if panel_window::takes_keys(ui, shown.response.rect) {
        panel.keys(ui, actions);
    }
}

/// The things that the rows need.
struct Panel<'a> {
    parts: Parts<'a>,
    places: &'static Places,
}

/// A line of the history on the screen.
struct ShownLine<'a> {
    line: &'a Line,
    /// The middle of its handle from the left of the window.
    x: f32,
    /// Its level in dB.
    db: f32,
}

impl Panel<'_> {
    fn kind(&self) -> DeviceKind {
        self.parts.device.kind
    }

    /// Show the pictures of the device side by side in `size`.
    fn pictures(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let (before, after) = match self.kind() {
            DeviceKind::Clipper => ((size.x * CURVE_PART).round() + GAP, 0.0),
            DeviceKind::Limiter => (0.0, loudness::WIDTH + GAP),
            _ => (0.0, 0.0),
        };
        if before > 0.0 {
            self.clip_curve(ui, vec2(before - GAP, size.y), actions);
        }
        self.history_picture(ui, vec2(size.x - before - after, size.y), actions);
        if after > 0.0 {
            let status = self.parts.controller.device_status(self.parts.id);
            loudness::show(ui, size.y, status.and_then(|status| status.loudness));
        }
    }

    /// Show the knobs in one row with a line between the groups.
    fn knob_row(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        ui.horizontal_top(|ui| {
            for (n, list) in self.places.knobs.iter().enumerate() {
                if n > 0 {
                    self.parts.mark(ui);
                }
                self.parts.knobs(ui, knobs, list, control_hint, actions);
            }
        });
    }

    /// Show the switches of the device and Large.
    fn switches(&self, ui: &mut Ui, width: f32, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().interact_size.y = SWITCH.y;
            match self.kind() {
                DeviceKind::Gate => {
                    self.lamp(ui);
                    ui.add_space(6.0);
                    self.parts.listen_button(ui, SWITCH, actions);
                    self.set_threshold_button(ui, actions);
                }
                DeviceKind::Limiter => {
                    let is_on = self.parts.values[limiter::TRUE_PEAK] >= 0.5;
                    let to = if is_on { 0.0 } else { 1.0 };
                    let hint = "True peak: the ceiling also holds the peaks between the samples. It \
                                adds 6 frames of latency";
                    let button = (WIDE_SWITCH, "True peak", hint);
                    self.parts.switch(ui, knobs, button, (limiter::TRUE_PEAK, to, is_on), actions);
                    ui.add_space(6.0);
                    let hint = "Start the integrated loudness and the true peak again (Enter)";
                    let reset = ui.add_sized(WIDE_SWITCH, Button::new("Reset loudness"));
                    if reset.hint(hint).clicked() {
                        actions.push(self.reset_loudness());
                    }
                }
                _ => {
                    let value = self.parts.values[clipper::OVERSAMPLING];
                    for (to, name, hint) in [
                        (0.0, "2x", "Oversampling 2x: 15 frames of latency"),
                        (
                            1.0,
                            "4x",
                            "Oversampling 4x: 22 frames of latency and more CPU. It helps with a \
                             soft knee",
                        ),
                    ] {
                        let state = (clipper::OVERSAMPLING, to, value == to);
                        self.parts.switch(ui, knobs, (SWITCH, name, hint), state, actions);
                    }
                }
            }
            self.parts.large_button(ui);
        });
    }

    /// Show if the gate is open now.
    fn lamp(&self, ui: &mut Ui) {
        let history = self.parts.controller.level_history(self.parts.id);
        let state = history.map_or(GateState::Closed, |h| h.recent(LAMP_SECONDS).gate);
        let accent = ui.visuals().selection.stroke.color;
        let off = ui.visuals().extreme_bg_color;
        let (name, color) = match state {
            GateState::Open => ("Open", accent),
            GateState::Hold => ("Holds", accent.gamma_multiply(0.5)),
            GateState::Closed => ("Closed", off),
        };
        let (rect, _) = ui.allocate_exact_size(vec2(14.0, SWITCH.y), Sense::hover());
        let edge = egui::Stroke::new(1.0, ui.visuals().text_color());
        ui.painter().circle(rect.center(), 5.0, color, edge);
        sounder_ui::cell::fixed_label(ui, name, "Closed", ui.visuals().text_color()).hint(
            "Open: the sound goes through. Holds: the level is under the closing level, and the \
             hold time runs. Closed: the sound is down by Range",
        );
    }

    /// Show the levels of the last seconds with the handles of the lines.
    fn history_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let line = &self.places.line;
        let level = self.parts.values[line.index];
        let is_gate = self.kind() == DeviceKind::Gate;
        let closing = level - self.parts.values[gate::RETURN.min(self.parts.values.len() - 1)];
        let lines = [level, closing];
        let (part, count) = if is_gate {
            (history_picture::Part::Gate, 2)
        } else {
            (history_picture::Part::Cut, 1)
        };
        let (response, axes) = history_picture::show(
            ui,
            self.parts.controller,
            self.parts.id,
            part,
            size,
            &lines[..count],
        );
        response.widget_info(|| {
            let text = "Level history picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(self.places.hint);
        let left = axes.rect.left() + GRIP.x / 2.0;
        self.line_handle(
            ui,
            &axes,
            &ShownLine {
                line,
                x: left,
                db: level,
            },
            actions,
            |db| db,
        );
        if is_gate {
            let next = left + GRIP.x + 4.0;
            let line = &places::CLOSING;
            self.line_handle(
                ui,
                &axes,
                &ShownLine {
                    line,
                    x: next,
                    db: closing,
                },
                actions,
                |db| level - db,
            );
            let (right, line) = (axes.rect.right() - GRIP.x / 2.0, &places::RANGE);
            let range = self.parts.values[gate::RANGE];
            self.line_handle(
                ui,
                &axes,
                &ShownLine {
                    line,
                    x: right,
                    db: range,
                },
                actions,
                |db| db,
            );
        }
    }

    /// Show the handle of a line of the history. `value`
    /// gives the new value of its parameter for a level in dB.
    fn line_handle(
        &self,
        ui: &Ui,
        axes: &TimeAxes,
        shown: &ShownLine,
        actions: &mut Vec<Action>,
        value: impl Fn(f32) -> f32,
    ) {
        let line = shown.line;
        let at = pos2(shown.x, axes.y(shown.db));
        let spot = Spot {
            name: line.name,
            text: line.text,
            at,
            index: line.index,
            is_off: false,
            cursor: CursorIcon::ResizeVertical,
        };
        let shown = self.handle(ui, axes.rect, &spot, at, actions);
        if let Some(place) = shown.place {
            let part = (place.y - axes.rect.top()) / axes.rect.height();
            let db = axes.top_db + (axes.bottom_db - axes.top_db) * part;
            actions.extend(self.parts.drag_to(ui, line.index, value(db)));
        }
        self.parts.explain(ui, axes.rect, shown, &spot, line.help);
    }

    /// Show a handle with the menu of the pictures.
    fn handle(
        &self,
        ui: &Ui,
        room: Rect,
        spot: &Spot,
        place: Pos2,
        actions: &mut Vec<Action>,
    ) -> Shown {
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        self.parts.handle(ui, room, spot, place, actions, menu)
    }

    fn reset_loudness(&self) -> Action {
        Action::Mixer(MixerAction::ResetLoudness(Some(self.parts.id)))
    }

    /// Show the menu of the pictures.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let levels = self.parts.reset("Reset levels", self.places.levels);
        menu_item(ui, "Reset levels", levels, actions);
        match self.kind() {
            DeviceKind::Gate => {
                let name = "Side-chain filter off";
                let cuts = [gate::LOW_CUT, gate::HIGH_CUT];
                menu_item(ui, name, self.parts.reset(name, &cuts), actions);
            }
            DeviceKind::Limiter => {
                menu_item_with(
                    ui,
                    "Reset loudness",
                    KeyCommand::PanelSwitch,
                    Some(self.reset_loudness()),
                    actions,
                );
            }
            _ => {}
        }
    }

    /// Do the keys of the panel: Up and Down move the threshold or the ceiling,
    /// Left and Right and Page Up and Page Down the values of
    /// [`Places::along`] and [`Places::page`]. Enter listens to the side-chain
    /// of a gate, or starts the loudness of a limiter again. Shift gives fine steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let picture::Keys {
            enter,
            steps: [along, up, page],
            fine,
        } = picture::keys(ui);
        match self.kind() {
            DeviceKind::Gate if enter && !self.parts.device.bypass => {
                actions.push(self.parts.toggle_listen());
            }
            DeviceKind::Limiter if enter => actions.push(self.reset_loudness()),
            _ => {}
        }
        let fine = if fine { 0.1 } else { 1.0 };
        let line = Some((self.places.line.index, 1.0));
        let page_step = Some((self.places.page, 1.0));
        for (place, count) in [(self.places.along, along), (line, up), (page_step, page)] {
            if let Some((index, step)) = place
                && count != 0.0
            {
                let value = self.parts.values[index] + count * step * fine;
                actions.push(self.parts.set(index, value));
            }
        }
    }
}
