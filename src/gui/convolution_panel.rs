//! The panel of the convolution reverb: the impulse, two pictures and the knobs.
//!
//! The rows: the factory spaces with the impulse file and Large, the two
//! pictures, and the knobs in two rows (one row in a wide large view). The
//! picture of the time ([`time`]) has the impulse that the engine plays. The
//! picture of the frequency ([`tone`]) has the shelves and the cuts of the wet sound.
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{self, Button, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2, vec2};
use sounder_dsp::ParamInfo;
use sounder_dsp::effects::convolution;
use sounder_engine::{DeviceId, model_params};
use sounder_model::{DeviceModel, LearnTarget};
use sounder_plugin::Owner;

use super::actions::{Action, DeviceAction, DialogAction};
use super::info::Hint;
use super::params::{Knobs, MacroSource, ParamTarget};
use super::picture::{self, Shown, Spot};
use super::theme::Palette;
use super::{browser, large_view};
use crate::controller::{Controller, Place};

mod time;
mod tone;

/// The width of the panel in points.
pub const WIDTH: f32 = 480.0;

/// The width in points from which the large view has all knobs in one row.
pub const ONE_ROW_WIDTH: f32 = 930.0;

/// The lowest and the highest pictures in the device panel in points.
const HEIGHTS: (f32, f32) = (80.0, 170.0);

/// The part of the width that the picture of the time takes.
const TIME_PART: f32 = 0.61;

/// The space between the two pictures in points.
const GAP: f32 = 6.0;

/// The size of the button of a space in points.
const SPACE_BUTTON: Vec2 = vec2(50.0, 20.0);

/// The size of the button of the impulse file in points.
const FILE_BUTTON: Vec2 = vec2(190.0, 20.0);

/// The scale of the knobs in the device panel: two rows fit under the pictures.
const KNOB_SCALE: f32 = 0.85;

/// The space between two controls in points.
const KNOB_GAP: f32 = 4.0;

/// The width of the line between two groups of controls in points.
const MARK: f32 = 5.0;

/// The first row of the knobs: the parameters and their labels.
const IMPULSE: [(usize, &str); 8] = [
    (convolution::START, "Start"),
    (convolution::LENGTH, "Length"),
    (convolution::FADE_IN, "Fade in"),
    (convolution::FADE_OUT, "Fade out"),
    (convolution::STRETCH, "Stretch"),
    (convolution::PRE_DELAY, "Pre-delay"),
    (convolution::DRY, "Dry"),
    (convolution::WET, "Wet"),
];

/// The second row of the knobs.
const TONE: [(usize, &str); 8] = [
    (convolution::LOW_GAIN, "Low gain"),
    (convolution::LOW_FREQ, "Low freq"),
    (convolution::HIGH_GAIN, "High gain"),
    (convolution::HIGH_FREQ, "High freq"),
    (convolution::LOW_CUT, "Low cut"),
    (convolution::HIGH_CUT, "High cut"),
    (convolution::WIDTH, "Width"),
    (convolution::DUCKING, "Ducking"),
];

const FILE_IS_ON: &str = "The impulse file plays. Remove it (✕) to use a factory space.";
const NO_LOW: &str = "Low gain is 0 dB.";
const NO_HIGH: &str = "High gain is 0 dB.";

/// Show the panel of a convolution reverb. In the large view (`large`) the
/// pictures fill the window.
pub fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let infos = model_params(device);
    let value = |n: usize| device.params.get(n).copied().unwrap_or(infos[n].default);
    let width = if large {
        ui.available_width().max(WIDTH)
    } else {
        WIDTH
    };
    let one_row = large && width >= ONE_ROW_WIDTH;
    let panel = Panel {
        controller,
        device,
        id: device.id,
        infos,
        values: (0..infos.len()).map(value).collect(),
        rate: controller.sample_rate().unwrap_or(48_000) as f32,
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
    let rest = SPACE_BUTTON.y + rows * panel.knob_height() + (rows + 3.0) * gap;
    let room = ui.available_height() - rest;
    let height = if large {
        room.max(HEIGHTS.1)
    } else {
        room.clamp(HEIGHTS.0, HEIGHTS.1)
    };
    let shown = ui.vertical(|ui| {
        panel.with_knobs(|knobs| {
            panel.sources(ui, width, knobs, actions);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let time = (width * TIME_PART).round();
                panel.time_picture(ui, vec2(time, height), actions);
                panel.tone_picture(ui, vec2(width - time - GAP, height), actions);
            });
            panel.knob_rows(ui, knobs, one_row, actions);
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
    device: &'a DeviceModel,
    id: DeviceId,
    infos: &'static [ParamInfo],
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
        Id::unique(("convolution", part, self.id.0, self.large))
    }

    fn knob_height(&self) -> f32 {
        sounder_ui::knob::KNOB_CELL.y * self.scale
    }

    /// Give a value as text, for example `1.50 x`.
    fn text(&self, index: usize) -> String {
        self.infos[index].format(self.values[index])
    }

    /// Give the default of a parameter as text.
    fn default_text(&self, index: usize) -> String {
        self.infos[index].format(self.infos[index].default)
    }

    fn is_default(&self, index: usize) -> bool {
        self.values[index] == self.infos[index].default
    }

    /// Give the action that sets one value in the range of its parameter.
    fn set(&self, index: usize, value: f32) -> Action {
        Action::Device(DeviceAction::Param(
            self.id,
            index,
            self.infos[index].clamp(value),
        ))
    }

    /// Give the action that sets two values in one undo step.
    fn set_both(&self, changes: [(usize, f32); 2]) -> Action {
        let changes = changes.map(|(index, value)| (index, self.infos[index].clamp(value)));
        Action::Device(DeviceAction::Params(self.id, changes.to_vec()))
    }

    /// Give the action that sets some values to their defaults in an undo step
    /// of its own, or `None` if they have them.
    fn reset(&self, label: &'static str, indices: &[usize]) -> Option<Action> {
        let changes: Vec<(usize, f32)> = (indices.iter())
            .filter(|index| !self.is_default(**index))
            .map(|index| (*index, self.infos[*index].default))
            .collect();
        (!changes.is_empty()).then_some(Action::Device(DeviceAction::Edit(self.id, label, changes)))
    }

    /// Tell why a control is dim, or `None`.
    fn reason(&self, index: usize) -> Option<&'static str> {
        match index {
            convolution::LOW_FREQ if self.is_default(convolution::LOW_GAIN) => Some(NO_LOW),
            convolution::HIGH_FREQ if self.is_default(convolution::HIGH_GAIN) => Some(NO_HIGH),
            _ => None,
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

    /// Show the knobs in one row with a line between the groups, or in two rows.
    fn knob_rows(
        &self,
        ui: &mut Ui,
        knobs: &PanelKnobs<'_>,
        one_row: bool,
        actions: &mut Vec<Action>,
    ) {
        if !one_row {
            for list in [&IMPULSE, &TONE] {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = KNOB_GAP;
                    self.knobs(ui, knobs, list, actions);
                });
            }
            return;
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = KNOB_GAP;
            self.knobs(ui, knobs, &IMPULSE, actions);
            let (rect, _) = ui.allocate_exact_size(vec2(MARK, self.knob_height()), Sense::hover());
            let line = Stroke::new(1.0, Palette::of_ui(ui).grid_line);
            ui.painter().vline(rect.center().x, rect.y_range(), line);
            self.knobs(ui, knobs, &TONE, actions);
        });
    }

    fn knobs(
        &self,
        ui: &mut Ui,
        knobs: &PanelKnobs<'_>,
        list: &[(usize, &str)],
        actions: &mut Vec<Action>,
    ) {
        for (index, label) in list {
            if let Some(response) = knobs.control_labeled(ui, *index, label, actions) {
                response.hint(control_hint(*index));
            }
        }
    }

    /// Show the buttons of the factory spaces, the impulse file and Large.
    fn sources(&self, ui: &mut Ui, width: f32, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let file = self.device.impulse.as_ref();
        ui.horizontal(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().interact_size.y = SPACE_BUTTON.y;
            let space = convolution::space(&self.values);
            ui.add_enabled_ui(file.is_none(), |ui| {
                for (number, name) in convolution::SPACES.into_iter().enumerate() {
                    let button = Button::selectable(file.is_none() && number == space, name);
                    let response = ui
                        .add_sized(SPACE_BUTTON, button)
                        .hint("A factory space: the impulse without a file")
                        .on_disabled_hover_text(FILE_IS_ON);
                    if knobs.attach(ui, &response, convolution::SPACE, actions)
                        && response.clicked()
                        && number != space
                    {
                        let change = vec![(convolution::SPACE, number as f32)];
                        actions.push(DeviceAction::Edit(self.id, "Space", change).into());
                    }
                }
            });
            self.file_button(ui, actions);
            let remove = ui
                .add_enabled(file.is_some(), Button::new("✕"))
                .hint("Remove the impulse file: the factory space plays")
                .on_disabled_hover_text("No impulse file: the factory space plays.");
            if remove.clicked() {
                actions.push(DeviceAction::Impulse(self.id, None).into());
            }
            if !self.large {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    large_view::button(ui, self.id);
                });
            }
        });
    }

    /// Show the button with the name of the impulse file. A click loads a
    /// file, and an audio file from the browser drops on it.
    fn file_button(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let file = self.device.impulse.as_ref().and_then(|f| f.file_name());
        let text = match &file {
            Some(name) => name.to_string_lossy().into_owned(),
            None => "Load impulse…".to_owned(),
        };
        let button = Button::selectable(file.is_some(), text).truncate();
        let response = ui.add_sized(FILE_BUTTON, button).hint(
            "The impulse file. Click to load one (WAV, FLAC), or drop an audio file from the \
             browser here",
        );
        if response.clicked() {
            actions.push(DialogAction::Impulse(self.id).into());
        }
        let place = Place::Replace(Owner::Device(self.id));
        browser::accept_drop(ui, &response, self.controller, place, actions);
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
            actions.extend(self.reset("Reset reverb value", &[spot.index]));
        }
        shown.response.context_menu(|ui| self.menu(ui, actions));
        shown
    }

    /// Show the menu of the pictures.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        if ui.button("Load impulse file…").clicked() {
            actions.push(DialogAction::Impulse(self.id).into());
            ui.close();
        }
        ui.separator();
        let impulse = IMPULSE.map(|(index, _)| index);
        let impulse = &impulse[..5];
        let tone = TONE.map(|(index, _)| index);
        for (name, label, indices) in [
            ("Whole impulse", "Whole impulse", impulse),
            ("Flat tone", "Flat tone", &tone[..6]),
        ] {
            let action = self.reset(label, indices);
            if ui
                .add_enabled(action.is_some(), Button::new(name))
                .clicked()
            {
                actions.extend(action);
                ui.close();
            }
        }
    }

    /// Do the keys of the panel: Left and Right change the length of the
    /// impulse, Up and Down the wet level, Page Up and Page Down the
    /// pre-delay. Shift gives fine steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let picture::Keys {
            steps: [along, up, page],
            fine,
            ..
        } = picture::keys(ui);
        for (index, count, step, small) in [
            (convolution::LENGTH, along, 0.02, 0.002),
            (convolution::WET, up, 0.05, 0.01),
            (convolution::PRE_DELAY, page, 5.0, 1.0),
        ] {
            if count != 0.0 {
                let step = if fine { small } else { step };
                actions.push(self.set(index, self.values[index] + count * step));
            }
        }
    }
}

/// Tell what a control does.
fn control_hint(index: usize) -> &'static str {
    match index {
        convolution::START => "Start: cuts the first part of the impulse",
        convolution::LENGTH => "Length of the part that sounds, of the whole impulse",
        convolution::FADE_IN => "Fade in: the impulse starts soft",
        convolution::FADE_OUT => "Fade out: the impulse ends soft",
        convolution::STRETCH => {
            "Stretch: more is a longer, larger and darker space, less is a shorter, brighter one"
        }
        convolution::PRE_DELAY => "Pre-delay: the time before the wet sound",
        convolution::DRY => "Dry: the level of the sound without the reverb",
        convolution::WET => "Wet: the level of the reverb",
        convolution::LOW_GAIN => "Low gain: the level of the wet sound under Low freq",
        convolution::LOW_FREQ => "Low freq: Low gain acts under this frequency",
        convolution::HIGH_GAIN => "High gain: the level of the wet sound above High freq",
        convolution::HIGH_FREQ => "High freq: High gain acts above this frequency",
        convolution::LOW_CUT => "Low cut of the wet sound. 20 Hz is off",
        convolution::HIGH_CUT => "High cut of the wet sound. 20 kHz is off",
        convolution::WIDTH => "Width: 0 % is a mono reverb",
        _ => "Ducking: the wet sound goes down while the input is loud",
    }
}
