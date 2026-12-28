//! The panel of the filter and of the auto filter: the types, the picture of the
//! frequencies, and the knobs. The auto filter has a second part with the
//! picture of the movement and the knobs of the LFO and of the envelope.
//!
//! The first picture ([`curve`]) has the curve of the filter and the curve of now. The second
//! one ([`movement`]) has the cycle of the LFO and the envelope in octaves.
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{Button, Ui, Vec2, vec2};
use sounder_dsp::effects::{auto_filter as auto, filter};
use sounder_dsp::{FilterShape, Movement};
use sounder_engine::DeviceKind;
use sounder_model::DeviceModel;

use super::actions::{Action, DeviceAction};
use super::info::Hint;
use super::panel_parts::{PanelKnobs, Parts, menu_item, panel_width};
use super::panel_window::DevicePanel;
use super::{history_picture, panel_window, picture};
use crate::controller::Controller;

mod curve;
mod movement;

/// The width of the panel of a filter in points.
const WIDTH: f32 = 508.0;

/// The width of the panel of an auto filter in points.
const AUTO_WIDTH: f32 = 448.0 + GAP + MOVE_WIDTH;

/// The least width of the part with the movement in points.
const MOVE_WIDTH: f32 = 332.0;

/// The part of a large panel of an auto filter that the movement takes.
const MOVE_PART: f32 = 0.4;

/// The space between the two parts in points.
const GAP: f32 = 8.0;

/// The short names of the types.
const TYPES: [&str; 7] = ["Low", "High", "Band", "Notch", "Comb +", "Comb -", "Vowel"];

/// The size of the button of a type in points.
const TYPE_BUTTON: Vec2 = vec2(61.0, 20.0);

/// The size of the button of a slope in points.
const SLOPE_BUTTON: Vec2 = vec2(52.0, 20.0);

/// Tell why a type is not there.
const OLD_TYPES: &str = "In this song of an older version a modulator, a MIDI controller or a key \
                         moves the type, so the device keeps its four old types. Use a new device \
                         for the others.";

const NO_SLOPE: &str = "The combs and the vowels have no slope";

/// The knobs of the movement.
const MOVES: [&[(usize, &str)]; 2] = [
    &[
        (auto::LFO_AMOUNT, "Amount"),
        (auto::RATE, "Rate"),
        (auto::PHASE, "Phase"),
    ],
    &[
        (auto::ENV_AMOUNT, "Env"),
        (auto::ENV_ATTACK, "Attack"),
        (auto::ENV_RELEASE, "Release"),
    ],
];

/// The panel of the filter and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [900.0, 420.0], 300.0);

/// The panel of the auto filter and its large window.
pub const AUTO_PANEL: DevicePanel = DevicePanel::new(show, AUTO_WIDTH, [1000.0, 440.0], 300.0);

/// Show the panel of a filter or of an auto filter. In the large view (`large`) the
/// pictures fill the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let is_auto = device.kind == DeviceKind::AutoFilter;
    let least = if is_auto { AUTO_WIDTH } else { WIDTH };
    let width = panel_width(ui, large, least);
    let parts = Parts::new(controller, device, large, "filter panel", "Reset value");
    let history = controller.level_history(device.id);
    let panel = Panel {
        places: if is_auto { AUTO_PLACES } else { PLACES },
        shape: if is_auto {
            auto::shape(&parts.values)
        } else {
            filter::shape(&parts.values)
        },
        now: history
            .and_then(|history| history.now())
            .map(|p| p.movement),
        rate: controller.sample_rate().unwrap_or(48_000) as f32,
        is_auto,
        parts,
    };
    let height = panel.parts.picture_height(ui, TYPE_BUTTON.y, 1.0);
    let shown = ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        panel.parts.with_knobs(|knobs| {
            let side = if is_auto {
                (width * MOVE_PART).round().max(MOVE_WIDTH)
            } else {
                0.0
            };
            let main = if is_auto { width - side - GAP } else { width };
            ui.vertical(|ui| panel.main_part(ui, vec2(main, height), knobs, actions));
            if is_auto {
                ui.vertical(|ui| panel.move_part(ui, vec2(side, height), knobs, actions));
            }
        });
    });
    let rect = shown.response.rect;
    if ui.is_rect_visible(rect) {
        history_picture::ask(ui.ctx(), device.id);
        if history.is_some_and(|history| history.moves()) {
            history_picture::keep_moving(ui.ctx());
        }
    }
    if panel_window::takes_keys(ui, rect) {
        panel.keys(ui, actions);
    }
}

/// The parameter indices that the two devices share.
#[derive(Clone, Copy)]
struct Places {
    kind: usize,
    slope: usize,
    cutoff: usize,
    resonance: usize,
    drive: usize,
    mix: usize,
}

const PLACES: Places = Places {
    kind: filter::TYPE,
    slope: filter::SLOPE,
    cutoff: filter::CUTOFF,
    resonance: filter::RESONANCE,
    drive: filter::DRIVE,
    mix: filter::MIX,
};

const AUTO_PLACES: Places = Places {
    kind: auto::TYPE,
    slope: auto::SLOPE,
    cutoff: auto::CUTOFF,
    resonance: auto::RESONANCE,
    drive: auto::DRIVE,
    mix: auto::MIX,
};

/// The things that the rows need.
struct Panel<'a> {
    parts: Parts<'a>,
    places: Places,
    /// The values of the curve without a movement.
    shape: FilterShape,
    /// The filter of now, while the engine runs it.
    now: Option<Movement>,
    /// The sample rate of the engine in Hz.
    rate: f32,
    is_auto: bool,
}

impl Panel<'_> {
    /// Show the types, the frequencies and the knobs of the filter.
    fn main_part(
        &self,
        ui: &mut Ui,
        size: Vec2,
        knobs: &PanelKnobs<'_>,
        actions: &mut Vec<Action>,
    ) {
        ui.horizontal(|ui| {
            ui.set_width(size.x);
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().interact_size.y = TYPE_BUTTON.y;
            self.types(ui, knobs, actions);
            if !self.is_auto {
                self.parts.large_button(ui);
            }
        });
        self.curve_picture(ui, size, actions);
        ui.horizontal_top(|ui| {
            let list = [
                (self.places.cutoff, "Cutoff"),
                (self.places.resonance, "Resonance"),
                (self.places.drive, "Drive"),
                (self.places.mix, "Mix"),
            ];
            self.parts.knobs(ui, knobs, &list, knob_hint, actions);
            self.parts.mark(ui);
            ui.vertical(|ui| self.slopes(ui, knobs, actions));
        });
    }

    /// Show the buttons of the types.
    fn types(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        // An old range has less types: the others show the reason.
        let hints = filter::PARAMS[filter::TYPE].steps;
        for (step, (name, long)) in TYPES.iter().zip(hints).enumerate() {
            let to = step as f32;
            if to > self.parts.infos[self.places.kind].max {
                ui.add_enabled(false, Button::new(*name).min_size(TYPE_BUTTON))
                    .why(OLD_TYPES);
                continue;
            }
            let button = (TYPE_BUTTON, *name, type_hint(long));
            let state = (self.places.kind, to, self.shape.kind == to);
            self.parts.switch(ui, knobs, button, state, actions);
        }
    }

    /// Show the buttons of the slope.
    fn slopes(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.spacing_mut().interact_size.y = SLOPE_BUTTON.y;
        ui.add_space((self.parts.knob_height() - 2.0 * SLOPE_BUTTON.y - 4.0) / 2.0);
        for (to, name) in [(0.0, "12 dB"), (1.0, "24 dB")] {
            let hint = "Slope: how much the sound falls for each octave from the cutoff. 24 dB \
                        cuts more (Enter)";
            if self.shape.has_slope() {
                let state = (self.places.slope, to, self.shape.slope == to);
                let button = (SLOPE_BUTTON, name, hint);
                self.parts.switch(ui, knobs, button, state, actions);
            } else {
                ui.add_enabled(false, Button::new(name).min_size(SLOPE_BUTTON))
                    .why(NO_SLOPE);
            }
        }
    }

    /// Show the LFO and the envelope of an auto filter.
    fn move_part(
        &self,
        ui: &mut Ui,
        size: Vec2,
        knobs: &PanelKnobs<'_>,
        actions: &mut Vec<Action>,
    ) {
        ui.horizontal(|ui| {
            ui.set_width(size.x);
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().interact_size.y = TYPE_BUTTON.y;
            let bare = knobs.bare();
            for (index, hint) in [
                (auto::SHAPE, "Shape of the LFO"),
                (
                    auto::SYNC,
                    "Sync: the length of a cycle in note values. Free: the knob Rate sets it",
                ),
            ] {
                if let Some(response) = bare.control(ui, index, "", actions) {
                    response.hint(hint);
                }
            }
            self.parts.large_button(ui);
        });
        self.move_picture(ui, size, actions);
        ui.horizontal_top(|ui| {
            self.parts.knobs(ui, knobs, MOVES[0], knob_hint, actions);
            self.parts.mark(ui);
            self.parts.knobs(ui, knobs, MOVES[1], knob_hint, actions);
        });
    }

    /// Show the menu of the pictures.
    fn menu(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let Places {
            slope,
            cutoff,
            resonance,
            drive,
            ..
        } = self.places;
        let name = "Reset filter";
        let reset = self.parts.reset(name, &[slope, cutoff, resonance, drive]);
        menu_item(ui, name, reset, actions);
        if self.is_auto {
            let name = "Reset movement";
            let all: Vec<usize> = (auto::LFO_AMOUNT..=auto::ENV_RELEASE).collect();
            menu_item(ui, name, self.parts.reset(name, &all), actions);
            let name = "No movement";
            let amounts = [auto::LFO_AMOUNT, auto::ENV_AMOUNT];
            let moves = amounts.iter().any(|n| self.parts.values[*n] != 0.0);
            let stop = moves.then(|| {
                let changes = amounts.map(|index| (index, 0.0)).to_vec();
                Action::Device(DeviceAction::Edit(self.parts.id, name, changes))
            });
            menu_item(ui, name, stop, actions);
        }
    }

    /// Do the keys of the panel: Left and Right move the cutoff by a semitone, Up and
    /// Down the resonance, Page Up and Page Down the drive, Enter changes the slope. Shift
    /// gives fine steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let picture::Keys {
            enter,
            steps: [along, up, page],
            fine,
        } = picture::keys(ui);
        let (parts, places) = (&self.parts, self.places);
        if enter && self.shape.has_slope() {
            let changes = vec![(places.slope, 1.0 - self.shape.slope)];
            actions.push(DeviceAction::Edit(parts.id, "Slope", changes).into());
        }
        let fine = if fine { 0.1 } else { 1.0 };
        let cutoff = self.shape.cutoff * (along * fine / 12.0).exp2();
        for (index, count, to) in [
            (places.cutoff, along, cutoff),
            (
                places.resonance,
                up,
                self.shape.resonance + 0.05 * up * fine,
            ),
            (places.drive, page, parts.values[places.drive] + page * fine),
        ] {
            if count != 0.0 {
                actions.push(parts.set(index, to));
            }
        }
    }
}

/// Tell what a type does.
fn type_hint(name: &str) -> &'static str {
    match name {
        "Low-pass" => "Low-pass: it keeps the sound under the cutoff",
        "High-pass" => "High-pass: it keeps the sound over the cutoff",
        "Band-pass" => "Band-pass: it keeps the sound around the cutoff",
        "Notch" => "Notch: it takes the sound at the cutoff away",
        "Comb +" => {
            "Comb +: peaks at the cutoff and at all its harmonics, like a string. The resonance is \
             the length of the ring. The lowest pitch is 40 Hz"
        }
        "Comb -" => "Comb -: peaks at the cutoff and at its odd harmonics. It sounds hollow",
        _ => {
            "Vowel: the peaks of a voice. The cutoff goes through A, E, I, O and U, so the LFO and \
             the envelope speak"
        }
    }
}

/// Tell what the control with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Cutoff" => "Cutoff: the frequency at which the filter works",
        "Resonance" => "Resonance: the height of the peak at the cutoff",
        "Drive" => {
            "Drive: a soft clip before the filter. It makes the sound dense and gives the filter \
             more harmonics. 0 dB is off"
        }
        "Mix" => "Mix: less than 100 % adds the dry sound",
        "Amount" => "Amount: how far the LFO moves the cutoff up and down, in octaves",
        "Rate" => "Rate: the speed of the LFO while Sync is Free",
        "Phase" => {
            "Phase: the LFO of the right side runs ahead by this part of a cycle. 180° moves the \
             sides against each other"
        }
        "Env" => {
            "Env: how far a loud input moves the cutoff, in octaves. Under 0 it moves the cutoff \
             down"
        }
        "Attack" => "Attack: how fast the envelope follows a sound that gets louder",
        _ => "Release: how fast the envelope falls after the sound",
    }
}
