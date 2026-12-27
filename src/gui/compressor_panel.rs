//! The panel of the compressor and of the glue compressor: two pictures and the knobs.
//!
//! The rows: the switches with Listen and Large, the two pictures, and the
//! knobs in two rows (one row in a wide large view). The left picture is the
//! transfer curve ([`transfer`]). The right one is the history of the level
//! and of the gain reduction ([`super::history_picture`]).
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{self, Button, CursorIcon, Pos2, Rect, RichText, Ui, Vec2, pos2, vec2};
use sounder_dsp::effects::gain_curve::GainCurve;
use sounder_dsp::effects::glue;
use sounder_engine::DeviceKind;
use sounder_model::DeviceModel;
use sounder_ui::handle::GRIP;

use super::actions::{Action, DeviceAction};
use super::info::Hint;
use super::panel_parts::{KNOB_SCALE, PanelKnobs, Parts};
use super::picture::{self, Shown, Spot};
use super::track_controls::SOLO_COLOR;
use super::{history_picture, large_view};
use crate::controller::Controller;

mod places;
mod transfer;

use places::{COMPRESSOR, GLUE, Places, control_hint};

/// The width of the panel in points.
pub const WIDTH: f32 = 480.0;

/// The width in points from which the large view has all knobs in one row.
const ONE_ROW_WIDTH: f32 = 800.0;

/// The part of the width that the transfer curve takes.
const CURVE_PART: f32 = 0.42;

/// The space between the two pictures in points.
const GAP: f32 = 6.0;

/// The size of a switch in points.
const SWITCH: Vec2 = vec2(50.0, 20.0);

/// The size of a switch with a long name in points.
const WIDE_SWITCH: Vec2 = vec2(92.0, 20.0);

/// Tell if a device kind has this panel.
pub fn has_panel(kind: DeviceKind) -> bool {
    matches!(kind, DeviceKind::Compressor | DeviceKind::Glue)
}

/// Show in the status bar that the user listens to a side-chain. A click on the text ends it.
pub fn listen_status(ui: &mut Ui, controller: &mut Controller) {
    let Some(id) = controller.side_listening() else {
        return;
    };
    super::line_light::separator(ui);
    let text = format!("Listen: side-chain of {}", controller.device_label(id));
    let text = RichText::new(text).color(egui::Color32::BLACK);
    let hint = "You hear what the detector of the device hears. Click to hear the full sound. An \
                export never has it";
    if ui
        .add(Button::new(text).fill(SOLO_COLOR))
        .hint(hint)
        .clicked()
    {
        controller.listen_to_side_chain(None);
    }
}

/// Show the panel of a compressor or of a glue compressor. In the large view
/// (`large`) the pictures fill the window.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let is_glue = device.kind == DeviceKind::Glue;
    let width = if large {
        ui.available_width().max(WIDTH)
    } else {
        WIDTH
    };
    let one_row = large && width >= ONE_ROW_WIDTH;
    let label = "Reset compressor value";
    let mut parts = Parts::new(controller, device, large, "compressor", label);
    if one_row {
        parts.scale = (KNOB_SCALE * width / ONE_ROW_WIDTH).min(1.0);
    }
    let panel = Panel {
        curve: if is_glue {
            GainCurve::glue(&parts.values)
        } else {
            GainCurve::compressor(&parts.values)
        },
        parts,
        places: if is_glue { &GLUE } else { &COMPRESSOR },
        is_glue,
    };
    // The pictures take the room that the other rows leave.
    let rows = if one_row { 1.0 } else { 2.0 };
    let height = panel.parts.picture_height(ui, SWITCH.y, rows);
    let shown = ui.vertical(|ui| {
        panel.parts.with_knobs(|knobs| {
            panel.switches(ui, width, knobs, actions);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let curve = (width * CURVE_PART).round();
                panel.transfer_picture(ui, vec2(curve, height), actions);
                panel.history_picture(ui, vec2(width - curve - GAP, height), actions);
            });
            panel.knob_rows(ui, knobs, one_row, actions);
        });
    });
    if large_view::takes_keys(ui, shown.response.rect) {
        panel.keys(ui, actions);
    }
}

/// The things that the rows need.
struct Panel<'a> {
    parts: Parts<'a>,
    /// The transfer curve of the values.
    curve: GainCurve,
    places: &'static Places,
    is_glue: bool,
}

impl Panel<'_> {
    /// Give the action that sets the ratio, for the glue compressor its nearest step.
    fn set_ratio(&self, ratio: f32) -> Action {
        let value = if self.is_glue {
            glue::ratio_step(ratio) as f32
        } else {
            ratio
        };
        self.parts.set(self.places.ratio, value)
    }

    /// Show the knobs in one row with a line between the groups, or in two rows.
    fn knob_rows(
        &self,
        ui: &mut Ui,
        knobs: &PanelKnobs<'_>,
        one_row: bool,
        actions: &mut Vec<Action>,
    ) {
        let Places {
            dynamics, output, ..
        } = self.places;
        let show = |ui: &mut Ui, list, actions: &mut Vec<Action>| {
            self.parts.knobs(ui, knobs, list, control_hint, actions);
        };
        if !one_row {
            for list in [dynamics, output] {
                ui.horizontal_top(|ui| show(ui, list, actions));
            }
            return;
        }
        ui.horizontal_top(|ui| {
            show(ui, dynamics, actions);
            self.parts.mark(ui);
            show(ui, output, actions);
        });
    }

    /// Show the detector, the switch of the device, Listen and Large.
    fn switches(&self, ui: &mut Ui, width: f32, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().interact_size.y = SWITCH.y;
            let detector = self.places.detector;
            for (step, name, hint) in [
                (0.0, "Peak", "The detector follows the peaks: fast and exact"),
                (
                    1.0,
                    "RMS",
                    "The detector follows the mean level of 10 ms: short peaks count less, as for the ear",
                ),
            ] {
                let is_on = self.parts.values[detector] == step;
                let response = ui.add_sized(SWITCH, Button::selectable(is_on, name)).hint(hint);
                let is_click = knobs.attach(ui, &response, detector, actions) && response.clicked();
                if is_click && !is_on {
                    actions.push(DeviceAction::Edit(self.parts.id, "Detector", vec![(detector, step)]).into());
                }
            }
            ui.add_space(6.0);
            let (switch, hint) = self.places.switch;
            let (is_on, name) = (self.parts.values[switch] >= 0.5, self.parts.infos[switch].name);
            let button = Button::selectable(is_on, name);
            let response = ui.add_sized(WIDE_SWITCH, button).hint(hint);
            if knobs.attach(ui, &response, switch, actions) && response.clicked() {
                let to = if is_on { 0.0 } else { 1.0 };
                actions.push(DeviceAction::Edit(self.parts.id, name, vec![(switch, to)]).into());
            }
            ui.add_space(6.0);
            self.parts.listen_button(ui, SWITCH, actions);
            self.parts.large_button(ui);
        });
    }

    /// Show the level and the gain reduction of the last seconds, with a
    /// handle on the line of the threshold.
    fn history_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let threshold = self.curve.threshold;
        let (response, axes) = history_picture::show(
            ui,
            self.parts.controller,
            self.parts.id,
            history_picture::Part::Device,
            size,
            &[threshold],
        );
        response.widget_info(|| {
            let text = "Level history picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        response.context_menu(|ui| self.menu(ui, actions));
        response.hint(
            "The last 5 seconds. Area: the level that the detector hears. Line from the top: the \
             gain reduction. Dashed line: the threshold.\nRight-click for the menu.",
        );
        let at = pos2(axes.rect.left() + GRIP.x / 2.0, axes.y(threshold));
        let spot = Spot {
            name: "Threshold line handle",
            text: "T",
            at,
            index: self.places.threshold,
            is_off: false,
            cursor: CursorIcon::ResizeVertical,
        };
        let shown = self.handle(ui, axes.rect, &spot, at, actions);
        if let Some(place) = shown.place {
            let part = (place.y - axes.rect.top()) / axes.rect.height();
            let db = axes.top_db + (axes.bottom_db - axes.top_db) * part;
            actions.push(self.parts.set(self.places.threshold, db));
        }
        self.parts
            .explain(ui, axes.rect, shown, &spot, "louder sound gets quieter");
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

    /// Show the menu of the pictures.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let places = self.places;
        let curve = [places.threshold, places.ratio, places.knee];
        for (name, indices) in [
            ("Reset curve", &curve[..]),
            ("Side-chain filter off", &places.cuts[..]),
        ] {
            let action = self.parts.reset(name, indices);
            let button = Button::new(name);
            if ui.add_enabled(action.is_some(), button).clicked() {
                actions.extend(action);
                ui.close();
            }
        }
    }

    /// Do the keys of the panel: Left and Right change the threshold, Up and
    /// Down the ratio, Page Up and Page Down the makeup gain, Enter listens to
    /// the side-chain. Shift gives fine steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let picture::Keys {
            enter,
            steps: [along, up, page],
            fine,
        } = picture::keys(ui);
        if enter && !self.parts.device.bypass {
            actions.push(self.parts.toggle_listen());
        }
        let step = if fine { 0.1 } else { 1.0 };
        for (index, count) in [(self.places.threshold, along), (self.places.makeup, page)] {
            if count != 0.0 {
                actions.push(
                    self.parts
                        .set(index, self.parts.values[index] + count * step),
                );
            }
        }
        if up != 0.0 {
            let ratio = self.parts.values[self.places.ratio];
            let ratio = if self.is_glue {
                ratio + up
            } else {
                ratio * (1.0 + 0.1 * step).powf(up)
            };
            actions.push(self.parts.set(self.places.ratio, ratio));
        }
    }
}
