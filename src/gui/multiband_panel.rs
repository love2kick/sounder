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

use eframe::egui::{self, Button, Context, Id, Ui, Vec2, vec2};
use sounder_dsp::effects::multiband::{self, BAND, BAND_NAMES, BANDS, LiftCurve};
use sounder_model::{DeviceModel, LearnTarget};

use super::actions::{Action, AnalyzerAction, DeviceAction};
use super::info::Hint;
use super::panel_parts::{KNOB_GAP, KnobRules, PanelKnobs, Parts, panel_width};
use super::panel_window::DevicePanel;
use super::shortcuts::{KeyCommand, menu_check};
use super::track_controls::{self, SOLO_COLOR};
use super::{history_picture, knob_link, panel_window, picture};
use crate::controller::Controller;

mod bands;
mod hints;

/// The width of the panel in points.
const WIDTH: f32 = 500.0;

/// The width in points from which the large view has all knobs in one row.
const ONE_ROW_WIDTH: f32 = 860.0;

/// The part of the width that the picture of the bands takes.
const BANDS_PART: f32 = 0.62;

/// The space between the two pictures in points.
const GAP: f32 = 6.0;

/// The size of a button in the first row in points.
const BUTTON: Vec2 = vec2(50.0, 20.0);

const NO_LIFT: &str = "The compression up is off. Turn \"Up ratio\" up from 1.";
const NO_LIFTS: &str = "No band has compression up. Turn \"Up ratio\" of a band up from 1.";
const IS_BYPASSED: &str = "The device is off. Turn it on to hear one band.";

/// The panel and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [900.0, 480.0], 360.0);

/// Show the panel of a multiband compressor. In the large view (`large`) the
/// pictures fill the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let width = panel_width(ui, large, WIDTH);
    let mut parts = Parts::new(controller, device, large, "multiband", "");
    let one_row = parts.fit_one_row(width, ONE_ROW_WIDTH);
    let panel = Panel {
        lifts: std::array::from_fn(|band| LiftCurve::from_params(band, &parts.values)),
        parts,
    };
    let rows = if one_row { 1.0 } else { 2.0 };
    let height = panel.parts.picture_height(ui, BUTTON.y, rows);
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
    if panel_window::takes_keys(ui, shown.response.rect) {
        panel.keys(ui, actions);
    }
}

/// The things that the rows need.
struct Panel<'a> {
    parts: Parts<'a>,
    /// The compression up of each band, as the engine uses it.
    lifts: [LiftCurve; BANDS],
}

impl Panel<'_> {
    /// Give an ID for a part of the panel. The large view has its own IDs.
    fn part_id(&self, part: &str, n: usize) -> Id {
        Id::unique(("multiband", part, self.parts.id.0, n, self.parts.large))
    }

    /// Give the action that sets some values in an undo step of its own, or
    /// `None` if they have them.
    fn edit(
        &self,
        label: &'static str,
        changes: impl Iterator<Item = (usize, f32)>,
    ) -> Option<Action> {
        let changes: Vec<(usize, f32)> = changes
            .filter(|(index, value)| self.parts.values[*index] != *value)
            .collect();
        (!changes.is_empty()).then_some(Action::Device(DeviceAction::Edit(
            self.parts.id,
            label,
            changes,
        )))
    }

    /// Give the action that sets some values to their defaults.
    fn reset(&self, label: &'static str, indices: &[usize]) -> Option<Action> {
        let defaults = (indices.iter()).map(|index| (*index, self.parts.infos[*index].default));
        self.edit(label, defaults)
    }

    fn selection_id(&self) -> Id {
        Id::unique(("multiband band", self.parts.id.0))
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
        let learn = |index| Some(LearnTarget::Device(self.parts.id, index));
        let wanted = knob_link::wanted_index(ui.ctx(), self.parts.infos.len(), learn);
        if let Some(band) = wanted.and_then(multiband::band_of) {
            self.select(ui.ctx(), band);
        }
    }

    /// Tell if only band `band` sounds.
    fn is_solo(&self, band: usize) -> bool {
        self.parts.controller.band_solo() == Some((self.parts.id, band))
    }

    /// Give the action of a click on Solo: this band alone, or all bands again.
    fn toggle_solo(&self, band: usize) -> Action {
        Action::Analyzer(AnalyzerAction::SoloBand(
            (!self.is_solo(band)).then_some((self.parts.id, band)),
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
            ui.add_enabled_ui(!self.parts.device.bypass, |ui| {
                let is_on = self.is_solo(selected);
                let solo = track_controls::button("Solo", is_on, SOLO_COLOR, BUTTON);
                let hint = "Hear only the selected band (Enter). Click again to hear all bands. \
                            The solo is not a part of the project, and an export never has it";
                let solo = ui.add_sized(BUTTON, solo).hint(hint).why(IS_BYPASSED);
                if solo.clicked() {
                    actions.push(self.toggle_solo(selected));
                }
            });
            self.parts.large_button(ui);
        });
    }

    /// Show the level and the gain change of the selected band over the last seconds.
    fn history_picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let band = self.selected(ui.ctx());
        let lift = self.has_lift(band).then_some(self.lifts[band].threshold);
        let thresholds: Vec<f32> = [Some(self.parts.values[BAND[band].threshold]), lift]
            .into_iter()
            .flatten()
            .collect();
        let part = history_picture::Part::Band(band);
        let (response, _) = history_picture::show(
            ui,
            self.parts.controller,
            self.parts.id,
            part,
            size,
            &thresholds,
        );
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
        let band = self.selected(ui.ctx());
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
        let id = self.parts.id;
        let rules = KnobRules {
            salt: self.part_id("knobs", 0),
            action: &|index, value| Action::Device(DeviceAction::Param(id, index, value)),
            reasons: Some(&reasons),
        };
        self.parts.with_own_knobs(&rules, |knobs| {
            if one_row {
                ui.horizontal_top(|ui| {
                    self.knob_row(ui, knobs, &own, actions);
                    self.parts.mark(ui);
                    self.knob_row(ui, knobs, &all, actions);
                });
            } else {
                ui.horizontal_top(|ui| self.knob_row(ui, knobs, &own, actions));
                ui.horizontal_top(|ui| self.knob_row(ui, knobs, &all, actions));
            }
        });
    }

    /// Show a group of knobs with their labels.
    fn knob_row(
        &self,
        ui: &mut Ui,
        knobs: &PanelKnobs<'_>,
        list: &[(usize, &str)],
        actions: &mut Vec<Action>,
    ) {
        ui.spacing_mut().item_spacing.x = KNOB_GAP;
        for (index, label) in list {
            if let Some(response) = knobs.control_labeled(ui, *index, label, actions) {
                response.hint_with(|| self.knob_hint(*index));
            }
        }
    }

    /// Show the menu of a band.
    fn menu(&self, ui: &mut Ui, band: usize, actions: &mut Vec<Action>) {
        let mut solo = self.is_solo(band);
        let entry = ("Solo", KeyCommand::PanelSwitch);
        if menu_check(ui, !self.parts.device.bypass, &mut solo, entry).clicked() {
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
                .map(|(from, to)| (to, self.parts.values[from]))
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
        if enter && !self.parts.device.bypass {
            actions.push(self.toggle_solo(band));
        }
        if along != 0.0 {
            let last = (BANDS - 1) as f32;
            self.select(ui.ctx(), (band as f32 + along).clamp(0.0, last) as usize);
        }
        let step = if fine { 0.1 } else { 1.0 };
        for (index, count) in [(BAND[band].threshold, up), (BAND[band].gain, page)] {
            if count != 0.0 {
                actions.push(
                    self.parts
                        .set(index, self.parts.values[index] + count * step),
                );
            }
        }
    }
}
