//! The common parts of the device panels: the width, the height of the pictures, the values, the
//! knobs, the handles and the resets of one device.
//!
//! All device panels use it, but the equalizer ([`super::eq_panel`]).

use eframe::egui::{self, Button, Id, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2, vec2};
use sounder_dsp::ParamInfo;
use sounder_engine::{DeviceId, model_params};
use sounder_model::{DeviceModel, LearnTarget};
use sounder_ui::{snap, wheel};

use super::actions::{Action, AnalyzerAction, DeviceAction};
use super::info::Hint;
use super::learn;
use super::panel_window;
use super::params::{Knobs, MacroSource, ParamTarget, Reasons};
use super::picture::{self, Shown, Spot};
use super::shortcuts::{KeyCommand, menu_button};
use super::theme::Palette;
use crate::controller::Controller;

/// The scale of the knobs in the device panel.
pub const KNOB_SCALE: f32 = 0.85;

/// The space between two controls in points.
pub const KNOB_GAP: f32 = 4.0;

/// The width of the line between two groups of controls in points.
const MARK: f32 = 5.0;

/// The lowest and the highest pictures in the device panel in points.
pub const HEIGHTS: (f32, f32) = (80.0, 170.0);

/// The part of the range of a value for one point of the wheel: 5 % for 50 points.
const PART_PER_POINT: f32 = 0.001;

const IS_BYPASSED: &str = "The device is off. Turn it on to listen to its side-chain.";

/// The knobs of a panel.
pub type PanelKnobs<'a> =
    Knobs<'a, &'a dyn Fn(usize) -> Option<LearnTarget>, &'a dyn Fn(usize, f32) -> Action>;

/// Give the width of a panel in points: `least` in the device box, all the room in the large view.
pub fn panel_width(ui: &Ui, large: bool, least: f32) -> f32 {
    if large {
        ui.available_width().max(least)
    } else {
        least
    }
}

/// What makes the knobs of a panel different from the common ones.
pub struct KnobRules<'a> {
    /// The salt of the IDs of the knobs.
    pub salt: Id,
    /// Gives the action that sets a parameter to a value.
    pub action: &'a dyn Fn(usize, f32) -> Action,
    /// Gives the reason why a knob is dim now.
    pub reasons: Option<Reasons<'a>>,
}

/// The device of a panel with its values.
pub struct Parts<'a> {
    pub controller: &'a Controller,
    pub device: &'a DeviceModel,
    pub id: DeviceId,
    pub infos: &'static [ParamInfo],
    /// All parameter values.
    pub values: Vec<f32>,
    /// Tells if the panel is in the large view.
    pub large: bool,
    /// The scale of the knobs.
    pub scale: f32,
    /// The name of the panel for its IDs.
    name: &'static str,
    /// The name of the undo step of a double-click on a handle.
    reset_label: &'static str,
}

impl<'a> Parts<'a> {
    /// Take the values of a device. `name` is for the IDs of the panel,
    /// `reset_label` names the undo step of a double-click on a handle.
    pub fn new(
        controller: &'a Controller,
        device: &'a DeviceModel,
        large: bool,
        name: &'static str,
        reset_label: &'static str,
    ) -> Self {
        let infos = model_params(device);
        let value = |n: usize| device.params.get(n).copied().unwrap_or(infos[n].default);
        Self {
            controller,
            device,
            id: device.id,
            infos,
            values: (0..infos.len()).map(value).collect(),
            large,
            scale: if large { 1.0 } else { KNOB_SCALE },
            name,
            reset_label,
        }
    }

    /// Give an ID for a part of the panel. The large view has its own IDs.
    pub fn part_id(&self, part: &str) -> Id {
        Id::unique((self.name, part, self.id.0, self.large))
    }

    /// Set the scale of the knobs for a panel that has all knobs in one row from the width
    /// `full` in the large view. Give `true` if they are in one row now.
    pub fn fit_one_row(&mut self, width: f32, full: f32) -> bool {
        let one_row = self.large && width >= full;
        if one_row {
            self.scale = (KNOB_SCALE * width / full).min(1.0);
        }
        one_row
    }

    /// Give the height of a row of knobs in points.
    pub fn knob_height(&self) -> f32 {
        sounder_ui::knob::KNOB_CELL.y * self.scale
    }

    /// Give the height of the pictures: the room that a row of `switches` points
    /// and `rows` rows of knobs leave.
    pub fn picture_height(&self, ui: &Ui, switches: f32, rows: f32) -> f32 {
        let gap = ui.spacing().item_spacing.y;
        let rest = switches + rows * self.knob_height() + (rows + 3.0) * gap;
        let room = ui.available_height() - rest;
        if self.large {
            room.max(HEIGHTS.1)
        } else {
            room.clamp(HEIGHTS.0, HEIGHTS.1)
        }
    }

    /// Give a value as text with the digits of its step, for example `-18.0 dB`.
    pub fn text(&self, index: usize) -> String {
        self.infos[index].short_text(self.values[index], false)
    }

    /// Give the action that sets one value in the range of its parameter.
    pub fn set(&self, index: usize, value: f32) -> Action {
        Action::Device(DeviceAction::Param(
            self.id,
            index,
            self.infos[index].clamp(value),
        ))
    }

    /// Give the action that sets some values to their defaults in an undo step
    /// of its own, or `None` if they have them.
    pub fn reset(&self, label: &'static str, indices: &[usize]) -> Option<Action> {
        let changes: Vec<(usize, f32)> = (indices.iter())
            .map(|index| (*index, self.infos[*index].default))
            .filter(|(index, default)| self.values[*index] != *default)
            .collect();
        (!changes.is_empty()).then_some(Action::Device(DeviceAction::Edit(self.id, label, changes)))
    }

    /// Give the action of a click on Listen: hear the side-chain, or the full sound again.
    pub fn toggle_listen(&self) -> Action {
        Action::Analyzer(AnalyzerAction::ListenSideChain(
            (!self.is_listening()).then_some(self.id),
        ))
    }

    /// Tell if the user listens to the side-chain of the device.
    pub fn is_listening(&self) -> bool {
        self.controller.side_listening() == Some(self.id)
    }

    /// Show the switch that lets the user hear the side-chain.
    pub fn listen_button(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        ui.add_enabled_ui(!self.device.bypass, |ui| {
            let button = Button::selectable(self.is_listening(), "Listen");
            let listen = ui
                .add_sized(size, button)
                .hint(
                    "Hear what the detector hears: the side-chain after SC low cut and SC high \
                     cut (Enter). An export never has it",
                )
                .why(IS_BYPASSED);
            if listen.clicked() {
                actions.push(self.toggle_listen());
            }
        });
    }

    /// Change the parameter `index` with the wheel over a picture.
    pub fn turn(&self, ui: &Ui, response: &Response, index: usize, actions: &mut Vec<Action>) {
        let points = wheel::turn_points(ui, response, self.part_id("wheel"));
        let info = &self.infos[index];
        let part = info.to_normalized(self.values[index]) + points * PART_PER_POINT;
        let wanted = info.from_normalized(part.clamp(0.0, 1.0));
        actions.extend(self.roll_to(ui, index, wanted));
    }

    /// The ID of the hand on the parameter `index` in the pictures (see [`snap`]).
    fn hand_id(&self, index: usize) -> Id {
        self.part_id("hand").with(index)
    }

    /// Give the value of the parameter `index` whose handle the user drags to `wanted`: with
    /// the steps and the marks of the parameter.
    pub fn settle(&self, ui: &Ui, index: usize, wanted: f32) -> f32 {
        let info = &self.infos[index];
        snap::settle(ui, self.hand_id(index), info, self.values[index], wanted)
    }

    /// Give the action for a handle of the parameter `index` that the user drags to `wanted`
    /// (see [`Parts::settle`]), or `None` while the value waits for its next step.
    pub fn drag_to(&self, ui: &Ui, index: usize, wanted: f32) -> Option<Action> {
        let new = self.settle(ui, index, wanted);
        (new != self.values[index]).then(|| self.set(index, new))
    }

    /// Give the way from the value of the parameter `index` to `wanted` as a part of its range.
    fn way_to(&self, index: usize, wanted: f32) -> f32 {
        let info = &self.infos[index];
        info.to_normalized(wanted) - info.to_normalized(self.values[index])
    }

    /// Give the value after a drag that moves the parameter `index` from its value to
    /// `wanted` in this frame. Small movements add up to steps.
    pub fn moved_to(&self, ui: &Ui, index: usize, wanted: f32) -> f32 {
        let (info, value) = (&self.infos[index], self.values[index]);
        let way = self.way_to(index, wanted);
        snap::moved(ui, self.hand_id(index), info, value, way).unwrap_or(value)
    }

    /// Give the action for a drag like [`Parts::moved_to`], or `None` without a change.
    pub fn move_to(&self, ui: &Ui, index: usize, wanted: f32) -> Option<Action> {
        let new = self.moved_to(ui, index, wanted);
        (new != self.values[index]).then(|| self.set(index, new))
    }

    /// Give the action for a movement of the wheel that moves the parameter `index` from its
    /// value to `wanted` in this frame, or `None` without a change.
    pub fn roll_to(&self, ui: &Ui, index: usize, wanted: f32) -> Option<Action> {
        let (info, value) = (&self.infos[index], self.values[index]);
        let way = self.way_to(index, wanted);
        let new = snap::rolled(ui, self.hand_id(index), info, value, way)?;
        Some(self.set(index, new))
    }

    /// Show a button with a size, a name and a hint that sets the parameter
    /// `index` to `to`. The button is lit while `is_on`.
    pub fn switch(
        &self,
        ui: &mut Ui,
        knobs: &PanelKnobs<'_>,
        (size, name, hint): (Vec2, &str, &str),
        (index, to, is_on): (usize, f32, bool),
        actions: &mut Vec<Action>,
    ) {
        let button = Button::selectable(is_on, name);
        let response = ui.add_sized(size, button).hint(hint);
        let is_click = knobs.attach(ui, &response, index, actions) && response.clicked();
        if is_click && self.values[index] != to {
            let label = self.infos[index].name;
            actions.push(DeviceAction::Edit(self.id, label, vec![(index, to)]).into());
        }
    }

    /// Show the button of the large view at the right end of the row.
    pub fn large_button(&self, ui: &mut Ui) {
        if !self.large {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                panel_window::button(ui, self.id);
            });
        }
    }

    /// Make the knobs and give them to `show`.
    pub fn with_knobs(&self, show: impl FnOnce(&PanelKnobs<'_>)) {
        self.knobs_with(None, show);
    }

    /// Make the knobs and give them to `show`. A knob with a reason is dim.
    pub fn with_dim_knobs(&self, reasons: Reasons<'_>, show: impl FnOnce(&PanelKnobs<'_>)) {
        self.knobs_with(Some(reasons), show);
    }

    fn knobs_with(&self, reasons: Option<Reasons<'_>>, show: impl FnOnce(&PanelKnobs<'_>)) {
        let id = self.id;
        let rules = KnobRules {
            salt: self.part_id("knobs"),
            action: &|index, value| Action::Device(DeviceAction::Param(id, index, value)),
            reasons,
        };
        self.with_own_knobs(&rules, show);
    }

    /// Make the knobs with the rules of the panel and give them to `show`.
    pub fn with_own_knobs(&self, rules: &KnobRules<'_>, show: impl FnOnce(&PanelKnobs<'_>)) {
        let id = self.id;
        let learn = |index| Some(LearnTarget::Device(id, index));
        let target = ParamTarget {
            learn: &learn as &dyn Fn(usize) -> Option<LearnTarget>,
            action: rules.action,
            favorites_of: None,
            favorites: Vec::new(),
            mapping: (self.controller.rack_of_device(id))
                .map(|owner| (owner, MacroSource::Device(id))),
        };
        let mut knobs = Knobs::new(
            self.controller,
            rules.salt,
            self.infos,
            &self.values,
            &target,
        )
        .styled(sounder_ui::knob::KnobStyle::Ring, self.scale);
        if let Some(reasons) = rules.reasons {
            knobs = knobs.with_reasons(reasons);
        }
        show(&knobs);
    }

    /// Show two groups of knobs with their labels: one below the other, or in `one_row` with a
    /// line between them. `hint` tells what the knob of a parameter does.
    pub fn knob_rows(
        &self,
        ui: &mut Ui,
        knobs: &PanelKnobs<'_>,
        (groups, one_row): ([&[(usize, &str)]; 2], bool),
        hint: impl Fn(usize) -> &'static str,
        actions: &mut Vec<Action>,
    ) {
        let row = |ui: &mut Ui, list: &[(usize, &str)], actions: &mut Vec<Action>| {
            for (index, label) in list {
                if let Some(response) = knobs.control_labeled(ui, *index, label, actions) {
                    response.hint(hint(*index));
                }
            }
        };
        if one_row {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = KNOB_GAP;
                row(ui, groups[0], actions);
                self.mark(ui);
                row(ui, groups[1], actions);
            });
            return;
        }
        for list in groups {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = KNOB_GAP;
                row(ui, list, actions);
            });
        }
    }

    /// Show the knobs of `list` with their labels. `hint` tells what a knob
    /// with a label does.
    pub fn knobs(
        &self,
        ui: &mut Ui,
        knobs: &PanelKnobs<'_>,
        list: &[(usize, &str)],
        hint: fn(&str) -> &'static str,
        actions: &mut Vec<Action>,
    ) {
        ui.spacing_mut().item_spacing.x = KNOB_GAP;
        for (index, label) in list {
            if let Some(response) = knobs.control_labeled(ui, *index, label, actions) {
                response.hint(hint(label));
            }
        }
    }

    /// Show the line between two groups of knobs.
    pub fn mark(&self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(MARK, self.knob_height()), Sense::hover());
        let line = Stroke::new(1.0, Palette::of_ui(ui).grid_line);
        ui.painter().vline(rect.center().x, rect.y_range(), line);
    }

    /// Show a handle and take its drag from `place` and its double-click.
    /// `menu` shows the menu of the picture.
    pub fn handle(
        &self,
        ui: &Ui,
        room: Rect,
        spot: &Spot,
        place: Pos2,
        actions: &mut Vec<Action>,
        menu: impl FnOnce(&mut Ui, &mut Vec<Action>),
    ) -> Shown {
        self.handle_of(ui, room, spot, (place, &[spot.index]), actions, menu)
    }

    /// Show a handle like [`Parts::handle`]. A double-click sets all parameters
    /// `resets` to their defaults.
    pub fn handle_of(
        &self,
        ui: &Ui,
        room: Rect,
        spot: &Spot,
        (place, resets): (Pos2, &[usize]),
        actions: &mut Vec<Action>,
        menu: impl FnOnce(&mut Ui, &mut Vec<Action>),
    ) -> Shown {
        let shown = picture::handle(ui, room, self.part_id(spot.name), spot, place, || {
            self.infos[spot.index].to_normalized(self.values[spot.index])
        });
        if shown.response.double_clicked() {
            actions.extend(self.reset(self.reset_label, resets));
        }
        let own = [spot.index];
        let moves = if resets.is_empty() { &own } else { resets };
        self.learn_menu(&shown.response, moves, actions, menu);
        shown
    }

    /// Give a handle its right-click menu: MIDI learn of the parameters `moves` that it changes,
    /// then the items of `menu`. Show its mark.
    pub fn learn_menu(
        &self,
        response: &Response,
        moves: &[usize],
        actions: &mut Vec<Action>,
        menu: impl FnOnce(&mut Ui, &mut Vec<Action>),
    ) {
        let target = |index: &usize| LearnTarget::Device(self.id, *index);
        let targets: Vec<LearnTarget> = moves.iter().map(target).collect();
        learn::mark(response, self.controller, &targets);
        response.context_menu(|ui| {
            let names = moves.iter().map(|index| self.infos[*index].name);
            let parts: Vec<_> = names.zip(targets).collect();
            learn::part_items(ui, self.controller, &parts, actions);
            ui.separator();
            menu(ui, actions);
        });
    }

    /// Show the value and the hint of a handle under the pointer.
    pub fn explain(&self, ui: &Ui, room: Rect, shown: Shown, spot: &Spot, help: &str) {
        let info = &self.infos[spot.index];
        let text = format!("{} {}", info.name, self.text(spot.index));
        if shown.hot {
            picture::tag(ui, room, shown.grip, text.clone());
        }
        shown.response.hint_with(|| {
            let default = info.format(info.default);
            format!("{text}: {help}\nDrag to change. Shift: fine steps. Double-click: {default}.")
        });
    }
}

/// Show an item of the menu of a picture. Without an action it is off.
pub fn menu_item(ui: &mut Ui, name: &str, action: Option<Action>, actions: &mut Vec<Action>) {
    menu_item_with(ui, name, None, action, actions);
}

/// Show an item of the menu of a picture with the keys of `command` (see [`menu_item`]).
pub fn menu_item_with(
    ui: &mut Ui,
    name: &str,
    command: impl Into<Option<KeyCommand>>,
    action: Option<Action>,
    actions: &mut Vec<Action>,
) {
    let button = menu_button(name, command);
    if ui.add_enabled(action.is_some(), button).clicked() {
        actions.extend(action);
        ui.close();
    }
}
