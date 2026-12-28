//! The panel of the delay: the note value and the switches, two pictures and
//! the knobs.
//!
//! The picture of the time has two lanes: the left side over the centre line
//! and the right side under it. Each repeat is a bar: its length is the level
//! (0 to -60 dB, with the Mix), its shade is the tone. The picture of the filter
//! has the loop filter after one and after four turns. All numbers come from
//! the functions of the engine ([`echo::Response`]). The bars at the edges of
//! the time picture are the live level of the wet sound and the live ducking.
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{Pos2, Rect, Response, Ui, vec2};
use sounder_dsp::effects::echo::{self, Repeat};
use sounder_model::DeviceModel;
use sounder_ui::wheel;

use super::actions::{Action, DeviceAction};
use super::panel_parts::{Parts, panel_width};
use super::panel_window::{self, DevicePanel};
use super::picture::{self, Shown, Spot};
use crate::controller::Controller;

mod filter_picture;
mod hints;
mod note;
mod repeats;
mod switches;
mod time_picture;

use self::hints::control_hint;
use self::note::Note;
pub use self::time_picture::MIX_PER_DRAG;

/// The width of the panel in points.
const WIDTH: f32 = 480.0;

/// The part of the width that the picture of the time takes.
const TIME_PART: f32 = 0.63;

/// The space between the two pictures in points.
const GAP: f32 = 6.0;

/// The height of the buttons in points.
const ROW: f32 = 20.0;

/// The width in points from which the large view has all knobs in one row.
const ONE_ROW_WIDTH: f32 = 880.0;

/// The level in dB at the centre line of the time picture.
const FLOOR_DB: f32 = -60.0;

/// The feedback for one point of the wheel: 2 % for a step.
pub const FEEDBACK_PER_POINT: f32 = 0.0005;

/// The first row of the knobs: the parameters and their labels.
const MAIN: [(usize, &str); 8] = [
    (echo::TIME, "Time"),
    (echo::RIGHT_TIME, "Right time"),
    (echo::FEEDBACK, "Feedback"),
    (echo::WIDTH, "Width"),
    (echo::LOW_CUT, "Low cut"),
    (echo::HIGH_CUT, "High cut"),
    (echo::DUCKING, "Ducking"),
    (echo::MIX, "Mix"),
];

/// The second row of the knobs.
const LOOP: [(usize, &str); 4] = [
    (echo::DRIVE, "Drive"),
    (echo::MODULATION, "Modulation"),
    (echo::MOD_RATE, "Mod rate"),
    (echo::DIFFUSION, "Diffusion"),
];

const FROZEN: &str = "Freeze holds the loop. Turn Freeze off.";
const SYNCED: &str = "Sync sets the time. Set Sync to Off.";
const NO_SYNC: &str = "Triplet needs Sync.";
const NO_MODULATION: &str = "Modulation is 0.";
const SHORT: &str = "The time is under 40 ms.";
const REVERSED: &str = "Reverse has no modulation and no diffusion.";

/// The panel and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [900.0, 520.0], 360.0).quiet();

/// Show the panel of a delay. In the large view (`large`) the pictures fill
/// the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let width = panel_width(ui, large, WIDTH);
    let mut parts = Parts::new(controller, device, large, "delay", "");
    let one_row = parts.fit_one_row(width, ONE_ROW_WIDTH);
    let rate = controller.sample_rate().unwrap_or(48_000) as f32;
    let bpm = controller.tempo_at_position();
    let response = echo::Response::new(&parts.values, bpm, rate);
    let panel = Panel {
        parts,
        repeats: response.repeats(),
        response,
        bpm,
        rate,
    };
    let rows = if one_row { 1.0 } else { 2.0 };
    let height = panel.parts.picture_height(ui, ROW, rows);
    let shown = ui.vertical(|ui| {
        let reasons = |index: usize| panel.reason(index);
        panel.parts.with_dim_knobs(&reasons, |knobs| {
            panel.switches(ui, width, knobs, actions);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let time = (width * TIME_PART).round();
                panel.time_picture(ui, vec2(time, height), actions);
                panel.filter_picture(ui, vec2(width - time - GAP, height), actions);
            });
            let groups: [&[_]; 2] = [&MAIN, &LOOP];
            let parts = &panel.parts;
            parts.knob_rows(ui, knobs, (groups, one_row), control_hint, actions);
        });
    });
    if panel_window::takes_keys(ui, shown.response.rect) {
        panel.keys(ui, actions);
    }
}

/// The things that the rows need.
struct Panel<'a> {
    parts: Parts<'a>,
    /// The numbers of the pictures.
    response: echo::Response,
    repeats: Vec<Repeat>,
    /// The tempo at the position of the song in quarter notes per minute.
    bpm: f64,
    /// The sample rate in Hz.
    rate: f32,
}

impl Panel<'_> {
    fn is_on(&self, index: usize) -> bool {
        self.parts.values[index] >= 0.5
    }

    /// Give the note value, or `None` if Sync is off.
    fn note(&self) -> Option<Note> {
        let step = self.parts.values[echo::SYNC] as usize;
        (step > 0).then(|| Note {
            step: step.min(echo::SYNC_STEPS.len() - 1),
            is_triplet: self.is_on(echo::TRIPLET),
        })
    }

    /// Give the action that sets some values in an undo step of its own, or
    /// `None` without a change.
    fn edit(&self, label: &'static str, changes: Vec<(usize, f32)>) -> Option<Action> {
        let is_new = |(index, value): &(usize, f32)| self.parts.values[*index] != *value;
        (changes.iter().any(is_new))
            .then_some(DeviceAction::Edit(self.parts.id, label, changes).into())
    }

    /// Give the action that turns a switch.
    fn toggle(&self, label: &'static str, index: usize) -> Option<Action> {
        let to = if self.is_on(index) { 0.0 } else { 1.0 };
        self.edit(label, vec![(index, to)])
    }

    /// Give the action of a double-click on the handle of a parameter.
    fn reset(&self, index: usize) -> Option<Action> {
        let default = |index: usize| (index, self.parts.infos[index].default);
        let changes = if index == echo::TIME && self.note().is_some() {
            vec![default(echo::SYNC), default(echo::TRIPLET)]
        } else {
            vec![default(index)]
        };
        self.edit("Reset delay value", changes)
    }

    /// Give the action that sets the note value, or Sync off for `None`.
    fn set_note(&self, note: Option<Note>) -> Option<Action> {
        let changes = note.map_or_else(|| vec![(echo::SYNC, 0.0)], Note::changes);
        self.edit("Delay note value", changes)
    }

    /// Tell why a control is dim, or `None`.
    fn reason(&self, index: usize) -> Option<&'static str> {
        const FREE: [usize; 5] = [
            echo::FREEZE,
            echo::MIX,
            echo::DUCKING,
            echo::WIDTH,
            echo::PING_PONG,
        ];
        let is_blur = index == echo::DIFFUSION;
        let is_swing = index == echo::MODULATION || index == echo::MOD_RATE;
        if self.is_on(echo::FREEZE) && !FREE.contains(&index) {
            Some(FROZEN)
        } else if index == echo::TIME && self.note().is_some() {
            Some(SYNCED)
        } else if index == echo::TRIPLET && self.note().is_none() {
            Some(NO_SYNC)
        } else if (is_blur || is_swing) && self.is_on(echo::REVERSE) {
            Some(REVERSED)
        } else if index == echo::MOD_RATE && self.parts.values[echo::MODULATION] == 0.0 {
            Some(NO_MODULATION)
        } else if is_blur && !self.response.has_diffusion() {
            Some(SHORT)
        } else {
            None
        }
    }

    /// Change the feedback with the wheel over `response`.
    fn turn_feedback(&self, ui: &Ui, response: &Response, actions: &mut Vec<Action>) {
        let wheel = wheel::turn_points(ui, response, self.parts.part_id("wheel"));
        if wheel != 0.0 && !self.is_on(echo::FREEZE) {
            let value = self.parts.values[echo::FEEDBACK] + wheel * FEEDBACK_PER_POINT;
            actions.push(self.parts.set(echo::FEEDBACK, value));
        }
    }

    /// Show a handle and take its drag from `place`, its wheel and its double-click.
    fn handle(
        &self,
        ui: &Ui,
        room: Rect,
        spot: &Spot,
        place: Pos2,
        actions: &mut Vec<Action>,
    ) -> Shown {
        let mut shown =
            picture::handle(ui, room, self.parts.part_id(spot.name), spot, place, || {
                self.parts.infos[spot.index].to_normalized(self.parts.values[spot.index])
            });
        if self.is_on(echo::FREEZE) {
            shown.place = None;
        } else if shown.response.double_clicked() {
            actions.extend(self.reset(spot.index));
        }
        let is_cut = spot.index == echo::LOW_CUT || spot.index == echo::HIGH_CUT;
        if !is_cut {
            self.turn_feedback(ui, &shown.response, actions);
        }
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        (self.parts).learn_menu(&shown.response, &[spot.index], actions, menu);
        shown
    }

    /// Do the keys of the panel: Left and Right select the next note value
    /// or change the free time by a semitone step, Up and Down change the mix,
    /// Page Up and Page Down the feedback, Enter turns Freeze on or off.
    /// Shift gives fine steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let picture::Keys {
            enter,
            steps: [along, up, page],
            fine,
        } = picture::keys(ui);
        if enter {
            actions.extend(self.toggle("Freeze", echo::FREEZE));
        }
        let is_free = !self.is_on(echo::FREEZE);
        if along != 0.0 && is_free {
            if let Some(note) = self.note() {
                let notes = Note::all();
                let to = Note::nearest(note.beats()) as f32 + along;
                let to = to.clamp(0.0, (notes.len() - 1) as f32) as usize;
                actions.extend(self.set_note(Some(notes[to])));
            } else {
                let step = along * if fine { 0.1 } else { 1.0 };
                let time = self.parts.values[echo::TIME] * 2.0_f32.powf(step / 12.0);
                actions.push(self.parts.set(echo::TIME, time));
            }
        }
        let step = if fine { 0.01 } else { 0.05 };
        if up != 0.0 {
            actions.push(
                self.parts
                    .set(echo::MIX, self.parts.values[echo::MIX] + up * step),
            );
        }
        if page != 0.0 && is_free {
            let value = self.parts.values[echo::FEEDBACK] + page * step;
            actions.push(self.parts.set(echo::FEEDBACK, value));
        }
    }
}

/// Give a part of 1 as a text in percent.
fn percent(part: f32) -> String {
    format!("{:.0} %", part * 100.0)
}

#[cfg(test)]
mod tests;
