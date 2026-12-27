//! The panels of the effects with an LFO: the chorus-ensemble ([`chorus`]), the
//! phaser-flanger ([`phaser`]) and the auto pan ([`auto_pan`]).
//!
//! The chorus and the phaser have two parts: a picture of the sound and a picture of the
//! movement over one cycle ([`super::lfo_picture`]), each with its knobs. The auto pan has
//! one picture, in which a person draws the shape.
//!
//! While the pointer is on a panel, the keys of its `keys` belong to it.

use eframe::egui::{Button, Ui, Vec2, vec2};
use sounder_dsp::Movement;
use sounder_engine::{DeviceId, DeviceKind};
use sounder_model::DeviceModel;

use super::actions::Action;
use super::info::Hint;
use super::panel_parts::{PanelKnobs, Parts};
use super::{history_picture, large_view};
use crate::controller::Controller;

mod auto_pan;
mod chorus;
mod phaser;

/// The width of the panels in points.
pub const WIDTH: f32 = 680.0;

/// The least width of the part with the movement in points.
const MOVE_WIDTH: f32 = 270.0;

/// The part of a large panel that the movement takes.
const MOVE_PART: f32 = 0.4;

/// The space between the two parts in points.
const GAP: f32 = 8.0;

/// The height of the buttons in points.
const BUTTON_HEIGHT: f32 = 20.0;

/// Tell if a device kind has one of these panels.
pub fn has_panel(kind: DeviceKind) -> bool {
    matches!(
        kind,
        DeviceKind::Chorus | DeviceKind::Phaser | DeviceKind::AutoPan
    )
}

/// Show the panel of a device. In the large view (`large`) the pictures fill the window.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let width = if large {
        ui.available_width().max(WIDTH)
    } else {
        WIDTH
    };
    let parts = Parts::new(controller, device, large, "LFO panel", "Reset value");
    let now = (controller.level_history(device.id)).and_then(|history| history.now());
    let now = now.map(|point| point.movement);
    let height = parts.picture_height(ui, BUTTON_HEIGHT, 1.0);
    let size = vec2(width, height);
    let shown = ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        parts.with_knobs(|knobs| match device.kind {
            DeviceKind::Chorus => {
                two_parts(ui, &chorus::Panel::new(&parts, now), size, knobs, actions);
            }
            DeviceKind::Phaser => {
                two_parts(ui, &phaser::Panel::new(&parts, now), size, knobs, actions);
            }
            _ => auto_pan::Panel::new(&parts, now).show(ui, size, knobs, actions),
        });
    });
    let rect = shown.response.rect;
    if ui.is_rect_visible(rect) {
        watch(ui, controller, device.id);
    }
    if large_view::takes_keys(ui, rect) {
        match device.kind {
            DeviceKind::Chorus => chorus::Panel::new(&parts, now).keys(ui, actions),
            DeviceKind::Phaser => phaser::Panel::new(&parts, now).keys(ui, actions),
            _ => auto_pan::Panel::new(&parts, now).keys(ui, actions),
        }
    }
}

/// Ask the engine for the movement, and paint again while it goes on.
fn watch(ui: &Ui, controller: &Controller, id: DeviceId) {
    history_picture::ask(ui.ctx(), id);
    if (controller.level_history(id)).is_some_and(|history| history.moves()) {
        history_picture::keep_moving(ui.ctx());
    }
}

/// A panel with a picture of the sound and a picture of the movement.
trait TwoParts {
    /// Show the buttons over the picture of the sound.
    fn sound_buttons(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>);

    /// Show the picture of the sound.
    fn sound_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>);

    /// Show the controls over the picture of the movement.
    fn move_buttons(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>);

    /// Show the picture of the movement.
    fn move_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>);

    /// The knobs of both parts.
    fn lists(&self) -> [&'static [(usize, &'static str)]; 2];

    /// Tell what the knob with a label does.
    fn knob_hint(label: &str) -> &'static str;

    fn parts(&self) -> &Parts<'_>;
}

fn two_parts<P: TwoParts>(
    ui: &mut Ui,
    panel: &P,
    size: Vec2,
    knobs: &PanelKnobs<'_>,
    actions: &mut Vec<Action>,
) {
    let side = (size.x * MOVE_PART).round().max(MOVE_WIDTH);
    let main = vec2(size.x - side - GAP, size.y);
    let [sound, movement] = panel.lists();
    ui.vertical(|ui| {
        button_row(ui, main.x, |ui| panel.sound_buttons(ui, knobs, actions));
        panel.sound_picture(ui, main, actions);
        ui.horizontal_top(|ui| {
            (panel.parts()).knobs(ui, knobs, sound, P::knob_hint, actions);
        });
    });
    ui.vertical(|ui| {
        button_row(ui, side, |ui| {
            panel.move_buttons(ui, knobs, actions);
            panel.parts().large_button(ui);
        });
        panel.move_picture(ui, vec2(side, size.y), actions);
        ui.horizontal_top(|ui| {
            (panel.parts()).knobs(ui, knobs, movement, P::knob_hint, actions);
        });
    });
}

/// Show a row of buttons over a picture of `width` points.
fn button_row(ui: &mut Ui, width: f32, show: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.spacing_mut().interact_size.y = BUTTON_HEIGHT;
        // A button with one digit is narrow.
        ui.spacing_mut().button_padding.x = 3.0;
        show(ui);
    });
}

/// A row of buttons for the steps of a parameter.
struct Steps<'a> {
    /// The parameter.
    index: usize,
    /// The step of the first button.
    first: usize,
    /// The width of a button in points.
    width: f32,
    /// The name and the hint of each button.
    names: &'a [(&'a str, &'a str)],
    /// The reason why the buttons are off.
    off: Option<&'a str>,
}

impl Steps<'_> {
    fn show(
        &self,
        ui: &mut Ui,
        parts: &Parts<'_>,
        knobs: &PanelKnobs<'_>,
        actions: &mut Vec<Action>,
    ) {
        let size = vec2(self.width, BUTTON_HEIGHT);
        for (n, (name, hint)) in self.names.iter().enumerate() {
            let to = (self.first + n) as f32;
            if let Some(reason) = self.off {
                off_button(ui, name, size, reason);
            } else {
                let state = (self.index, to, parts.values[self.index] == to);
                parts.switch(ui, knobs, (size, name, hint), state, actions);
            }
        }
    }
}

/// Show a button that is off, with the reason.
fn off_button(ui: &mut Ui, name: &str, size: Vec2, reason: &str) {
    ui.add_enabled(false, Button::new(name).min_size(size))
        .why(reason);
}

/// Show the menu of a parameter with steps.
fn step_menu(
    ui: &mut Ui,
    knobs: &PanelKnobs<'_>,
    index: usize,
    hint: &str,
    actions: &mut Vec<Action>,
) {
    if let Some(response) = knobs.bare().control(ui, index, "", actions) {
        response.hint(hint);
    }
}

/// The hint of a sync menu.
const SYNC: &str = "Sync: the length of a cycle in note values. Free: the knob Rate sets it";

/// The hint of a rate knob next to a sync menu.
const RATE: &str = "Rate: the speed of the LFO while Sync is Free";

/// Give the action that moves the speed of the LFO `count` steps: the note value in
/// sync, else the rate by a sixth of an octave for each step.
fn faster(
    parts: &Parts<'_>,
    rate: usize,
    sync: Option<usize>,
    (count, fine): (f32, f32),
) -> Action {
    match sync.filter(|index| parts.values[*index] > 0.0) {
        // The step under the first note value is "Free": the keys stay in the note values.
        Some(sync) => parts.set(sync, (parts.values[sync] + count).max(1.0)),
        None => parts.set(rate, parts.values[rate] * (count * fine / 6.0).exp2()),
    }
}

/// Give the action that sets some values in an undo step of its own, or `None` if the device
/// has them.
fn edit(parts: &Parts<'_>, label: &'static str, changes: Vec<(usize, f32)>) -> Option<Action> {
    let is_new = changes.iter().any(|(n, value)| parts.values[*n] != *value);
    is_new.then_some(Action::EditDevice(parts.id, label, changes))
}

/// The state of a panel of now: `None` while the engine does not run the device.
type Now = Option<Movement>;
