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

use eframe::egui::{Id, Pos2, Rect, Response, Sense, Stroke, Ui, vec2};
use sounder_dsp::ParamInfo;
use sounder_dsp::effects::echo::{self, Repeat};
use sounder_engine::{DeviceId, model_params};
use sounder_model::{DeviceModel, LearnTarget};
use sounder_ui::wheel;

use super::actions::{Action, DeviceAction};
use super::info::Hint;
use super::large_view;
use super::params::{Knobs, MacroSource, ParamTarget};
use super::picture::{self, Shown, Spot};
use super::theme::Palette;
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
pub const WIDTH: f32 = 480.0;

/// The lowest and the highest pictures in the device panel in points.
const HEIGHTS: (f32, f32) = (80.0, 170.0);

/// The part of the width that the picture of the time takes.
const TIME_PART: f32 = 0.63;

/// The space between the two pictures in points.
const GAP: f32 = 6.0;

/// The height of the buttons in points.
const ROW: f32 = 20.0;

/// The scale of the knobs in the device panel: two rows fit under the pictures.
const KNOB_SCALE: f32 = 0.85;

/// The space between two controls in points.
const KNOB_GAP: f32 = 4.0;

/// The width of the line between two groups of controls in points.
const MARK: f32 = 5.0;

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

/// Show the panel of a delay. In the large view (`large`) the pictures fill
/// the window.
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
    let rate = controller.sample_rate().unwrap_or(48_000) as f32;
    let bpm = controller.tempo_at_position();
    let width = if large {
        ui.available_width().max(WIDTH)
    } else {
        WIDTH
    };
    let one_row = large && width >= ONE_ROW_WIDTH;
    let response = echo::Response::new(&values, bpm, rate);
    let panel = Panel {
        controller,
        id: device.id,
        infos,
        repeats: response.repeats(),
        response,
        values,
        bpm,
        rate,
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
    let rest = ROW + rows * panel.knob_height() + (rows + 3.0) * gap;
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
                let time = (width * TIME_PART).round();
                panel.time_picture(ui, vec2(time, height), actions);
                panel.filter_picture(ui, vec2(width - time - GAP, height), actions);
            });
            if one_row {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = KNOB_GAP;
                    panel.knobs(ui, knobs, &MAIN, actions);
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(MARK, panel.knob_height()), Sense::hover());
                    let line = Stroke::new(1.0, Palette::of_ui(ui).grid_line);
                    ui.painter().vline(rect.center().x, rect.y_range(), line);
                    panel.knobs(ui, knobs, &LOOP, actions);
                });
            } else {
                for list in [&MAIN[..], &LOOP[..]] {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = KNOB_GAP;
                        panel.knobs(ui, knobs, list, actions);
                    });
                }
            }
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
    id: DeviceId,
    infos: &'static [ParamInfo],
    /// The numbers of the pictures.
    response: echo::Response,
    repeats: Vec<Repeat>,
    /// All parameter values.
    values: Vec<f32>,
    /// The tempo at the position of the song in quarter notes per minute.
    bpm: f64,
    /// The sample rate in Hz.
    rate: f32,
    large: bool,
    /// The scale of the knobs.
    scale: f32,
}

impl Panel<'_> {
    /// Give an ID for a part of the panel. The large view has its own IDs.
    fn part_id(&self, part: &str) -> Id {
        Id::unique(("delay", part, self.id.0, self.large))
    }

    fn knob_height(&self) -> f32 {
        sounder_ui::knob::KNOB_CELL.y * self.scale
    }

    fn is_on(&self, index: usize) -> bool {
        self.values[index] >= 0.5
    }

    /// Give the note value, or `None` if Sync is off.
    fn note(&self) -> Option<Note> {
        let step = self.values[echo::SYNC] as usize;
        (step > 0).then(|| Note {
            step: step.min(echo::SYNC_STEPS.len() - 1),
            is_triplet: self.is_on(echo::TRIPLET),
        })
    }

    /// Give a value as text, for example `35 %`.
    fn text(&self, index: usize) -> String {
        self.infos[index].format(self.values[index])
    }

    /// Give the action that sets one value in the range of its parameter.
    fn set(&self, index: usize, value: f32) -> Action {
        DeviceAction::Param(self.id, index, self.infos[index].clamp(value)).into()
    }

    /// Give the action that sets some values in an undo step of its own, or
    /// `None` without a change.
    fn edit(&self, label: &'static str, changes: Vec<(usize, f32)>) -> Option<Action> {
        let is_new = |(index, value): &(usize, f32)| self.values[*index] != *value;
        (changes.iter().any(is_new)).then_some(DeviceAction::Edit(self.id, label, changes).into())
    }

    /// Give the action that turns a switch.
    fn toggle(&self, label: &'static str, index: usize) -> Option<Action> {
        let to = if self.is_on(index) { 0.0 } else { 1.0 };
        self.edit(label, vec![(index, to)])
    }

    /// Give the action of a double-click on the handle of a parameter.
    fn reset(&self, index: usize) -> Option<Action> {
        let default = |index: usize| (index, self.infos[index].default);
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
        } else if index == echo::MOD_RATE && self.values[echo::MODULATION] == 0.0 {
            Some(NO_MODULATION)
        } else if is_blur && !self.response.has_diffusion() {
            Some(SHORT)
        } else {
            None
        }
    }

    /// Make the knobs and give them to `show`.
    fn with_knobs(&self, show: impl FnOnce(&PanelKnobs<'_>)) {
        let id = self.id;
        let learn = |index| Some(LearnTarget::Device(id, index));
        let action = |index, value| Action::Device(DeviceAction::Param(id, index, value));
        let target = ParamTarget {
            learn: &learn as &dyn Fn(usize) -> Option<LearnTarget>,
            action: &action as &dyn Fn(usize, f32) -> Action,
            favorites_of: None,
            favorites: Vec::new(),
            mapping: (self.controller.rack_of_device(id))
                .map(|owner| (owner, MacroSource::Device(id))),
        };
        let reasons = |index: usize| self.reason(index);
        let salt = self.part_id("knobs");
        let knobs = Knobs::new(self.controller, salt, self.infos, &self.values, &target)
            .with_reasons(&reasons)
            .styled(sounder_ui::knob::KnobStyle::Ring, self.scale);
        show(&knobs);
    }

    fn knobs(
        &self,
        ui: &mut Ui,
        knobs: &PanelKnobs<'_>,
        list: &[(usize, &str)],
        actions: &mut Vec<Action>,
    ) {
        for (index, label) in list {
            let response = knobs.control_labeled(ui, *index, label, actions);
            if let Some(response) = response {
                response.hint(control_hint(*index));
            }
        }
    }

    /// Change the feedback with the wheel over `response`.
    fn turn_feedback(&self, ui: &Ui, response: &Response, actions: &mut Vec<Action>) {
        let wheel = wheel::turn_points(ui, response, self.part_id("wheel"));
        if wheel != 0.0 && !self.is_on(echo::FREEZE) {
            let value = self.values[echo::FEEDBACK] + wheel * FEEDBACK_PER_POINT;
            actions.push(self.set(echo::FEEDBACK, value));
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
        let mut shown = picture::handle(ui, room, self.part_id(spot.name), spot, place, || {
            self.infos[spot.index].to_normalized(self.values[spot.index])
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
        shown.response.context_menu(|ui| self.menu(ui, actions));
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
                let time = self.values[echo::TIME] * 2.0_f32.powf(step / 12.0);
                actions.push(self.set(echo::TIME, time));
            }
        }
        let step = if fine { 0.01 } else { 0.05 };
        if up != 0.0 {
            actions.push(self.set(echo::MIX, self.values[echo::MIX] + up * step));
        }
        if page != 0.0 && is_free {
            let value = self.values[echo::FEEDBACK] + page * step;
            actions.push(self.set(echo::FEEDBACK, value));
        }
    }
}

/// Give a part of 1 as a text in percent.
fn percent(part: f32) -> String {
    format!("{:.0} %", part * 100.0)
}

#[cfg(test)]
mod tests;
