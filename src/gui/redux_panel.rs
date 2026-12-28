//! The panel of the redux: its steps, its frequencies, and the knobs.
//!
//! The rows: the buttons of the cuts with Large, the pictures, and the knobs. The
//! left picture has a sine after the device ([`steps`]). The right one has the
//! spectrum of the output, the two cuts and half of the new rate ([`tones`]).
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{Button, Ui, Vec2, vec2};
use sounder_dsp::effects::redux::{
    BITS, CUT_AFTER, CUT_BEFORE, CUT_OFF, DITHER, JITTER, MIX, RATE,
};
use sounder_model::DeviceModel;

use super::actions::{Action, DeviceAction};
use super::info::Hint;
use super::panel_parts::{Parts, menu_item, panel_width};
use super::panel_window::DevicePanel;
use super::{panel_window, picture};
use crate::controller::Controller;

mod steps;
mod tones;

/// The width of the panel in points.
const WIDTH: f32 = 500.0;

/// The part of the width that the picture of the steps takes.
const STEPS_PART: f32 = 0.45;

/// The space between the pictures in points.
const GAP: f32 = 6.0;

/// The size of a button in points.
const BUTTON: Vec2 = vec2(100.0, 20.0);

/// The names of the actions of the cuts.
const AT_HALF: &str = "Cuts at half";
const CUTS_OFF: &str = "Cuts off";

/// The groups of the knobs.
const KNOBS: [&[(usize, &str)]; 3] = [
    &[(BITS, "Bits"), (RATE, "Rate"), (JITTER, "Jitter")],
    &[(CUT_BEFORE, "Cut before"), (CUT_AFTER, "Cut after")],
    &[(DITHER, "Dither"), (MIX, "Mix")],
];

/// The panel and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [900.0, 480.0], 320.0);

/// Show the panel of a redux. In the large view (`large`) the pictures fill
/// the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let width = panel_width(ui, large, WIDTH);
    let panel = Panel {
        parts: Parts::new(controller, device, large, "redux panel", "Reset value"),
        sample_rate: controller.sample_rate().unwrap_or(48_000) as f32,
    };
    let height = panel.parts.picture_height(ui, BUTTON.y, 1.0);
    let shown = ui.vertical(|ui| {
        panel.buttons(ui, width, actions);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let side = (width * STEPS_PART).round();
            panel.step_picture(ui, vec2(side, height), actions);
            panel.tone_picture(ui, vec2(width - side - GAP, height), actions);
        });
        panel.parts.with_knobs(|knobs| {
            ui.horizontal_top(|ui| {
                for (n, list) in KNOBS.iter().enumerate() {
                    if n > 0 {
                        panel.parts.mark(ui);
                    }
                    panel.parts.knobs(ui, knobs, list, knob_hint, actions);
                }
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
    /// The sample rate of the engine in Hz.
    sample_rate: f32,
}

impl Panel<'_> {
    /// Give the action that sets both cuts to half of the new rate, or `None`
    /// if they are there.
    fn cuts_at_half(&self) -> Option<Action> {
        let half = self.parts.values[RATE] / 2.0;
        let changes = [CUT_BEFORE, CUT_AFTER].map(|i| (i, self.parts.infos[i].clamp(half)));
        let is_there = (changes.iter()).all(|(i, hz)| self.parts.values[*i] == *hz);
        (!is_there)
            .then(|| Action::Device(DeviceAction::Edit(self.parts.id, AT_HALF, changes.to_vec())))
    }

    /// Give the action that turns both cuts off, or `None` if they are off.
    fn cuts_off(&self) -> Option<Action> {
        self.parts.reset(CUTS_OFF, &[CUT_BEFORE, CUT_AFTER])
    }

    /// Show the buttons of the cuts and Large.
    fn buttons(&self, ui: &mut Ui, width: f32, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().interact_size.y = BUTTON.y;
            for (name, action, hint) in [
                (
                    AT_HALF,
                    self.cuts_at_half(),
                    "Set both cuts to half of the Rate: less sound folds back, and the steps get \
                     round",
                ),
                (
                    CUTS_OFF,
                    self.cuts_off(),
                    "Turn both cuts off: the raw sound",
                ),
            ] {
                if ui.add_sized(BUTTON, Button::new(name)).hint(hint).clicked() {
                    actions.extend(action);
                }
            }
            self.parts.large_button(ui);
        });
    }

    /// Show the menu of the pictures.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        menu_item(ui, AT_HALF, self.cuts_at_half(), actions);
        menu_item(ui, CUTS_OFF, self.cuts_off(), actions);
        let steps = self
            .parts
            .reset("Reset steps", &[BITS, RATE, JITTER, DITHER]);
        menu_item(ui, "Reset steps", steps, actions);
    }

    /// Do the keys of the panel: Up and Down change the bits, Left and Right the
    /// rate by a semitone, Page Up and Page Down the dither. Shift gives fine steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let picture::Keys {
            enter: _,
            steps: [along, up, page],
            fine,
        } = picture::keys(ui);
        let fine = if fine { 0.1 } else { 1.0 };
        let value = |index: usize| self.parts.values[index];
        let rate = value(RATE) * (along * fine / 12.0).exp2();
        for (index, count, to) in [
            (BITS, up, value(BITS) + up * fine),
            (RATE, along, rate),
            (DITHER, page, value(DITHER) + 0.1 * page * fine),
        ] {
            if count != 0.0 {
                actions.push(self.parts.set(index, to));
            }
        }
    }

    /// Tell if a cut is off.
    fn is_off(&self, cut: usize) -> bool {
        self.parts.values[cut] >= CUT_OFF
    }
}

/// Tell what the control with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Bits" => "Bits: less bits give less and larger steps, and more noise",
        "Rate" => "Rate: the new sample rate. Sound over half of it folds back to other pitches",
        "Jitter" => "Jitter: random changes of the sample time. It makes the sound rough",
        "Cut before" => {
            "High cut before the steps: less sound folds back. 12 dB for each octave. 20 kHz is off"
        }
        "Cut after" => {
            "High cut after the steps: it rounds the edges. 12 dB for each octave. 20 kHz is off"
        }
        "Dither" => {
            "Dither: noise before the rounding. A quiet sound fades into a soft noise, not into \
             harsh steps. 100 % is noise of one step. Silence stays silence"
        }
        _ => "Mix: less than 100 % adds the dry sound",
    }
}
