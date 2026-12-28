//! The panel of the grain delay: the note value and the number of grains, two pictures and the knobs.
//!
//! The picture of the time ([`cloud`]) has the repeats and the grains that play over the time and
//! the pitch. The picture of the sides ([`stereo`]) has them over the pan and the level. The
//! grains come from the engine ([`sounder_dsp::TracePoint::grains`]), the repeats from its
//! formulas ([`grain_delay::Response`]).
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{Response, Ui, Vec2, vec2};
use sounder_dsp::effects::echo;
use sounder_dsp::effects::grain_delay::{
    self, FEEDBACK, FREQUENCY, GRAINS, MIX, PITCH, RANDOM_PITCH, REVERSE, SPRAY, SPREAD, SYNC, TIME,
};
use sounder_dsp::{Grain, TracePoint};
use sounder_model::DeviceModel;
use sounder_ui::wheel;

use super::actions::{Action, DeviceAction};
use super::delay_panel::FEEDBACK_PER_POINT;
use super::info::Hint;
use super::panel_parts::{PanelKnobs, Parts, menu_item, panel_width};
use super::panel_window::DevicePanel;
use super::{history_picture, panel_window, picture};
use crate::controller::Controller;

mod cloud;
mod stereo;

/// The width of the panel in points.
const WIDTH: f32 = 540.0;

/// The part of the width that the picture of the time takes.
const TIME_PART: f32 = 0.66;

/// The space between the two pictures in points.
const GAP: f32 = 6.0;

/// The size of the button of a number of grains in points.
const COUNT_BUTTON: Vec2 = vec2(64.0, 20.0);

/// The numbers of grains.
const COUNTS: [&str; 3] = ["2 grains", "4 grains", "8 grains"];

/// The level in dB under which the window shows no grains: the sound is over.
const SILENT_DB: f32 = -90.0;

/// The knobs of the place of a grain, and the other ones.
const KNOBS: [&[(usize, &str)]; 2] = [
    &[
        (TIME, "Time"),
        (SPRAY, "Spray"),
        (FREQUENCY, "Frequency"),
        (PITCH, "Pitch"),
        (RANDOM_PITCH, "Random"),
        (REVERSE, "Reverse"),
    ],
    &[(SPREAD, "Spread"), (FEEDBACK, "Feedback"), (MIX, "Mix")],
];

/// The values that have a random part.
const RANDOM: [usize; 4] = [SPRAY, RANDOM_PITCH, REVERSE, SPREAD];

/// The panel and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [1000.0, 460.0], 320.0).quiet();

/// Show the panel of a grain delay. In the large view (`large`) the pictures fill the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let width = panel_width(ui, large, WIDTH);
    let parts = Parts::new(controller, device, large, "grain panel", "Reset value");
    let bpm = controller.tempo_at_position();
    let history = controller.level_history(device.id);
    let panel = Panel {
        response: grain_delay::Response::new(&parts.values, bpm),
        now: history.and_then(|history| history.now()).copied(),
        bpm,
        parts,
    };
    let height = panel.parts.picture_height(ui, COUNT_BUTTON.y, 1.0);
    let shown = ui.vertical(|ui| {
        panel.parts.with_knobs(|knobs| {
            panel.buttons(ui, width, knobs, actions);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let time = (width * TIME_PART).round();
                panel.time_picture(ui, vec2(time, height), actions);
                panel.stereo_picture(ui, vec2(width - time - GAP, height), actions);
            });
            ui.horizontal_top(|ui| {
                panel.parts.knobs(ui, knobs, KNOBS[0], knob_hint, actions);
                panel.parts.mark(ui);
                panel.parts.knobs(ui, knobs, KNOBS[1], knob_hint, actions);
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

/// The things that the rows need.
struct Panel<'a> {
    parts: Parts<'a>,
    response: grain_delay::Response,
    /// The state of now, while the engine runs the device.
    now: Option<TracePoint>,
    /// The tempo at the position of the song in quarter notes per minute.
    bpm: f64,
}

impl Panel<'_> {
    fn is_synced(&self) -> bool {
        self.parts.values[SYNC] > 0.0
    }

    /// Give the grains that play a sound now.
    fn grains(&self) -> impl Iterator<Item = Grain> {
        let now = self.now.filter(|point| point.level > SILENT_DB);
        now.into_iter().flat_map(|point| point.grains()).flatten()
    }

    /// Show the note value, the numbers of grains and Large.
    fn buttons(&self, ui: &mut Ui, width: f32, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().interact_size.y = COUNT_BUTTON.y;
            if let Some(response) = knobs.bare().control(ui, SYNC, "", actions) {
                response.hint(
                    "The time as a note value at the tempo of the song, or Off for the knob Time",
                );
            }
            ui.add_space(6.0);
            for (step, name) in COUNTS.into_iter().enumerate() {
                let to = step as f32;
                let hint = "Grains: how many grains play at the same time. More grains make a \
                            smoother and denser sound (Enter: the next number)";
                let state = (GRAINS, to, self.parts.values[GRAINS] == to);
                let button = (COUNT_BUTTON, name, hint);
                self.parts.switch(ui, knobs, button, state, actions);
            }
            self.parts.large_button(ui);
        });
    }

    /// Change the feedback with the wheel over `response`.
    fn turn_feedback(&self, ui: &Ui, response: &Response, actions: &mut Vec<Action>) {
        let points = wheel::turn_points(ui, response, self.parts.part_id("wheel"));
        if points != 0.0 {
            let value = self.parts.values[FEEDBACK] + points * FEEDBACK_PER_POINT;
            actions.push(self.parts.set(FEEDBACK, value));
        }
    }

    /// Show the menu of the pictures.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let reset = |name: &'static str, list: &[usize]| (name, self.parts.reset(name, list));
        let still: Vec<(usize, f32)> = (RANDOM.into_iter())
            .filter(|index| self.parts.values[*index] != 0.0)
            .map(|index| (index, 0.0))
            .collect();
        let name = "No random values";
        let stop = (!still.is_empty()).then_some(Action::Device(DeviceAction::Edit(
            self.parts.id,
            name,
            still,
        )));
        for (name, action) in [
            reset("Reset time and pitch", &[SYNC, TIME, PITCH]),
            reset(
                "Reset grains",
                &[GRAINS, FREQUENCY, SPRAY, RANDOM_PITCH, REVERSE, SPREAD],
            ),
            (name, stop),
        ] {
            menu_item(ui, name, action, actions);
        }
    }

    /// Do the keys of the panel: Left and Right change the time by a semitone step or by a note
    /// value, Up and Down the pitch, Page Up and Page Down the feedback, Enter the number of
    /// grains. Shift gives fine steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        let [along, up, page] = keys.steps;
        let (parts, fine) = (&self.parts, if keys.fine { 0.1 } else { 1.0 });
        if keys.enter {
            let next = (parts.values[GRAINS] + 1.0) % COUNTS.len() as f32;
            let changes = vec![(GRAINS, next)];
            actions.push(DeviceAction::Edit(parts.id, "Grains", changes).into());
        }
        if along != 0.0 {
            actions.push(if self.is_synced() {
                let last = echo::SYNC_STEPS.len() as f32 - 1.0;
                parts.set(SYNC, (parts.values[SYNC] + along).clamp(1.0, last))
            } else {
                parts.set(TIME, parts.values[TIME] * (along * fine / 12.0).exp2())
            });
        }
        if up != 0.0 {
            actions.push(parts.set(PITCH, parts.values[PITCH] + up * fine));
        }
        if page != 0.0 {
            let step = if keys.fine { 0.01 } else { 0.05 };
            actions.push(parts.set(FEEDBACK, parts.values[FEEDBACK] + page * step));
        }
    }
}

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Time" => "Time: the time of the first grains while Sync is Off",
        "Spray" => "Spray: each grain starts later by a random time up to this one",
        "Frequency" => {
            "Frequency: how fast the grains follow each other. It sets their length too: 20 Hz are \
             grains of 50 ms"
        }
        "Pitch" => "Pitch: each turn through the feedback shifts the sound again",
        "Random" => {
            "Random pitch: each grain has its own pitch, up to so many semitones higher or lower"
        }
        "Reverse" => "Reverse: the part of the grains that play backward",
        "Spread" => "Spread: each grain has its own place between the left and the right side",
        "Feedback" => "Feedback: the level of each next repeat",
        _ => "Mix: the dry sound against the grains",
    }
}
