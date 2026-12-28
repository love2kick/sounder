//! The panel of the saturator: its curve and its levels, and the knobs.
//!
//! The rows: the curves with Large, the pictures, and the knobs with the
//! switches. The left picture has the curve from the lowest to the highest
//! sample after the drive. A person draws the curve "Free" there ([`shape`]). The
//! right picture has the output level over the input level ([`levels`]). Both
//! show the level of now.
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{Button, Id, Ui, Vec2, vec2};
use sounder_dsp::effects::saturator::{
    CURVE, DC_FILTER, DRIVE, FREE, INPUTS, MIX, OUTPUT, POINT, TONE_AFTER, TONE_BEFORE, Transfer,
};
use sounder_model::DeviceModel;

use super::actions::{Action, DeviceAction};
use super::info::Hint;
use super::panel_parts::{PanelKnobs, Parts, menu_item, panel_width};
use super::panel_window::DevicePanel;
use super::{panel_window, picture};
use crate::controller::Controller;

mod levels;
mod shape;

/// The width of the panel in points.
const WIDTH: f32 = 500.0;

/// The part of the width that the picture of the curve takes.
const SHAPE_PART: f32 = 0.45;

/// The space between the pictures in points.
const GAP: f32 = 6.0;

/// The size of the button of a curve in points.
const CURVE_BUTTON: Vec2 = vec2(50.0, 20.0);

/// The size of a switch next to the knobs in points.
const SWITCH: Vec2 = vec2(90.0, 20.0);

/// Tell why a curve is not there.
const OLD_CURVES: &str = "In this song of an older version a modulator, a MIDI controller or a key \
                          moves the curve, so the device keeps its four old curves. Use a new \
                          Saturator for the others.";

/// The knobs of the drive and of the output.
const LEVELS: &[(usize, &str)] = &[(DRIVE, "Drive"), (OUTPUT, "Output"), (MIX, "Mix")];

/// The knobs of the tone.
const TONES: &[(usize, &str)] = &[(TONE_BEFORE, "Tone before"), (TONE_AFTER, "Tone after")];

/// The panel and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [900.0, 480.0], 320.0).quiet();

/// Show the panel of a saturator. In the large view (`large`) the pictures
/// fill the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let width = panel_width(ui, large, WIDTH);
    let parts = Parts::new(controller, device, large, "saturator panel", "Reset value");
    let status = controller.device_status(device.id);
    let panel = Panel {
        transfer: Transfer::new(&parts.values),
        level: status
            .map(|status| status.display)
            .filter(|level| level.is_finite()),
        parts,
    };
    let height = panel.parts.picture_height(ui, CURVE_BUTTON.y, 1.0);
    let shown = ui.vertical(|ui| {
        panel.parts.with_knobs(|knobs| {
            panel.curves(ui, width, knobs, actions);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let side = (width * SHAPE_PART).round();
                panel.shape_picture(ui, vec2(side, height), actions);
                panel.level_picture(ui, vec2(width - side - GAP, height), actions);
            });
            ui.horizontal_top(|ui| {
                panel.parts.knobs(ui, knobs, LEVELS, knob_hint, actions);
                panel.parts.mark(ui);
                panel.parts.knobs(ui, knobs, TONES, knob_hint, actions);
                panel.parts.mark(ui);
                ui.vertical(|ui| panel.switches(ui, knobs, actions));
            });
        });
    });
    if panel_window::takes_keys(ui, shown.response.rect) {
        panel.keys(ui, actions);
    }
}

/// The things that the rows need.
struct Panel<'a> {
    parts: Parts<'a>,
    /// The curve of the engine for the values.
    transfer: Transfer,
    /// The level before the drive now in dB, if the engine reported it.
    level: Option<f32>,
}

impl Panel<'_> {
    /// Tell if the curve is the one that a person draws.
    fn is_free(&self) -> bool {
        self.parts.values[CURVE] == FREE
    }

    /// Show the buttons of the curves and Large.
    fn curves(&self, ui: &mut Ui, width: f32, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().interact_size.y = CURVE_BUTTON.y;
            // An old range has less curves: the others show the reason.
            let infos = &sounder_dsp::effects::saturator::PARAMS;
            for (step, name) in infos[CURVE].steps.iter().enumerate() {
                let to = step as f32;
                let button = (CURVE_BUTTON, *name, curve_hint(name));
                let state = (CURVE, to, self.parts.values[CURVE] == to);
                if to > self.parts.infos[CURVE].max {
                    ui.add_enabled(false, Button::new(*name).min_size(CURVE_BUTTON))
                        .why(OLD_CURVES);
                } else {
                    self.parts.switch(ui, knobs, button, state, actions);
                }
            }
            self.parts.large_button(ui);
        });
    }

    /// Show the switches of the DC filter and of the mirror.
    fn switches(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.spacing_mut().interact_size.y = SWITCH.y;
        ui.add_space((self.parts.knob_height() - 2.0 * SWITCH.y - 4.0) / 2.0);
        let is_on = self.parts.values[DC_FILTER] >= 0.5;
        let to = if is_on { 0.0 } else { 1.0 };
        let hint = "DC filter: remove the offset that an uneven curve (Tube, Diode, Free) makes \
                    (Enter). It changes only the sound under 20 Hz";
        let button = (SWITCH, "DC filter", hint);
        (self.parts).switch(ui, knobs, button, (DC_FILTER, to, is_on), actions);
        let mirror = self.is_mirrored(ui);
        let button = Button::selectable(mirror, "Mirror");
        let response = ui
            .add_enabled_ui(self.is_free(), |ui| ui.add_sized(SWITCH, button))
            .inner
            .hint(
                "Mirror: a drag of a point also moves the point on the other side. Turn it off to \
                 draw an uneven curve",
            )
            .why("Only the curve \"Free\" has points");
        if response.clicked() {
            ui.data_mut(|d| d.insert_temp(mirror_id(), !mirror));
        }
    }

    /// Tell if a drag of a point moves the point on the other side too. It is a
    /// state of the window, not of the project.
    fn is_mirrored(&self, ui: &Ui) -> bool {
        ui.data(|d| d.get_temp(mirror_id())).unwrap_or(true)
    }

    /// Show the menu of the pictures.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let parts = &self.parts;
        let can_draw = !self.is_free() && parts.infos[CURVE].max >= FREE;
        let draw = can_draw.then(|| {
            let mut changes = self.transfer.points().to_vec();
            changes.push((CURVE, FREE));
            Action::Device(DeviceAction::Edit(parts.id, "Draw this curve", changes))
        });
        menu_item(ui, "Draw this curve", draw, actions);
        let points: Vec<usize> = (0..INPUTS.len()).map(|n| POINT + n).collect();
        let name = "Reset the free curve";
        menu_item(ui, name, parts.reset(name, &points), actions);
        let levels = parts.reset("Reset levels", &[DRIVE, OUTPUT, MIX]);
        menu_item(ui, "Reset levels", levels, actions);
        let back = -parts.values[TONE_BEFORE];
        let name = "Tone after takes Tone before back";
        let action = (parts.values[TONE_AFTER] != back)
            .then(|| Action::Device(DeviceAction::Edit(parts.id, name, vec![(TONE_AFTER, back)])));
        menu_item(ui, name, action, actions);
    }

    /// Do the keys of the panel: Up and Down move the output, Page Up and Page
    /// Down the drive, Left and Right choose the curve, Enter turns the DC filter
    /// on or off. Shift gives fine steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let picture::Keys {
            enter,
            steps: [along, up, page],
            fine,
        } = picture::keys(ui);
        let parts = &self.parts;
        if enter {
            let to = 1.0 - parts.values[DC_FILTER];
            actions.push(Action::Device(DeviceAction::Edit(
                parts.id,
                parts.infos[DC_FILTER].name,
                vec![(DC_FILTER, to)],
            )));
        }
        if along != 0.0 {
            actions.push(parts.set(CURVE, parts.values[CURVE] + along));
        }
        let fine = if fine { 0.1 } else { 1.0 };
        for (index, count) in [(OUTPUT, up), (DRIVE, page)] {
            if count != 0.0 {
                actions.push(parts.set(index, parts.values[index] + count * fine));
            }
        }
    }
}

/// The ID of the state of the mirror in the egui memory.
fn mirror_id() -> Id {
    Id::unique("saturator mirror")
}

/// Tell what a curve does.
fn curve_hint(name: &str) -> &'static str {
    match name {
        "Soft" => "Soft: a round clip that starts early",
        "Tape" => "Tape: a round clip that keeps quiet sound",
        "Hard" => "Hard: a clip with a corner",
        "Fold" => "Fold: loud peaks fold back, like a wave folder",
        "Tube" => "Tube: the upper half clips earlier than the lower one. Even harmonics, warm",
        "Diode" => "Diode: the lower half gets much quieter. Strong even harmonics",
        "Fuzz" => "Fuzz: a steep clip with a small gap at quiet sound. It cuts tails",
        _ => "Free: the curve that you draw. Drag its points in the picture",
    }
}

/// Tell what the control with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Drive" => "Drive: the gain before the curve. More of it gives more harmonics",
        "Output" => "Output: the gain after the curve",
        "Mix" => "Mix: less than 100 % adds the dry sound",
        "Tone before" => {
            "Tone before: a tilt before the drive. Up: the high sound drives the curve more and \
             the bass less. Down: the other way round"
        }
        _ => {
            "Tone after: a tilt after the curve. Up is brighter, down is darker. The opposite of \
             Tone before keeps the tone of a quiet sound"
        }
    }
}
