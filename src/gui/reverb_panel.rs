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

use eframe::egui::{Id, Pos2, Rect, Sense, Stroke, Ui, Vec2, vec2};
use sounder_dsp::ParamInfo;
use sounder_dsp::effects::reverb::{self, Kind};
use sounder_engine::{DeviceId, model_params};
use sounder_model::{DeviceModel, LearnTarget};

use super::actions::{Action, DeviceAction};
use super::info::Hint;
use super::large_view;
use super::params::{Knobs, MacroSource, ParamTarget};
use super::picture::{self, Shown, Spot};
use super::theme::Palette;
use crate::controller::Controller;

mod hints;
mod tail;
mod time_picture;
mod tone_picture;
mod types;

use self::hints::control_hint;

/// The width of the panel in points.
pub const WIDTH: f32 = 480.0;

/// The lowest and the highest pictures in the device panel in points.
const HEIGHTS: (f32, f32) = (80.0, 170.0);

/// The part of the width that the picture of the time takes.
const TIME_PART: f32 = 0.61;

/// The space between the two pictures in points.
const GAP: f32 = 6.0;

/// The size of the button of a type in points.
const TYPE_BUTTON: Vec2 = vec2(60.0, 20.0);

/// The scale of the knobs in the device panel: two rows fit under the pictures.
const KNOB_SCALE: f32 = 0.85;

/// The space between two controls in points.
const KNOB_GAP: f32 = 4.0;

/// The width of the line between two groups of controls in points.
const MARK: f32 = 5.0;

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

/// Show the panel of a reverb. In the large view (`large`) the pictures fill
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
    let width = if large {
        ui.available_width().max(WIDTH)
    } else {
        WIDTH
    };
    let one_row = large && width >= ONE_ROW_WIDTH;
    let panel = Panel {
        controller,
        id: device.id,
        infos,
        kind: Kind::from_value(values[reverb::TYPE]),
        response: reverb::Response::new(&values, rate),
        values,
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
    let rest = TYPE_BUTTON.y + rows * panel.knob_height() + (rows + 3.0) * gap;
    let room = ui.available_height() - rest;
    let height = if large {
        room.max(HEIGHTS.1)
    } else {
        room.clamp(HEIGHTS.0, HEIGHTS.1)
    };
    let shown = ui.vertical(|ui| {
        panel.with_knobs(|knobs| {
            panel.types(ui, width, knobs, actions);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let time = (width * TIME_PART).round();
                panel.time_picture(ui, vec2(time, height), actions);
                panel.tone_picture(ui, vec2(width - time - GAP, height), actions);
            });
            if one_row {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = KNOB_GAP;
                    panel.knobs(ui, knobs, &SPACE, actions);
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(MARK, panel.knob_height()), Sense::hover());
                    let line = Stroke::new(1.0, Palette::of_ui(ui).grid_line);
                    ui.painter().vline(rect.center().x, rect.y_range(), line);
                    panel.knobs(ui, knobs, &TONE, actions);
                });
            } else {
                for list in [&SPACE[..], &TONE[..]] {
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
    kind: Kind,
    /// The numbers of the pictures.
    response: reverb::Response,
    /// All parameter values.
    values: Vec<f32>,
    /// The sample rate in Hz.
    rate: f32,
    large: bool,
    /// The scale of the knobs.
    scale: f32,
}

impl Panel<'_> {
    /// Give an ID for a part of the panel. The large view has its own IDs.
    fn part_id(&self, part: &str) -> Id {
        Id::unique(("reverb", part, self.id.0, self.large))
    }

    fn knob_height(&self) -> f32 {
        sounder_ui::knob::KNOB_CELL.y * self.scale
    }

    fn is_classic(&self) -> bool {
        self.kind == Kind::Classic
    }

    fn is_frozen(&self) -> bool {
        !self.is_classic() && self.values[reverb::FREEZE] >= 0.5
    }

    /// Tell if the balance leaves no tail.
    fn is_early_only(&self) -> bool {
        !self.is_classic() && self.values[reverb::BALANCE] <= -1.0
    }

    /// Give a value as text, for example `2.00 s`.
    fn text(&self, index: usize) -> String {
        self.infos[index].format(self.values[index])
    }

    /// Give the action that sets one value in the range of its parameter.
    fn set(&self, index: usize, value: f32) -> Action {
        DeviceAction::Param(self.id, index, self.infos[index].clamp(value)).into()
    }

    /// Give the action that sets one value in an undo step of its own, or
    /// `None` without a change.
    fn edit(&self, label: &'static str, index: usize, value: f32) -> Option<Action> {
        (self.values[index] != value)
            .then(|| Action::Device(DeviceAction::Edit(self.id, label, vec![(index, value)])))
    }

    /// Give the action that sets one value to its default.
    fn reset(&self, index: usize) -> Option<Action> {
        self.edit("Reset reverb value", index, self.infos[index].default)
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
        let index = self.length_param();
        let value = self.search(index, |response| {
            response.decay_seconds(LINES_HZ[1]) < seconds
        });
        self.set(index, value)
    }

    /// Give the value of the parameter `index` at which `under` changes from
    /// `true` to `false`.
    fn search(&self, index: usize, under: impl Fn(&reverb::Response) -> bool) -> f32 {
        let info = &self.infos[index];
        let mut values = self.values.clone();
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
        } else if index == reverb::LOW_FREQ && self.values[reverb::LOW_DECAY] == 1.0 {
            Some(NO_LOW)
        } else if index == reverb::HIGH_FREQ && self.values[reverb::DAMPING] == 0.0 {
            Some(NO_HIGH)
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
                response.hint(control_hint(self.kind, *index));
            }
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
        let shown = picture::handle(ui, room, self.part_id(spot.name), spot, place, || {
            self.infos[spot.index].to_normalized(self.values[spot.index])
        });
        if shown.response.double_clicked() {
            actions.extend(self.reset(spot.index));
        }
        shown.response.context_menu(|ui| self.menu(ui, actions));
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
                self.set(reverb::DECAY, self.values[reverb::DECAY] * ratio)
            });
        }
        if up != 0.0 {
            let step = if fine { 0.01 } else { 0.05 };
            actions.push(self.set(reverb::MIX, self.values[reverb::MIX] + up * step));
        }
        if page != 0.0 {
            let step = if fine { 0.001 } else { 0.005 };
            let value = self.values[reverb::PRE_DELAY] + page * step;
            actions.push(self.set(reverb::PRE_DELAY, value));
        }
    }
}
