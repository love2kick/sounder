//! The panel of the reverb: the type, two pictures and the knobs.
//!
//! The rows: the types with Freeze and Large, the two pictures, and the knobs
//! in two rows (one row in a wide large view). The picture of the time has the
//! early reflections as lines and the tail as an area that falls to -90 dB.
//! The picture of the frequency has the decay time over the frequency and the
//! two cuts. All numbers come from the tables, the gains and the filters of the
//! engine ([`reverb::Response`]). The bars at the edges of the time picture are
//! the live level of the wet sound and the live ducking.
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{Pos2, Rect, Ui, Vec2, vec2};
use sounder_dsp::effects::reverb::{self, Kind};
use sounder_model::DeviceModel;

use super::actions::{Action, DeviceAction};
use super::panel_parts::{Parts, panel_width};
use super::panel_window::{self, DevicePanel};
use super::picture::{self, Shown, Spot};
use crate::controller::Controller;

mod hints;
mod tail;
mod time_picture;
mod tone_picture;
mod types;

use self::hints::control_hint;

/// The width of the panel in points.
const WIDTH: f32 = 480.0;

/// The part of the width that the picture of the time takes.
const TIME_PART: f32 = 0.61;

/// The space between the two pictures in points.
const GAP: f32 = 6.0;

/// The size of the button of a type in points.
const TYPE_BUTTON: Vec2 = vec2(60.0, 20.0);

/// The width in points from which the large view has all knobs in one row.
const ONE_ROW_WIDTH: f32 = 880.0;

/// The level in dB at the bottom of the time picture. A tail starts at -10 to
/// -35 dB, so the end of its decay is in the picture.
const FLOOR_DB: f32 = -90.0;

/// The change of the level in dB in the decay time.
const DECAY_DB: f32 = -60.0;

/// The frequencies in Hz of the lines "L", the tail and "H" of the time picture.
const LINES_HZ: [f32; 3] = [100.0, 1_000.0, 8_000.0];

/// The first row of the knobs: the parameters and their labels.
const SPACE: [(usize, &str); 8] = [
    (reverb::DECAY, "Decay"),
    (reverb::SIZE, "Size"),
    (reverb::PRE_DELAY, "Pre-delay"),
    (reverb::DIFFUSION, "Diffusion"),
    (reverb::MODULATION, "Modulation"),
    (reverb::BALANCE, "Balance"),
    (reverb::WIDTH, "Width"),
    (reverb::MIX, "Mix"),
];

/// The second row of the knobs.
const TONE: [(usize, &str); 7] = [
    (reverb::LOW_DECAY, "Low decay"),
    (reverb::LOW_FREQ, "Low freq"),
    (reverb::DAMPING, "Damping"),
    (reverb::HIGH_FREQ, "High freq"),
    (reverb::LOW_CUT, "Low cut"),
    (reverb::HIGH_CUT, "High cut"),
    (reverb::DUCKING, "Ducking"),
];

/// The parameters that act only on a tail that decays.
const TAIL_PARAMS: [usize; 7] = [
    reverb::DECAY,
    reverb::DIFFUSION,
    reverb::MODULATION,
    reverb::LOW_DECAY,
    reverb::LOW_FREQ,
    reverb::DAMPING,
    reverb::HIGH_FREQ,
];

const ONLY_CLASSIC: &str =
    "Classic has only Size, Damping, Width, Pre-delay and Mix. Select another type.";
const FROZEN: &str = "Freeze holds the tail. Turn Freeze off.";
const NO_TAIL: &str = "Balance is at early only: the tail is off.";
const NO_LOW: &str = "Low decay is 1.0x.";
const NO_HIGH: &str = "Damping is 0.";

/// The panel and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [900.0, 520.0], 360.0).quiet();

/// Show the panel of a reverb. In the large view (`large`) the pictures fill
/// the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let width = panel_width(ui, large, WIDTH);
    let mut parts = Parts::new(controller, device, large, "reverb", "");
    let one_row = parts.fit_one_row(width, ONE_ROW_WIDTH);
    let rate = controller.sample_rate().unwrap_or(48_000) as f32;
    let panel = Panel {
        kind: Kind::from_value(parts.values[reverb::TYPE]),
        response: reverb::Response::new(&parts.values, rate),
        parts,
        rate,
    };
    let rows = if one_row { 1.0 } else { 2.0 };
    let height = panel.parts.picture_height(ui, TYPE_BUTTON.y, rows);
    let shown = ui.vertical(|ui| {
        let reasons = |index: usize| panel.reason(index);
        panel.parts.with_dim_knobs(&reasons, |knobs| {
            panel.types(ui, width, knobs, actions);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let time = (width * TIME_PART).round();
                panel.time_picture(ui, vec2(time, height), actions);
                panel.tone_picture(ui, vec2(width - time - GAP, height), actions);
            });
            let groups: [&[_]; 2] = [&SPACE, &TONE];
            let hint = |index| control_hint(panel.kind, index);
            let parts = &panel.parts;
            parts.knob_rows(ui, knobs, (groups, one_row), hint, actions);
        });
    });
    if panel_window::takes_keys(ui, shown.response.rect) {
        panel.keys(ui, actions);
    }
}

/// The things that the rows need.
struct Panel<'a> {
    parts: Parts<'a>,
    kind: Kind,
    /// The numbers of the pictures.
    response: reverb::Response,
    /// The sample rate in Hz.
    rate: f32,
}

impl Panel<'_> {
    fn is_classic(&self) -> bool {
        self.kind == Kind::Classic
    }

    fn is_frozen(&self) -> bool {
        !self.is_classic() && self.parts.values[reverb::FREEZE] >= 0.5
    }

    /// Tell if the balance leaves no tail.
    fn is_early_only(&self) -> bool {
        !self.is_classic() && self.parts.values[reverb::BALANCE] <= -1.0
    }

    /// Give the action that sets one value in an undo step of its own, or
    /// `None` without a change.
    fn edit(&self, label: &'static str, index: usize, value: f32) -> Option<Action> {
        (self.parts.values[index] != value).then(|| {
            Action::Device(DeviceAction::Edit(
                self.parts.id,
                label,
                vec![(index, value)],
            ))
        })
    }

    /// Give the action that sets one value to its default.
    fn reset(&self, index: usize) -> Option<Action> {
        self.edit("Reset reverb value", index, self.parts.infos[index].default)
    }

    fn set_kind(&self, kind: Kind) -> Option<Action> {
        self.edit("Reverb type", reverb::TYPE, kind.value())
    }

    /// Give the action of the button Freeze and of Enter. Classic has no freeze.
    fn toggle_freeze(&self) -> Option<Action> {
        let to = if self.is_frozen() { 0.0 } else { 1.0 };
        (!self.is_classic()).then(|| self.edit("Freeze", reverb::FREEZE, to))?
    }

    /// Give the parameter that sets the length of the tail.
    fn length_param(&self) -> usize {
        if self.is_classic() {
            reverb::SIZE
        } else {
            reverb::DECAY
        }
    }

    /// Give the decay time in seconds of the tail on the picture (1 kHz).
    fn length(&self) -> f32 {
        self.response.decay_seconds(LINES_HZ[1])
    }

    /// Give the action that sets the decay time in seconds of the tail on the
    /// picture. The damping makes it a little shorter than Decay.
    fn set_length(&self, seconds: f32) -> Action {
        self.parts
            .set(self.length_param(), self.length_value(seconds))
    }

    /// Give the value of the length parameter for a tail of `seconds`.
    fn length_value(&self, seconds: f32) -> f32 {
        self.search(self.length_param(), |response| {
            response.decay_seconds(LINES_HZ[1]) < seconds
        })
    }

    /// Give the value of the parameter `index` at which `under` changes from
    /// `true` to `false`.
    fn search(&self, index: usize, under: impl Fn(&reverb::Response) -> bool) -> f32 {
        self.search_from(self.parts.values.clone(), index, under)
    }

    /// Search like [`Panel::search`] with other `values` of the parameters.
    fn search_from(
        &self,
        mut values: Vec<f32>,
        index: usize,
        under: impl Fn(&reverb::Response) -> bool,
    ) -> f32 {
        let info = &self.parts.infos[index];
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..14 {
            let middle = (low + high) / 2.0;
            values[index] = info.from_normalized(middle);
            if under(&reverb::Response::new(&values, self.rate)) {
                low = middle;
            } else {
                high = middle;
            }
        }
        // The ends of the range are exact.
        if low == 0.0 {
            info.min
        } else if high == 1.0 {
            info.max
        } else {
            info.from_normalized((low + high) / 2.0)
        }
    }

    /// Tell why a control is dim, or `None`.
    fn reason(&self, index: usize) -> Option<&'static str> {
        if self.is_classic() {
            return (index >= reverb::DECAY).then_some(ONLY_CLASSIC);
        }
        let shapes_tail = TAIL_PARAMS.contains(&index);
        if shapes_tail && self.is_early_only() {
            Some(NO_TAIL)
        } else if shapes_tail && self.is_frozen() {
            Some(FROZEN)
        } else if index == reverb::LOW_FREQ && self.parts.values[reverb::LOW_DECAY] == 1.0 {
            Some(NO_LOW)
        } else if index == reverb::HIGH_FREQ && self.parts.values[reverb::DAMPING] == 0.0 {
            Some(NO_HIGH)
        } else {
            None
        }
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
        let shown = picture::handle(ui, room, self.parts.part_id(spot.name), spot, place, || {
            self.parts.infos[spot.index].to_normalized(self.parts.values[spot.index])
        });
        if shown.response.double_clicked() {
            actions.extend(self.reset(spot.index));
        }
        let menu = |ui: &mut Ui, actions: &mut Vec<Action>| self.menu(ui, actions);
        (self.parts).learn_menu(&shown.response, &[spot.index], actions, menu);
        shown
    }

    /// Do the keys of the panel: Left and Right change the decay by a
    /// semitone step, Up and Down the mix, Page Up and Page Down the
    /// pre-delay, Enter turns Freeze on or off. Shift gives fine steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let picture::Keys {
            enter,
            steps: [along, up, page],
            fine,
        } = picture::keys(ui);
        if enter {
            actions.extend(self.toggle_freeze());
        }
        if along != 0.0 {
            let step = along * if fine { 0.1 } else { 1.0 };
            let ratio = 2.0_f32.powf(step / 12.0);
            actions.push(if self.is_classic() {
                self.set_length(self.length() * ratio)
            } else {
                self.parts
                    .set(reverb::DECAY, self.parts.values[reverb::DECAY] * ratio)
            });
        }
        if up != 0.0 {
            let step = if fine { 0.01 } else { 0.05 };
            actions.push(
                self.parts
                    .set(reverb::MIX, self.parts.values[reverb::MIX] + up * step),
            );
        }
        if page != 0.0 {
            let step = if fine { 0.001 } else { 0.005 };
            let value = self.parts.values[reverb::PRE_DELAY] + page * step;
            actions.push(self.parts.set(reverb::PRE_DELAY, value));
        }
    }
}
