//! The panel of the multiband compressor: the bands on a picture and the knobs.
//!
//! The rows: the bands with Solo and Large, the two pictures, the knobs of the
//! selected band and the knobs of all bands. The left picture ([`bands`]) has
//! the spectrum, the crossovers, the thresholds and the live gain change of each
//! band. The right one is the history of the selected band
//! ([`super::history_picture`]).
//!
//! The selected band is in the egui memory: the panel and the large view share
//! it. While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{self, Button, Context, Id, Sense, Stroke, Ui, Vec2, vec2};
use sounder_dsp::ParamInfo;
use sounder_dsp::effects::multiband::{self, BAND, BAND_NAMES, BANDS, LiftCurve};
use sounder_engine::{DeviceId, model_params};
use sounder_model::{DeviceModel, LearnTarget};

use super::actions::{Action, AnalyzerAction, DeviceAction};
use super::info::Hint;
use super::params::{Knobs, MacroSource, ParamTarget};
use super::theme::Palette;
use super::track_controls::{self, SOLO_COLOR};
use super::{history_picture, knob_link, large_view, picture};
use crate::controller::Controller;

mod bands;
mod hints;

/// The width of the panel in points.
pub const WIDTH: f32 = 500.0;

/// The width in points from which the large view has all knobs in one row.
const ONE_ROW_WIDTH: f32 = 860.0;

/// The lowest and the highest pictures in the device panel in points.
const HEIGHTS: (f32, f32) = (80.0, 170.0);

/// The part of the width that the picture of the bands takes.
const BANDS_PART: f32 = 0.62;

/// The space between the two pictures in points.
const GAP: f32 = 6.0;

/// The size of a button in the first row in points.
const BUTTON: Vec2 = vec2(50.0, 20.0);

/// The scale of the knobs in the device panel: two rows fit under the pictures.
const KNOB_SCALE: f32 = 0.85;

/// The space between two controls in points.
const KNOB_GAP: f32 = 4.0;

/// The width of the line between two groups of controls in points.
const MARK: f32 = 5.0;

const NO_LIFT: &str = "The compression up is off. Turn \"Up ratio\" up from 1.";
const NO_LIFTS: &str = "No band has compression up. Turn \"Up ratio\" of a band up from 1.";
const IS_BYPASSED: &str = "The device is off. Turn it on to hear one band.";

/// Show the panel of a multiband compressor. In the large view (`large`) the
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
    let values: Vec<f32> = (0..infos.len()).map(value).collect();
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
        lifts: std::array::from_fn(|band| LiftCurve::from_params(band, &values)),
        values,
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
    let rest = BUTTON.y + rows * panel.knob_height() + (rows + 3.0) * gap;
    let room = ui.available_height() - rest;
    let height = if large {
        room.max(HEIGHTS.1)
    } else {
        room.clamp(HEIGHTS.0, HEIGHTS.1)
    };
    let shown = ui.vertical(|ui| {
        panel.follow_link(ui);
        panel.buttons(ui, width, actions);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let left = (width * BANDS_PART).round();
            panel.bands_picture(ui, vec2(left, height), actions);
            panel.history_picture(ui, vec2(width - left - GAP, height), actions);
        });
        panel.knob_rows(ui, one_row, actions);
    });
    if large_view::takes_keys(ui, shown.response.rect) {
        panel.keys(ui, actions);
    }
}

/// The things that the rows need.
struct Panel<'a> {
    controller: &'a Controller,
    device: &'a DeviceModel,
    id: DeviceId,
    infos: &'static [ParamInfo],
    /// All parameter values.
    values: Vec<f32>,
    /// The compression up of each band, as the engine uses it.
    lifts: [LiftCurve; BANDS],
    large: bool,
    /// The scale of the knobs.
    scale: f32,
}

impl Panel<'_> {
    /// Give an ID for a part of the panel. The large view has its own IDs.
    fn part_id(&self, part: &str, n: usize) -> Id {
        Id::unique(("multiband", part, self.id.0, n, self.large))
    }

    fn knob_height(&self) -> f32 {
        sounder_ui::knob::KNOB_CELL.y * self.scale
    }

    /// Give a value as text, for example `-24.0 dB`.
    fn text(&self, index: usize) -> String {
        self.infos[index].format(self.values[index])
    }

    /// Give the action that sets one value in the range of its parameter.
    fn set(&self, index: usize, value: f32) -> Action {
        Action::Device(DeviceAction::Param(
            self.id,
            index,
            self.infos[index].clamp(value),
        ))
    }

    /// Give the action that sets some values in an undo step of its own, or
    /// `None` if they have them.
    fn edit(
        &self,
        label: &'static str,
        changes: impl Iterator<Item = (usize, f32)>,
    ) -> Option<Action> {
        let changes: Vec<(usize, f32)> = changes
            .filter(|(index, value)| self.values[*index] != *value)
            .collect();
        (!changes.is_empty()).then_some(Action::Device(DeviceAction::Edit(self.id, label, changes)))
    }

    /// Give the action that sets some values to their defaults.
    fn reset(&self, label: &'static str, indices: &[usize]) -> Option<Action> {
        let defaults = (indices.iter()).map(|index| (*index, self.infos[*index].default));
        self.edit(label, defaults)
    }

    fn selection_id(&self) -> Id {
        Id::unique(("multiband band", self.id.0))
    }

    /// Give the selected band. A new device shows the low one.
    fn selected(&self, ctx: &Context) -> usize {
        ctx.data(|d| d.get_temp(self.selection_id())).unwrap_or(0)
    }

    fn select(&self, ctx: &Context, band: usize) {
        ctx.data_mut(|d| d.insert_temp(self.selection_id(), band));
    }

    /// Show the band of the knob that a modulator or an automation lane looks for.
    fn follow_link(&self, ui: &Ui) {
        let learn = |index| Some(LearnTarget::Device(self.id, index));
        let wanted = knob_link::wanted_index(ui.ctx(), self.infos.len(), learn);
        if let Some(band) = wanted.and_then(multiband::band_of) {
            self.select(ui.ctx(), band);
        }
    }

    /// Tell if only band `band` sounds.
    fn is_solo(&self, band: usize) -> bool {
        self.controller.band_solo() == Some((self.id, band))
    }

    /// Give the action of a click on Solo: this band alone, or all bands again.
    fn toggle_solo(&self, band: usize) -> Action {
        Action::Analyzer(AnalyzerAction::SoloBand(
            (!self.is_solo(band)).then_some((self.id, band)),
        ))
    }

    /// Tell if a band makes quiet sound louder.
    fn has_lift(&self, band: usize) -> bool {
        self.lifts[band].ratio > 1.0
    }

    /// Show the buttons of the bands, Solo and Large.
    fn buttons(&self, ui: &mut Ui, width: f32, actions: &mut Vec<Action>) {
        let selected = self.selected(ui.ctx());
        ui.horizontal(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().interact_size.y = BUTTON.y;
            for (band, name) in BAND_NAMES.into_iter().enumerate() {
                let button = Button::selectable(band == selected, name);
                let response = ui
                    .add_sized(BUTTON, button)
                    .hint("Show the knobs and the history of this band. Right-click for the menu");
                if response.clicked() {
                    self.select(ui.ctx(), band);
                }
                response.context_menu(|ui| self.menu(ui, band, actions));
            }
            ui.add_space(6.0);
            ui.add_enabled_ui(!self.device.bypass, |ui| {
                let is_on = self.is_solo(selected);
                let solo = track_controls::button("Solo", is_on, SOLO_COLOR, BUTTON);
                let hint = "Hear only the selected band (Enter). Click again to hear all bands. \
                            The solo is not a part of the project, and an export never has it";
                let solo = ui.add_sized(BUTTON, solo).hint(hint).why(IS_BYPASSED);
                if solo.clicked() {
                    actions.push(self.toggle_solo(selected));
                }
            });
            if !self.large {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    large_view::button(ui, self.id);
                });
            }
        });
    }

    /// Show the level and the gain change of the selected band over the last seconds.
    fn history_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let band = self.selected(ui.ctx());
        let lift = self.has_lift(band).then_some(self.lifts[band].threshold);
        let thresholds: Vec<f32> = [Some(self.values[BAND[band].threshold]), lift]
            .into_iter()
            .flatten()
            .collect();
        let part = history_picture::Part::Band(band);
        let (response, _) =
            history_picture::show(ui, self.controller, self.id, part, size, &thresholds);
        response.widget_info(|| {
            let text = "Band history picture";
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        response.context_menu(|ui| self.menu(ui, band, actions));
        response.hint(
            "The last 5 seconds of the selected band. Area: its level. Line: its gain change. Under \
             the middle line the band gets quieter, over it louder. Dashed lines: the thresholds.\n\
             Right-click for the menu.",
        );
    }

    /// Show the knobs of the selected band and of all bands, in two rows or in one.
    fn knob_rows(&self, ui: &mut Ui, one_row: bool, actions: &mut Vec<Action>) {
        let (id, band) = (self.id, self.selected(ui.ctx()));
        let target = ParamTarget {
            learn: |index| Some(LearnTarget::Device(id, index)),
            action: |index, value| Action::Device(DeviceAction::Param(id, index, value)),
            favorites_of: None,
            favorites: Vec::new(),
            mapping: (self.controller.rack_of_device(id))
                .map(|owner| (owner, MacroSource::Device(id))),
        };
        let has_lifts = (0..BANDS).any(|band| self.has_lift(band));
        let reasons = |index: usize| {
            if index == BAND[band].up_threshold && !self.has_lift(band) {
                Some(NO_LIFT)
            } else if [multiband::UP_LIMIT, multiband::UP_FLOOR].contains(&index) && !has_lifts {
                Some(NO_LIFTS)
            } else {
                None
            }
        };
        let salt = self.part_id("knobs", 0);
        let knobs = Knobs::new(self.controller, salt, self.infos, &self.values, &target)
            .with_reasons(&reasons)
            .styled(sounder_ui::knob::KnobStyle::Ring, self.scale);
        let row = |ui: &mut Ui, list: &[(usize, &str)], actions: &mut Vec<Action>| {
            ui.spacing_mut().item_spacing.x = KNOB_GAP;
            for (index, label) in list {
                if let Some(response) = knobs.control_labeled(ui, *index, label, actions) {
                    response.hint_with(|| self.knob_hint(*index));
                }
            }
        };
        let place = &BAND[band];
        let own = [
            (place.threshold, "Threshold"),
            (place.ratio, "Ratio"),
            (place.up_threshold, "Up thresh"),
            (place.up_ratio, "Up ratio"),
            (place.attack, "Attack"),
            (place.release, "Release"),
            (place.gain, "Gain"),
        ];
        let all = [
            (multiband::LOW_SPLIT, "Low split"),
            (multiband::HIGH_SPLIT, "High split"),
            (multiband::ATTACK, "Attack all"),
            (multiband::RELEASE, "Release all"),
            (multiband::UP_LIMIT, "Up limit"),
            (multiband::UP_FLOOR, "Up floor"),
            (multiband::AMOUNT, "Amount"),
            (multiband::OUTPUT, "Output"),
        ];
        if !one_row {
            ui.horizontal_top(|ui| row(ui, &own, actions));
            ui.horizontal_top(|ui| row(ui, &all, actions));
            return;
        }
        ui.horizontal_top(|ui| {
            row(ui, &own, actions);
            let (rect, _) = ui.allocate_exact_size(vec2(MARK, self.knob_height()), Sense::hover());
            let line = Stroke::new(1.0, Palette::of_ui(ui).grid_line);
            ui.painter().vline(rect.center().x, rect.y_range(), line);
            row(ui, &all, actions);
        });
    }

    /// Show the menu of a band.
    fn menu(&self, ui: &mut Ui, band: usize, actions: &mut Vec<Action>) {
        let mut solo = self.is_solo(band);
        let check = egui::Checkbox::new(&mut solo, "Solo");
        if ui.add_enabled(!self.device.bypass, check).clicked() {
            actions.push(self.toggle_solo(band));
            ui.close();
        }
        ui.separator();
        let own = BAND[band].all();
        let others = (0..BANDS).filter(|other| *other != band);
        let copy = others.flat_map(|other| {
            let to = BAND[other].all().into_iter();
            own.into_iter()
                .zip(to)
                .map(|(from, to)| (to, self.values[from]))
        });
        for (name, action) in [
            ("Copy this band to all bands", self.edit("Copy band", copy)),
            ("Reset band", self.reset("Reset band", &own)),
        ] {
            let button = Button::new(name);
            if ui.add_enabled(action.is_some(), button).clicked() {
                actions.extend(action);
                ui.close();
            }
        }
    }

    /// Do the keys of the panel: Left and Right select a band, Up and Down
    /// change its threshold, Page Up and Page Down its gain, Enter its solo.
    /// Shift gives fine steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let band = self.selected(ui.ctx());
        let picture::Keys {
            enter,
            steps: [along, up, page],
            fine,
        } = picture::keys(ui);
        if enter && !self.device.bypass {
            actions.push(self.toggle_solo(band));
        }
        if along != 0.0 {
            let last = (BANDS - 1) as f32;
            self.select(ui.ctx(), (band as f32 + along).clamp(0.0, last) as usize);
        }
        let step = if fine { 0.1 } else { 1.0 };
        for (index, count) in [(BAND[band].threshold, up), (BAND[band].gain, page)] {
            if count != 0.0 {
                actions.push(self.set(index, self.values[index] + count * step));
            }
        }
    }
}
