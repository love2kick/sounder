//! The panel of the compressor and of the glue compressor: two pictures and the knobs.
//!
//! The rows: the switches with Listen and Large, the two pictures, and the
//! knobs in two rows (one row in a wide large view). The left picture is the
//! transfer curve ([`transfer`]). The right one is the history of the level
//! and of the gain reduction ([`super::history_picture`]).
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{
    self, Button, CursorIcon, Id, Pos2, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2,
};
use sounder_dsp::ParamInfo;
use sounder_dsp::effects::gain_curve::GainCurve;
use sounder_dsp::effects::glue;
use sounder_engine::{DeviceId, DeviceKind, model_params};
use sounder_model::{DeviceModel, LearnTarget};
use sounder_ui::handle::GRIP;

use super::actions::Action;
use super::info::Hint;
use super::params::{Knobs, MacroSource, ParamTarget};
use super::picture::{self, Shown, Spot};
use super::theme::Palette;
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

/// The lowest and the highest pictures in the device panel in points.
const HEIGHTS: (f32, f32) = (80.0, 170.0);

/// The part of the width that the transfer curve takes.
const CURVE_PART: f32 = 0.42;

/// The space between the two pictures in points.
const GAP: f32 = 6.0;

/// The size of a switch in points.
const SWITCH: Vec2 = vec2(50.0, 20.0);

/// The size of a switch with a long name in points.
const WIDE_SWITCH: Vec2 = vec2(92.0, 20.0);

/// The scale of the knobs in the device panel: two rows fit under the pictures.
const KNOB_SCALE: f32 = 0.85;

/// The space between two controls in points.
const KNOB_GAP: f32 = 4.0;

/// The width of the line between two groups of controls in points.
const MARK: f32 = 5.0;

const IS_BYPASSED: &str = "The device is off. Turn it on to listen to its side-chain.";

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
    let infos = model_params(device);
    let value = |n: usize| device.params.get(n).copied().unwrap_or(infos[n].default);
    let values: Vec<f32> = (0..infos.len()).map(value).collect();
    let is_glue = device.kind == DeviceKind::Glue;
    let width = if large {
        ui.available_width().max(WIDTH)
    } else {
        WIDTH
    };
    let one_row = large && width >= ONE_ROW_WIDTH;
    let panel = Panel {
        controller,
        device,
        id: device.id,
        infos,
        curve: if is_glue {
            GainCurve::glue(&values)
        } else {
            GainCurve::compressor(&values)
        },
        values,
        places: if is_glue { &GLUE } else { &COMPRESSOR },
        is_glue,
        large,
        scale: match (large, one_row) {
            (false, _) => KNOB_SCALE,
            (true, false) => 1.0,
            (true, true) => (KNOB_SCALE * width / ONE_ROW_WIDTH).min(1.0),
        },
    };
    // The pictures take the room that the other rows leave.
    let gap = ui.spacing().item_spacing.y;
    let rows = if one_row { 1.0 } else { 2.0 };
    let rest = SWITCH.y + rows * panel.knob_height() + (rows + 3.0) * gap;
    let room = ui.available_height() - rest;
    let height = if large {
        room.max(HEIGHTS.1)
    } else {
        room.clamp(HEIGHTS.0, HEIGHTS.1)
    };
    let shown = ui.vertical(|ui| {
        panel.with_knobs(|knobs| {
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

/// The knobs of the panel.
type PanelKnobs<'a> =
    Knobs<'a, &'a dyn Fn(usize) -> Option<LearnTarget>, &'a dyn Fn(usize, f32) -> Action>;

/// The things that the rows need.
struct Panel<'a> {
    controller: &'a Controller,
    device: &'a DeviceModel,
    id: DeviceId,
    infos: &'static [ParamInfo],
    /// All parameter values.
    values: Vec<f32>,
    /// The transfer curve of the values.
    curve: GainCurve,
    places: &'static Places,
    is_glue: bool,
    large: bool,
    /// The scale of the knobs.
    scale: f32,
}

impl Panel<'_> {
    /// Give an ID for a part of the panel. The large view has its own IDs.
    fn part_id(&self, part: &str) -> Id {
        Id::unique(("compressor", part, self.id.0, self.large))
    }

    fn knob_height(&self) -> f32 {
        sounder_ui::knob::KNOB_CELL.y * self.scale
    }

    /// Give a value as text, for example `-18.0 dB`.
    fn text(&self, index: usize) -> String {
        self.infos[index].format(self.values[index])
    }

    /// Give the action that sets one value in the range of its parameter.
    fn set(&self, index: usize, value: f32) -> Action {
        Action::DeviceParam(self.id, index, self.infos[index].clamp(value))
    }

    /// Give the action that sets the ratio, for the glue compressor its nearest step.
    fn set_ratio(&self, ratio: f32) -> Action {
        let value = if self.is_glue {
            glue::ratio_step(ratio) as f32
        } else {
            ratio
        };
        self.set(self.places.ratio, value)
    }

    /// Give the action that sets some values to their defaults in an undo step
    /// of its own, or `None` if they have them.
    fn reset(&self, label: &'static str, indices: &[usize]) -> Option<Action> {
        let changes: Vec<(usize, f32)> = (indices.iter())
            .map(|index| (*index, self.infos[*index].default))
            .filter(|(index, default)| self.values[*index] != *default)
            .collect();
        (!changes.is_empty()).then_some(Action::EditDevice(self.id, label, changes))
    }

    fn is_listening(&self) -> bool {
        self.controller.side_listening() == Some(self.id)
    }

    fn toggle_listen(&self) -> Action {
        Action::ListenSideChain((!self.is_listening()).then_some(self.id))
    }

    /// Make the knobs and give them to `show`.
    fn with_knobs(&self, show: impl FnOnce(&PanelKnobs<'_>)) {
        let id = self.id;
        let learn = |index| Some(LearnTarget::Device(id, index));
        let action = |index, value| Action::DeviceParam(id, index, value);
        let target = ParamTarget {
            learn: &learn as &dyn Fn(usize) -> Option<LearnTarget>,
            action: &action as &dyn Fn(usize, f32) -> Action,
            favorites_of: None,
            favorites: Vec::new(),
            mapping: (self.controller.rack_of_device(id))
                .map(|owner| (owner, MacroSource::Device(id))),
        };
        let salt = self.part_id("knobs");
        let knobs = Knobs::new(self.controller, salt, self.infos, &self.values, &target)
            .styled(sounder_ui::knob::KnobStyle::Ring, self.scale);
        show(&knobs);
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
        if !one_row {
            for list in [dynamics, output] {
                ui.horizontal_top(|ui| self.knobs(ui, knobs, list, actions));
            }
            return;
        }
        ui.horizontal_top(|ui| {
            self.knobs(ui, knobs, dynamics, actions);
            let (rect, _) = ui.allocate_exact_size(vec2(MARK, self.knob_height()), Sense::hover());
            let line = Stroke::new(1.0, Palette::of_ui(ui).grid_line);
            ui.painter().vline(rect.center().x, rect.y_range(), line);
            self.knobs(ui, knobs, output, actions);
        });
    }

    fn knobs(
        &self,
        ui: &mut Ui,
        knobs: &PanelKnobs<'_>,
        list: &[(usize, &str)],
        actions: &mut Vec<Action>,
    ) {
        ui.spacing_mut().item_spacing.x = KNOB_GAP;
        for (index, label) in list {
            if let Some(response) = knobs.control_labeled(ui, *index, label, actions) {
                response.hint(control_hint(label));
            }
        }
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
                let is_on = self.values[detector] == step;
                let response = ui.add_sized(SWITCH, Button::selectable(is_on, name)).hint(hint);
                let is_click = knobs.attach(ui, &response, detector, actions) && response.clicked();
                if is_click && !is_on {
                    actions.push(Action::EditDevice(self.id, "Detector", vec![(detector, step)]));
                }
            }
            ui.add_space(6.0);
            let (switch, hint) = self.places.switch;
            let (is_on, name) = (self.values[switch] >= 0.5, self.infos[switch].name);
            let button = Button::selectable(is_on, name);
            let response = ui.add_sized(WIDE_SWITCH, button).hint(hint);
            if knobs.attach(ui, &response, switch, actions) && response.clicked() {
                let to = if is_on { 0.0 } else { 1.0 };
                actions.push(Action::EditDevice(self.id, name, vec![(switch, to)]));
            }
            ui.add_space(6.0);
            let is_on = !self.device.bypass;
            ui.add_enabled_ui(is_on, |ui| {
                let button = Button::selectable(self.is_listening(), "Listen");
                let listen = ui
                    .add_sized(SWITCH, button)
                    .hint(
                        "Hear what the detector hears: the side-chain after SC low cut and SC high \
                         cut (Enter). An export never has it",
                    )
                    .why(IS_BYPASSED);
                if listen.clicked() {
                    actions.push(self.toggle_listen());
                }
            });
            if !self.large {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    large_view::button(ui, self.id);
                });
            }
        });
    }

    /// Show the level and the gain reduction of the last seconds, with a
    /// handle on the line of the threshold.
    fn history_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let threshold = self.curve.threshold;
        let (response, axes) = history_picture::show(
            ui,
            self.controller,
            self.id,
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
            actions.push(self.set(self.places.threshold, db));
        }
        self.explain(ui, axes.rect, shown, &spot, "louder sound gets quieter");
    }

    /// Show a handle and take its drag from `place` and its double-click.
    fn handle(
        &self,
        ui: &Ui,
        room: Rect,
        spot: &Spot,
        place: Pos2,
        actions: &mut Vec<Action>,
    ) -> Shown {
        let shown = picture::handle(ui, room, self.part_id(spot.name), spot, place, || {
            self.infos[spot.index].to_normalized(self.values[spot.index])
        });
        if shown.response.double_clicked() {
            actions.extend(self.reset("Reset compressor value", &[spot.index]));
        }
        shown.response.context_menu(|ui| self.menu(ui, actions));
        shown
    }

    /// Show the value and the hint of a handle under the pointer.
    fn explain(&self, ui: &Ui, room: Rect, shown: Shown, spot: &Spot, help: &str) {
        let info = &self.infos[spot.index];
        let text = format!("{} {}", info.name, self.text(spot.index));
        if shown.hot {
            picture::tag(ui, room, shown.grip, text.clone());
        }
        shown.response.hint_with(|| {
            let default = info.format(info.default);
            format!("{text}: {help}\nDrag to change. Shift: fine steps. Double-click: {default}.")
        });
    }

    /// Show the menu of the pictures.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let places = self.places;
        let curve = [places.threshold, places.ratio, places.knee];
        for (name, indices) in [
            ("Reset curve", &curve[..]),
            ("Side-chain filter off", &places.cuts[..]),
        ] {
            let action = self.reset(name, indices);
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
        if enter && !self.device.bypass {
            actions.push(self.toggle_listen());
        }
        let step = if fine { 0.1 } else { 1.0 };
        for (index, count) in [(self.places.threshold, along), (self.places.makeup, page)] {
            if count != 0.0 {
                actions.push(self.set(index, self.values[index] + count * step));
            }
        }
        if up != 0.0 {
            let ratio = self.values[self.places.ratio];
            let ratio = if self.is_glue {
                ratio + up
            } else {
                ratio * (1.0 + 0.1 * step).powf(up)
            };
            actions.push(self.set(self.places.ratio, ratio));
        }
    }
}
