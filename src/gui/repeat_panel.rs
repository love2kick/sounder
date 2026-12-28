//! The panel of beat repeat: the buttons, the picture of the repeats over the time ([`time`]), the
//! filter of the repeats ([`filter`]) and the knobs.
//!
//! The pictures come from the plan of the engine ([`Plan`]) and from the state that
//! the engine sends ([`RepeatState`]).
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{Response, Ui, Vec2, vec2};
use sounder_dsp::effects::beat_repeat::{
    CHANCE, DECAY, FILTER, FREQUENCY, GATE, GRID, HOLD, INTERVAL, MODE, OFFSET, PITCH_DECAY, Plan,
    QUALITY, TRIPLET, VARIATION, VOLUME,
};
use sounder_dsp::{Playback, RepeatState};
use sounder_model::DeviceModel;
use sounder_ui::wheel;

use super::actions::{Action, DeviceAction};
use super::info::Hint;
use super::panel_parts::{PanelKnobs, Parts, menu_item, panel_width};
use super::panel_window::DevicePanel;
use super::{history_picture, panel_window, picture};
use crate::controller::Controller;

mod filter;
mod time;

/// The width of the panel in points.
const WIDTH: f32 = 750.0;

/// The part of the width that the picture of the repeats takes.
const TIME_PART: f32 = 0.66;

/// The space between the two pictures in points.
const GAP: f32 = 6.0;

/// The height of the buttons over the pictures in points.
const BUTTON_HEIGHT: f32 = 20.0;

/// The change of the chance for each point of a wheel turn.
const CHANCE_PER_POINT: f32 = 0.002;

/// The modes with their hints.
const MODES: [(&str, &str); 3] = [
    ("Mix", "Mix: the repeats play over the input"),
    (
        "Insert",
        "Insert: the repeats play in the place of the input",
    ),
    (
        "Gate",
        "Gate: only the repeats play. The input is silent at all times",
    ),
];

/// The filter types with their hints.
const FILTERS: [(&str, &str); 5] = [
    ("Off", "No filter"),
    ("Band", "Band-pass: keeps the sound around the frequency"),
    ("Low", "Low-pass: keeps the sound under the frequency"),
    ("High", "High-pass: keeps the sound over the frequency"),
    ("Notch", "Notch: takes the sound around the frequency away"),
];

/// The knobs under the picture of the repeats.
const KNOBS: [(usize, &str); 7] = [
    (OFFSET, "Offset"),
    (GATE, "Gate"),
    (CHANCE, "Chance"),
    (VARIATION, "Variation"),
    (DECAY, "Decay"),
    (PITCH_DECAY, "Pitch"),
    (VOLUME, "Volume"),
];

/// The panel and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [1000.0, 440.0], 300.0);

/// Show the panel of a beat repeat. In the large view (`large`) the pictures fill the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let width = panel_width(ui, large, WIDTH);
    let name = "beat repeat panel";
    let parts = Parts::new(controller, device, large, name, "Reset value");
    let now = (controller.level_history(device.id)).and_then(|history| history.now());
    let panel = Panel {
        plan: Plan::new(&parts.values),
        now: now.and_then(|point| match point.playback {
            Playback::Repeat(state) => Some(state),
            _ => None,
        }),
        parts,
    };
    let left = (width * TIME_PART).round();
    let sizes = [left, width - left - GAP];
    let height = panel.parts.picture_height(ui, BUTTON_HEIGHT, 1.0);
    let shown = ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        panel.parts.with_knobs(|knobs| {
            ui.vertical(|ui| {
                button_row(ui, sizes[0], |ui| panel.buttons(ui, knobs, actions));
                panel.time_picture(ui, vec2(sizes[0], height), actions);
                ui.horizontal_top(|ui| {
                    panel.parts.knobs(ui, knobs, &KNOBS, knob_hint, actions);
                });
            });
            ui.vertical(|ui| {
                button_row(ui, sizes[1], |ui| {
                    panel.filter_buttons(ui, knobs, actions);
                    panel.parts.large_button(ui);
                });
                panel.filter_picture(ui, vec2(sizes[1], height), actions);
                ui.horizontal_top(|ui| {
                    let list = [(FREQUENCY, "Freq"), (QUALITY, "Q")];
                    panel.parts.knobs(ui, knobs, &list, knob_hint, actions);
                });
            });
        });
    });
    let rect = shown.response.rect;
    if ui.is_rect_visible(rect) {
        history_picture::watch(ui, controller, device.id);
    }
    if panel_window::takes_keys(ui, rect) {
        panel.keys(ui, actions);
    }
}

fn button_row(ui: &mut Ui, width: f32, show: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.spacing_mut().interact_size.y = BUTTON_HEIGHT;
        show(ui);
    });
}

/// The things that the rows need.
struct Panel<'a> {
    parts: Parts<'a>,
    plan: Plan,
    /// The state of now, while the engine runs the device and the song plays.
    now: Option<RepeatState>,
}

impl Panel<'_> {
    fn is_on(&self, index: usize) -> bool {
        self.parts.values[index] >= 0.5
    }

    /// Show the interval, the grid, the mode and Hold.
    fn buttons(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let menus = [
            (
                INTERVAL,
                "Interval: the time from one start of the repeats to the next one",
            ),
            (
                GRID,
                "Grid: the length of a repeat (Left and Right on the picture)",
            ),
        ];
        for (index, hint) in menus {
            if let Some(response) = knobs.bare().control(ui, index, "", actions) {
                response.hint(hint);
            }
        }
        let toggles = [
            (
                TRIPLET,
                "Triplet",
                "Triplet: a repeat has two thirds of the length of the grid",
            ),
            (
                HOLD,
                "Hold",
                "Hold: repeat from the next line of the grid until you click again, without \
                 Chance and Gate (Enter). Map it to a pad to play it",
            ),
        ];
        let size = vec2(50.0, BUTTON_HEIGHT);
        for (index, name, hint) in toggles {
            let is_on = self.is_on(index);
            let state = (index, if is_on { 0.0 } else { 1.0 }, is_on);
            (self.parts).switch(ui, knobs, (size, name, hint), state, actions);
        }
        ui.add_space(6.0);
        self.steps(ui, knobs, (MODE, 48.0), &MODES, actions);
    }

    fn filter_buttons(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        ui.spacing_mut().button_padding.x = 3.0;
        self.steps(ui, knobs, (FILTER, 38.0), &FILTERS, actions);
    }

    /// Show a button for each step of a parameter.
    fn steps(
        &self,
        ui: &mut Ui,
        knobs: &PanelKnobs<'_>,
        (index, width): (usize, f32),
        names: &[(&str, &str)],
        actions: &mut Vec<Action>,
    ) {
        let size = vec2(width, BUTTON_HEIGHT);
        for (step, (name, hint)) in names.iter().enumerate() {
            let to = step as f32;
            let state = (index, to, self.parts.values[index] == to);
            (self.parts).switch(ui, knobs, (size, name, hint), state, actions);
        }
    }

    /// Change the chance with the wheel over `response`.
    fn turn_chance(&self, ui: &Ui, response: &Response, actions: &mut Vec<Action>) {
        let points = wheel::turn_points(ui, response, self.parts.part_id("wheel"));
        if points != 0.0 {
            let value = self.parts.values[CHANCE] + points * CHANCE_PER_POINT;
            actions.push(self.parts.set(CHANCE, value));
        }
    }

    /// Show the menu of the pictures.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        for (name, list) in [
            ("Reset timing", &[INTERVAL, OFFSET, GRID, GATE, TRIPLET][..]),
            ("Reset chance", &[CHANCE, VARIATION]),
            ("Reset level and pitch", &[VOLUME, DECAY, PITCH_DECAY]),
            ("Reset filter", &[FILTER, FREQUENCY, QUALITY]),
        ] {
            menu_item(ui, name, self.parts.reset(name, list), actions);
        }
    }

    /// Do the keys of the panel: Left and Right change the grid, Up and Down the gate, Page Up and
    /// Page Down the chance, Enter turns Hold on and off.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        let [along, up, page] = keys.steps;
        let parts = &self.parts;
        if keys.enter {
            let to = if self.is_on(HOLD) { 0.0 } else { 1.0 };
            actions.push(DeviceAction::Edit(parts.id, "Hold", vec![(HOLD, to)]).into());
        }
        let chance = if keys.fine { 0.01 } else { 0.05 };
        for (index, change) in [(GRID, -along), (GATE, up), (CHANCE, page * chance)] {
            if change != 0.0 {
                actions.push(parts.set(index, parts.values[index] + change));
            }
        }
    }
}

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Offset" => "Offset: the start of the repeats in the interval in 1/16 notes",
        "Gate" => "Gate: the time from the start to the end of the last repeat in 1/16 notes",
        "Chance" => "Chance: how often the repeats play. 100 % is in each interval",
        "Variation" => {
            "Variation: how often the repeats have half or double the length of the grid"
        }
        "Decay" => "Decay: each repeat is quieter by this part than the one before it",
        "Pitch" => "Pitch decay: each repeat is lower by so many semitones than the one before it",
        "Volume" => "Volume of the repeats",
        "Freq" => "Frequency of the filter of the repeats",
        _ => "Q: a high value makes a narrow filter, or a peak at the edge of a low-pass",
    }
}

/// The size of the rail of the chance, with its space to the picture of the repeats.
const RAIL: Vec2 = vec2(sounder_ui::handle::GRIP.x + 6.0, 3.0);

#[cfg(test)]
mod tests {
    use sounder_dsp::effects::beat_repeat;

    use super::*;

    /// Each step has a button.
    #[test]
    fn the_buttons_have_the_steps_of_the_parameters() {
        let infos = &beat_repeat::PARAMS;
        assert_eq!(infos[MODE].steps, MODES.map(|mode| mode.0));
        assert_eq!(infos[FILTER].steps.len(), FILTERS.len());
        for (step, (name, _)) in infos[FILTER].steps.iter().zip(FILTERS) {
            assert!(step.starts_with(name), "{step} {name}");
        }
    }
}
