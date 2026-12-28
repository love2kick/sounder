//! The panel of the filter delay: the buttons of the lines and of the filter types, two pictures
//! and the knobs of the selected line.
//!
//! The picture of the time ([`lines`]) has the repeats of all lines on the left and on the right
//! side. The picture of the frequencies ([`filter`]) has the filter of the selected line over the
//! spectrum. Both come from the formulas of the engine ([`filter_delay::Response`]).
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{Button, Context, Id, Response, Ui, Vec2, vec2};
use sounder_dsp::TracePoint;
use sounder_dsp::effects::echo;
use sounder_dsp::effects::filter_delay::{
    self, DRY, FEEDBACK, FREQUENCY, LINES, PAN, QUALITY, SYNC, TIME, TYPE, VOLUME, line_of, param,
};
use sounder_model::{DeviceModel, LearnTarget};
use sounder_ui::wheel;

use super::actions::{Action, DeviceAction};
use super::delay_panel::FEEDBACK_PER_POINT;
use super::info::Hint;
use super::panel_parts::{PanelKnobs, Parts, menu_item, panel_width};
use super::panel_window::DevicePanel;
use super::{history_picture, knob_link, panel_window, picture};
use crate::controller::Controller;

mod filter;
mod lines;

/// The width of the panel in points.
const WIDTH: f32 = 540.0;

/// The part of the width that the picture of the time takes.
const TIME_PART: f32 = 0.58;

/// The space between the two pictures in points.
const GAP: f32 = 6.0;

/// The size of the button of a line in points.
const LINE_BUTTON: Vec2 = vec2(30.0, 20.0);

/// The size of the button of a filter type in points.
const TYPE_BUTTON: Vec2 = vec2(50.0, 20.0);

/// The numbers of the lines.
const NAMES: [&str; LINES] = ["1", "2", "3"];

/// The inputs of the lines.
const INPUTS: [&str; LINES] = ["left input", "sum of both inputs", "right input"];

/// The short names of the filter types.
const TYPES: [&str; 4] = ["Band", "Low", "High", "Notch"];

/// The knobs of a line.
const KNOBS: [(usize, &str); 6] = [
    (TIME, "Time"),
    (FREQUENCY, "Freq"),
    (QUALITY, "Q"),
    (FEEDBACK, "Feedback"),
    (PAN, "Pan"),
    (VOLUME, "Volume"),
];

/// The panel and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [1000.0, 460.0], 320.0);

/// Show the panel of a filter delay. In the large view (`large`) the pictures fill the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let width = panel_width(ui, large, WIDTH);
    let parts = Parts::new(
        controller,
        device,
        large,
        "filter delay panel",
        "Reset value",
    );
    follow_link(ui, &parts);
    let bpm = controller.tempo_at_position();
    let rate = controller.sample_rate().unwrap_or(48_000) as f32;
    let history = controller.level_history(device.id);
    let panel = Panel {
        line: selected(ui.ctx(), &parts),
        response: filter_delay::Response::new(&parts.values, bpm, rate),
        now: history.and_then(|history| history.now()).copied(),
        bpm,
        rate,
        parts,
    };
    let height = panel.parts.picture_height(ui, LINE_BUTTON.y, 1.0);
    let shown = ui.vertical(|ui| {
        panel.parts.with_knobs(|knobs| {
            panel.buttons(ui, width, knobs, actions);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let time = (width * TIME_PART).round();
                panel.time_picture(ui, vec2(time, height), actions);
                panel.filter_picture(ui, vec2(width - time - GAP, height), actions);
            });
            ui.horizontal_top(|ui| {
                let list = KNOBS.map(|(offset, label)| (panel.index(offset), label));
                panel.parts.knobs(ui, knobs, &list, knob_hint, actions);
                panel.parts.mark(ui);
                let dry = [(DRY, "Dry")];
                panel.parts.knobs(ui, knobs, &dry, knob_hint, actions);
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

/// The ID of the selected line. The panel and the large view share it.
fn selection_id(parts: &Parts<'_>) -> Id {
    Id::unique(("filter delay line", parts.id.0))
}

/// Give the selected line: at first the first one with a sound.
fn selected(ctx: &Context, parts: &Parts<'_>) -> usize {
    let has_sound = |line: &usize| {
        let volume = param(*line, VOLUME);
        parts.values[volume] > parts.infos[volume].min
    };
    ctx.data(|d| d.get_temp::<usize>(selection_id(parts)))
        .or_else(|| (0..LINES).find(has_sound))
        .unwrap_or(0)
}

fn select(ctx: &Context, parts: &Parts<'_>, line: usize) {
    ctx.data_mut(|d| d.insert_temp(selection_id(parts), line));
}

/// Select the line whose knob a modulator or an automation lane looks for.
fn follow_link(ui: &Ui, parts: &Parts<'_>) {
    let learn = |index| Some(LearnTarget::Device(parts.id, index));
    let wanted = knob_link::wanted_index(ui.ctx(), parts.infos.len(), learn);
    if let Some((line, _)) = wanted.and_then(line_of) {
        select(ui.ctx(), parts, line);
    }
}

/// The things that the rows need.
struct Panel<'a> {
    parts: Parts<'a>,
    /// The selected line, from 0.
    line: usize,
    response: filter_delay::Response,
    /// The levels of now, while the engine runs the device.
    now: Option<TracePoint>,
    /// The tempo at the position of the song in quarter notes per minute.
    bpm: f64,
    /// The sample rate of the engine in Hz.
    rate: f32,
}

impl Panel<'_> {
    /// Give the parameter index of an offset of the selected line.
    fn index(&self, offset: usize) -> usize {
        param(self.line, offset)
    }

    /// Give the value of an offset of the selected line.
    fn value(&self, offset: usize) -> f32 {
        self.parts.values[self.index(offset)]
    }

    fn is_synced(&self, line: usize) -> bool {
        self.parts.values[param(line, SYNC)] > 0.0
    }

    /// Show the lines, the note value and the filter types of the selected line, and Large.
    fn buttons(&self, ui: &mut Ui, width: f32, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().interact_size.y = LINE_BUTTON.y;
            for (line, name) in NAMES.into_iter().enumerate() {
                let button = Button::selectable(line == self.line, name);
                let hint = format!(
                    "Line {name}: a delay of the {}. The knobs, the note value and the filter \
                     type belong to the selected line (Enter: the next line)",
                    INPUTS[line]
                );
                if ui.add_sized(LINE_BUTTON, button).hint(hint).clicked() {
                    select(ui.ctx(), &self.parts, line);
                }
            }
            ui.add_space(6.0);
            let sync = self.index(SYNC);
            if let Some(response) = knobs.bare().control(ui, sync, "", actions) {
                response.hint(
                    "The time of the line as a note value at the tempo of the song, or Off for \
                     the knob Time",
                );
            }
            ui.add_space(6.0);
            for (step, name) in TYPES.into_iter().enumerate() {
                let to = step as f32;
                let button = (TYPE_BUTTON, name, type_hint(step));
                let state = (self.index(TYPE), to, self.value(TYPE) == to);
                self.parts.switch(ui, knobs, button, state, actions);
            }
            self.parts.large_button(ui);
        });
    }

    /// Change the feedback of the selected line with the wheel over `response`.
    fn turn_feedback(&self, ui: &Ui, response: &Response, actions: &mut Vec<Action>) {
        let points = wheel::turn_points(ui, response, self.parts.part_id("wheel"));
        if points != 0.0 {
            let value = self.value(FEEDBACK) + points * FEEDBACK_PER_POINT;
            actions.push(self.parts.set(self.index(FEEDBACK), value));
        }
    }

    /// Show the menu of the pictures.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let all: [usize; 8] = std::array::from_fn(|offset| self.index(offset));
        for (name, list) in [
            ("Reset line", &all[..]),
            ("Reset filter", &[all[TYPE], all[FREQUENCY], all[QUALITY]]),
        ] {
            menu_item(ui, name, self.parts.reset(name, list), actions);
        }
        let volume = self.index(VOLUME);
        let off = self.parts.infos[volume].min;
        let name = "Turn line off";
        let changes = vec![(volume, off)];
        let is_on = self.parts.values[volume] > off;
        let action = is_on.then_some(Action::Device(DeviceAction::Edit(
            self.parts.id,
            name,
            changes,
        )));
        menu_item(ui, name, action, actions);
    }

    /// Do the keys of the panel for the selected line: Left and Right change the time by a
    /// semitone step or by a note value, Up and Down the volume, Page Up and Page Down the
    /// feedback, Enter selects the next line. Shift gives fine steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        let [along, up, page] = keys.steps;
        let fine = if keys.fine { 0.1 } else { 1.0 };
        if keys.enter {
            select(ui.ctx(), &self.parts, (self.line + 1) % LINES);
        }
        let mut set = |offset: usize, value: f32| {
            actions.push(self.parts.set(self.index(offset), value));
        };
        if along != 0.0 {
            if self.is_synced(self.line) {
                let last = echo::SYNC_STEPS.len() as f32 - 1.0;
                set(SYNC, (self.value(SYNC) + along).clamp(1.0, last));
            } else {
                set(TIME, self.value(TIME) * (along * fine / 12.0).exp2());
            }
        }
        if up != 0.0 {
            set(VOLUME, self.value(VOLUME) + up * fine);
        }
        if page != 0.0 {
            let step = if keys.fine { 0.01 } else { 0.05 };
            set(FEEDBACK, self.value(FEEDBACK) + page * step);
        }
    }
}

/// Tell what the button of a filter type does.
fn type_hint(step: usize) -> &'static str {
    match step {
        0 => "Band-pass: keeps the sound around the frequency. Each repeat is narrower",
        1 => "Low-pass: keeps the sound under the frequency. Each repeat is darker",
        2 => "High-pass: keeps the sound over the frequency. Each repeat is thinner",
        _ => "Notch: takes the sound around the frequency away. Each repeat has a wider hole",
    }
}

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Time" => "Time: the time of the line while its note value is Off",
        "Freq" => "Frequency of the filter in the line",
        "Q" => "Q: a high value makes a narrow filter, or a peak at the edge of a low-pass",
        "Feedback" => "Feedback: the level of each next repeat of the line",
        "Pan" => "Pan: the place of the line between the left and the right side",
        "Volume" => "Volume of the line. The lowest value turns it off",
        _ => "Dry: the level of the input in the output",
    }
}
