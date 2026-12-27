//! The panels of the modulators: the LFO ([`lfo`]), the envelope follower ([`follower`]), the
//! step modulator ([`steps`]) and the random modulator ([`random`]).
//!
//! Each panel has one picture with handles and a row of knobs. In the device box the targets of
//! the modulator ([`super::modulators`]) are to the right of it. The large view of the LFO and of
//! the step modulator also shows the output of the last seconds ([`history`]).
//!
//! While the pointer is on a panel, the keys of its `keys` belong to it.

use eframe::egui::{Rect, Response, Ui, Vec2, pos2, vec2};
use sounder_dsp::TracePoint;
use sounder_engine::DeviceKind;
use sounder_model::DeviceModel;
use sounder_ui::handle::GRIP;
use sounder_ui::wheel;

use super::actions::Action;
use super::lfo_picture::{Drag, LfoHandle};
use super::panel_parts::{PanelKnobs, Parts};
use super::{history_picture, large_view};
use crate::controller::Controller;
use crate::controller::level_history::LevelHistory;

mod follower;
mod history;
mod lfo;
mod random;
mod steps;

/// The width of the panels in points.
pub const WIDTH: f32 = 400.0;

/// The height of the row of buttons in points.
const BUTTON_HEIGHT: f32 = 20.0;

/// The room of the numbers at the left edge of a picture in points.
const NUMBERS: f32 = 30.0;

/// The height of the rows of handles at the top and at the bottom of a picture in points.
const ROW: f32 = 18.0;

/// The part of the height of a large panel that the output of the last seconds takes.
const HISTORY_PART: f32 = 0.35;

/// The part of the range of a value for one point of the wheel: 5 % for 50 points.
const PART_PER_POINT: f32 = 0.001;

/// The time between two frames of a picture that moves while the song stops.
const FRAME: std::time::Duration = std::time::Duration::from_millis(66);

/// Tell if a device kind has one of these panels.
pub fn has_panel(kind: DeviceKind) -> bool {
    kind.is_modulator()
}

/// Show the panel of a modulator. In the large view (`large`) the pictures fill the window.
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
    let parts = Parts::new(controller, device, large, "Modulator panel", "Reset value");
    // The engine does not run a modulator that is off: its last points are old.
    let history = (controller.level_history(device.id)).filter(|_| !device.bypass);
    let live = Live {
        history,
        now: history.and_then(LevelHistory::now).copied(),
    };
    let size = vec2(width, parts.picture_height(ui, BUTTON_HEIGHT, 1.0));
    let shown = ui.vertical(|ui| {
        parts.with_knobs(|knobs| match device.kind {
            DeviceKind::Lfo => lfo::Panel::new(&parts, live).show(ui, size, knobs, actions),
            DeviceKind::EnvelopeFollower => {
                follower::Panel::new(&parts, live).show(ui, size, knobs, actions);
            }
            DeviceKind::StepModulator => {
                steps::Panel::new(&parts, live).show(ui, size, knobs, actions);
            }
            _ => random::Panel::new(&parts, live).show(ui, size, knobs, actions),
        });
    });
    let rect = shown.response.rect;
    if ui.is_rect_visible(rect) {
        history_picture::ask(ui.ctx(), device.id);
        if live.now.is_some() {
            ui.ctx().request_repaint_after(FRAME);
        }
    }
    if large_view::takes_keys(ui, rect) {
        match device.kind {
            DeviceKind::Lfo => lfo::Panel::new(&parts, live).keys(ui, actions),
            DeviceKind::EnvelopeFollower => follower::Panel::new(&parts, live).keys(ui, actions),
            DeviceKind::StepModulator => steps::Panel::new(&parts, live).keys(ui, actions),
            _ => random::Panel::new(&parts, live).keys(ui, actions),
        }
    }
}

/// What the engine tells of a modulator that is on.
#[derive(Clone, Copy)]
struct Live<'a> {
    /// The points of the last seconds.
    history: Option<&'a LevelHistory>,
    /// The state of now while the engine runs the device.
    now: Option<TracePoint>,
}

/// Give the heights of the picture and of the output of the last seconds under it. The device
/// box has no room for the second one.
fn heights(ui: &Ui, parts: &Parts<'_>, height: f32) -> (f32, Option<f32>) {
    if !parts.large {
        return (height, None);
    }
    let lower = (height * HISTORY_PART).round();
    (height - lower - ui.spacing().item_spacing.y, Some(lower))
}

/// Change the parameter `index` with the wheel over a picture.
pub(super) fn turn(
    ui: &Ui,
    parts: &Parts<'_>,
    response: &Response,
    index: usize,
    actions: &mut Vec<Action>,
) {
    let points = wheel::turn_points(ui, response, parts.part_id("wheel"));
    if points != 0.0 {
        let info = &parts.infos[index];
        let part = info.to_normalized(parts.values[index]) + points * PART_PER_POINT;
        actions.push(parts.set(index, info.from_normalized(part.clamp(0.0, 1.0))));
    }
}

/// Give the area of the values in a picture: the space around it has the numbers and the handles.
fn room_of(rect: Rect) -> Rect {
    Rect::from_min_max(
        rect.min + vec2(NUMBERS, ROW),
        rect.max - vec2(GRIP.x + 6.0, ROW),
    )
}

/// The parameters of a speed: the free rate and the note values.
#[derive(Clone, Copy)]
struct Speed {
    rate: usize,
    sync: usize,
}

impl Speed {
    /// Give the parameter that sets the speed now, and the lowest and the highest value on the rail.
    fn now(self, parts: &Parts<'_>) -> (usize, f32, f32) {
        if parts.values[self.sync] > 0.0 {
            // The step 0 is "Free".
            (self.sync, 1.0, parts.infos[self.sync].max)
        } else {
            (self.rate, 0.0, 1.0)
        }
    }

    /// Give the place of the handle on the rail over the width of `room`.
    fn x(self, parts: &Parts<'_>, room: Rect) -> f32 {
        let (index, low, high) = self.now(parts);
        let value = if index == self.rate {
            parts.infos[index].to_normalized(parts.values[index])
        } else {
            parts.values[index]
        };
        room.left() + room.width() * (value - low) / (high - low)
    }

    /// Give the value at a place on the rail.
    fn value(self, parts: &Parts<'_>, room: Rect, x: f32) -> f32 {
        let (index, low, high) = self.now(parts);
        let part = ((x - room.left()) / room.width()).clamp(0.0, 1.0);
        if index == self.rate {
            parts.infos[index].from_normalized(part)
        } else {
            (low + (high - low) * part).round()
        }
    }

    /// Give the handle at the height `y` with its `drag`, which gives [`Self::value`].
    fn handle<'a>(
        self,
        parts: &Parts<'_>,
        room: Rect,
        y: f32,
        drag: &'a dyn Fn(f32) -> f32,
    ) -> LfoHandle<'a> {
        LfoHandle {
            name: "Rate handle",
            text: "R",
            index: self.now(parts).0,
            at: pos2(self.x(parts, room), y),
            is_off: false,
            help: "the speed: slow on the left, fast on the right. With a note value it goes \
                   along the note values",
            drag: Drag::Along(drag),
        }
    }
}

/// Show a control with its name in a cell as high as the knobs.
pub(super) fn named(
    ui: &mut Ui,
    knobs: &PanelKnobs<'_>,
    index: usize,
    hint: &str,
    actions: &mut Vec<Action>,
) {
    use super::info::Hint;
    if let Some(response) = knobs.control(ui, index, "", actions) {
        response.hint(hint);
    }
}

/// The hint of a retrigger menu.
const RETRIGGER: &str = "Retrigger: a note of this track starts the cycle again. Notes: the cycle \
                         repeats. Once: one cycle for each note, then the output stays at its end. \
                         A track without notes (audio, return, master) starts nothing again";

/// The hint of a soften knob.
const SOFTEN: &str = "Soften: the time in which the output goes to a new value. 0 is off";

/// The size of a button over a picture with a width in points.
fn button(width: f32) -> Vec2 {
    vec2(width, BUTTON_HEIGHT)
}
