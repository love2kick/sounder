//! The panel of the EQ: the points on a picture of the sound.
//!
//! Three rows: the 8 places for points, the picture with a handle for each
//! point, and the controls of the selected point. A double-click on the picture
//! or a click on a "+" adds a point. The picture has the spectrum after the EQ
//! (filled) and before it (a line), the curve of all points and the part of the
//! selected point. The curve comes from the coefficients of the engine
//! ([`eq::Response`]).
//!
//! The selected point is in the egui memory: the panel and the large view
//! ([`super::large_view`]) share it. While the pointer is on the panel, the keys of
//! [`keys`] belong to the selected point.

use eframe::egui::{
    self, Align2, Button, Context, CursorIcon, Id, Key, Modifiers, Pos2, Rect, Response, RichText,
    Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};
use sounder_dsp::ParamInfo;
use sounder_dsp::effects::eq::{self, POINT, PointParams, PointType};
use sounder_engine::{DeviceId, model_params};
use sounder_model::{DeviceModel, LearnTarget};
use sounder_ui::graphs::{FrequencyAxes, FrequencyPlot};
use sounder_ui::handle::{self, GRIP, Grip, Tag};
use sounder_ui::{snap, wheel};

use super::actions::{Action, AnalyzerAction, DeviceAction};
use super::info::Hint;
use super::panel_window::DevicePanel;
use super::params::{Knobs, MacroSource, ParamTarget};
use super::shortcuts::{KeyCommand, menu_button, menu_check};
use super::theme::Palette;
use super::{knob_link, label_font, label_mono, learn, panel_window, small_mono};
use crate::controller::Controller;
use crate::controller::eq::START_POINTS;

/// The width of the panel in points.
const WIDTH: f32 = 460.0;

/// The lowest and the highest picture in the device panel in points.
const HEIGHTS: (f32, f32) = (120.0, 200.0);

/// The levels in dB at the top and at the bottom of the picture: the gain
/// range of the points.
const RANGE: (f32, f32) = (18.0, -18.0);

/// The size of the box of a place in the first row in points.
const CHIP: Vec2 = vec2(22.0, 18.0);

/// The size of a button in the row of the selected point in points.
const BUTTON: Vec2 = vec2(70.0, 18.0);

/// The height of the row of the selected point in points: a knob cell.
const CONTROLS: f32 = sounder_ui::knob::KNOB_CELL.y;

/// The space around a handle that takes the pointer, in points.
const REACH: f32 = 2.0;

/// The points of a drag or of the wheel for one octave of the quality.
const Q_POINTS: f32 = 100.0;

/// The reason why the controls of a place without a point are dim.
const NO_POINT: &str = "There is no point here. Click Add, or double-click the picture.";

/// The reason why the gain of a cut or a notch is dim.
const NO_GAIN: &str = "This type has no gain. Drag the handle up for more Q.";

/// End the listening when no mouse button is down. The window calls it in each
/// frame: the button to listen can go away while the user holds it.
pub fn end_listening(ctx: &Context, controller: &Controller, actions: &mut Vec<Action>) {
    if controller.eq_listening().is_some() && !ctx.input(|i| i.pointer.any_down()) {
        actions.push(AnalyzerAction::ListenEqPoint(None).into());
    }
}

/// The panel and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [900.0, 420.0], 300.0);

/// Show the panel of an EQ. In the large view (`large`) the picture fills the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let infos = model_params(device);
    let value = |n: usize| device.params.get(n).copied().unwrap_or(infos[n].default);
    let panel = Panel {
        controller,
        device,
        infos,
        values: (0..infos.len()).map(value).collect(),
        large,
    };
    // The picture takes the room that the two other rows leave.
    let rest = CHIP.y + CONTROLS + 4.0 * ui.spacing().item_spacing.y;
    let room = ui.available_height() - rest;
    let (width, height) = if large {
        (ui.available_width().max(WIDTH), room.max(HEIGHTS.0))
    } else {
        (WIDTH, room.clamp(HEIGHTS.0, HEIGHTS.1))
    };
    let shown = ui.vertical(|ui| {
        panel.follow_link(ui);
        panel.places(ui, width, actions);
        panel.picture(ui, vec2(width, height), actions);
        panel.controls(ui, actions);
    });
    if panel_window::takes_keys(ui, shown.response.rect) {
        panel.keys(ui, actions);
    }
}

/// The things that the rows need.
struct Panel<'a> {
    controller: &'a Controller,
    device: &'a DeviceModel,
    infos: &'static [ParamInfo],
    /// All parameter values.
    values: Vec<f32>,
    large: bool,
}

impl Panel<'_> {
    fn id(&self) -> DeviceId {
        self.device.id
    }

    /// Give an ID for a part of the panel. The large view has its own IDs.
    fn part_id(&self, part: &str, n: usize) -> Id {
        Id::unique(("eq", part, self.id().0, n, self.large))
    }

    fn state(&self, n: usize) -> f32 {
        self.values[POINT[n].state]
    }

    /// Tell if place `n` has a point.
    fn exists(&self, n: usize) -> bool {
        self.state(n) != eq::STATE_NONE
    }

    fn kind(&self, n: usize) -> PointType {
        PointType::from_value(self.values[POINT[n].kind])
    }

    /// Give a value as text, for example `1.20 kHz`.
    fn text(&self, index: usize) -> String {
        self.infos[index].short_text(self.values[index], false)
    }

    /// Give the selected place: the first point if the user selected none.
    fn selected(&self, ctx: &Context) -> usize {
        ctx.data(|d| d.get_temp::<usize>(self.selection_id()))
            .or_else(|| (0..eq::POINTS).find(|n| self.exists(*n)))
            .unwrap_or(0)
    }

    fn selection_id(&self) -> Id {
        Id::unique(("eq point", self.id().0))
    }

    fn select(&self, ctx: &Context, n: usize) {
        ctx.data_mut(|d| d.insert_temp(self.selection_id(), n));
    }

    /// Select the point whose knob a modulator or an automation lane looks for.
    fn follow_link(&self, ui: &Ui) {
        let learn = |index| Some(LearnTarget::Device(self.id(), index));
        let wanted = knob_link::wanted_index(ui.ctx(), self.infos.len(), learn);
        if let Some(point) = wanted.and_then(eq::point_of) {
            self.select(ui.ctx(), point);
        }
    }

    /// Give an action that changes the EQ in an undo step of its own.
    fn edit(&self, label: &'static str, changes: Vec<(usize, f32)>) -> Action {
        Action::Device(DeviceAction::Edit(self.id(), label, changes))
    }

    /// Give the action that puts a point back into a place, with a gain of 0 dB.
    fn add_place(&self, n: usize) -> Action {
        let place = POINT[n];
        self.edit(
            "Add EQ point",
            vec![(place.gain, 0.0), (place.state, eq::STATE_ON)],
        )
    }

    /// Add a point at a place of the picture and select it.
    fn add_at(&self, ctx: &Context, (hz, db): (f32, f32), actions: &mut Vec<Action>) {
        if let Some(n) = self.controller.free_eq_point(self.id(), hz) {
            self.select(ctx, n);
        }
        actions.push(DeviceAction::AddEqPoint(self.id(), hz, db).into());
    }

    fn remove(&self, n: usize) -> Action {
        self.edit("Remove EQ point", vec![(POINT[n].state, eq::STATE_NONE)])
    }

    /// Give the action that turns a point on or off, or adds it again.
    fn toggle(&self, n: usize) -> Action {
        let state = POINT[n].state;
        match self.state(n) {
            eq::STATE_ON => self.edit("EQ point off", vec![(state, eq::STATE_OFF)]),
            eq::STATE_OFF => self.edit("EQ point on", vec![(state, eq::STATE_ON)]),
            _ => self.add_place(n),
        }
    }

    /// Give the action that sets the type of a point. A quality for another
    /// use (a narrow bell) makes a peak on a cut, so it gets its default.
    fn set_kind(&self, n: usize, kind: PointType) -> Action {
        let place = POINT[n];
        let mut changes = vec![(place.kind, kind.value())];
        if kind.default_q() != self.kind(n).default_q() {
            changes.push((place.q, kind.default_q()));
        }
        self.edit("EQ point type", changes)
    }

    /// Give the action that changes the quality by a movement in points: of the wheel, or of
    /// a drag. Small movements add up to steps.
    fn turn_q(&self, ui: &Ui, n: usize, points: f32, is_wheel: bool) -> Option<Action> {
        let q = POINT[n].q;
        let (info, value) = (&self.infos[q], self.values[q]);
        let wanted = value * 2.0_f32.powf(points / Q_POINTS);
        let part = info.to_normalized(wanted) - info.to_normalized(value);
        let id = self.part_id("hand", q);
        let new = if is_wheel {
            snap::rolled(ui, id, info, value, part)
        } else {
            snap::moved(ui, id, info, value, part)
        };
        new.map(|new| DeviceAction::Param(self.id(), q, new).into())
    }

    /// Give the action that sets the value of a double-click: 0 dB, or the
    /// default quality of a type without a gain.
    fn reset(&self, n: usize) -> Action {
        let (place, kind) = (POINT[n], self.kind(n));
        if kind.has_gain() {
            Action::Device(DeviceAction::Param(self.id(), place.gain, 0.0))
        } else {
            Action::Device(DeviceAction::Param(self.id(), place.q, kind.default_q()))
        }
    }

    /// Give the texts of the values of a point that the handle moves.
    fn values_text(&self, n: usize) -> String {
        let place = POINT[n];
        let second = if self.kind(n).has_gain() {
            self.text(place.gain)
        } else {
            format!("Q {}", self.text(place.q))
        };
        format!("{} · {second}", self.text(place.freq))
    }

    /// Show the 8 places: a number for each point, "+" for a free place.
    fn places(&self, ui: &mut Ui, width: f32, actions: &mut Vec<Action>) {
        let selected = self.selected(ui.ctx());
        ui.horizontal(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 3.0;
            for n in 0..eq::POINTS {
                let response = self.chip(ui, n, n == selected);
                if response.clicked() {
                    self.select(ui.ctx(), n);
                    if !self.exists(n) {
                        actions.push(self.add_place(n));
                    }
                }
                if self.exists(n) {
                    response.context_menu(|ui| self.point_menu(ui, n, actions));
                }
            }
            ui.add_space(6.0);
            ui.label(
                RichText::new("Double-click the picture to add a point")
                    .weak()
                    .font(label_font(ui.style())),
            );
            if !self.large {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    panel_window::button(ui, self.id());
                });
            }
        });
    }

    /// Show the box of place `n`.
    fn chip(&self, ui: &mut Ui, n: usize, selected: bool) -> Response {
        let (rect, response) = ui.allocate_exact_size(CHIP, Sense::click());
        let exists = self.exists(n);
        let number = n + 1;
        response.widget_info(|| {
            let text = if exists {
                format!("Point {number}")
            } else {
                format!("Add point {number}")
            };
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), text)
        });
        let palette = Palette::of_ui(ui);
        let font = label_font(ui.style());
        if exists {
            let look = Grip {
                filled: selected,
                off: self.state(n) == eq::STATE_OFF,
                edge: palette
                    .line_width
                    .max(if response.hovered() { 2.0 } else { 1.0 }),
            };
            let text = number.to_string();
            handle::grip(ui, ui.painter(), rect, &text, font, look);
        } else {
            let color = if response.hovered() {
                palette.text
            } else {
                ui.visuals().weak_text_color()
            };
            let edge = Stroke::new(1.0, palette.grid_line);
            ui.painter()
                .rect_stroke(rect, 3.0, edge, StrokeKind::Inside);
            ui.painter()
                .text(rect.center(), Align2::CENTER_CENTER, "+", font, color);
        }
        response.hint_with(|| match self.state(n) {
            eq::STATE_ON => format!("Point {number} is on. Click to select it."),
            eq::STATE_OFF => format!("Point {number} is off. Click to select it."),
            _ => format!("Click to add point {number}."),
        })
    }

    /// Show the picture with the handles.
    fn picture(&self, ui: &mut Ui, size: Vec2, actions: &mut Vec<Action>) {
        let rate = self.controller.sample_rate().unwrap_or(48_000) as f32;
        let curve = eq::Response::new(&self.values, rate);
        let selected = self.selected(ui.ctx());
        let spectrum = self.controller.spectrum(self.id());
        let level = spectrum.map(|s| move |hz: f32, width: f32| s.level_at(hz, width, rate));
        let part = |hz: f32| curve.point_db(selected, hz);
        let plot = FrequencyPlot {
            sense: Sense::click(),
            labels: Some(small_mono(ui.style())),
            spectrum: level.as_ref().map(|f| f as &dyn Fn(f32, f32) -> f32),
            before: true,
            part: (self.state(selected) == eq::STATE_ON).then_some(&part),
            ..FrequencyPlot::new(size, RANGE)
        };
        let (response, axes) = plot.show(ui, |hz| curve.db(hz));
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "EQ picture")
        });
        let pointer = response.hover_pos();
        let place = |at: Pos2| (axes.hz(at.x), axes.db(at.y));
        if response.double_clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            self.add_at(ui.ctx(), place(at), actions);
        }
        let menu_id = self.part_id("menu place", 0);
        if response.secondary_clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            ui.data_mut(|d| d.insert_temp(menu_id, at));
        }
        response.context_menu(|ui| {
            let at = ui.data(|d| d.get_temp::<Pos2>(menu_id));
            self.picture_menu(ui, at.map(place), actions);
        });
        let response = response.hint(
            "Double-click to add a point. Right-click for the menu. The filled area is the \
             spectrum after the EQ, the thin line is the spectrum before it.",
        );

        // The selected handle is the last one: it is on top.
        let others = (0..eq::POINTS).filter(|n| *n != selected);
        let points = others.chain([selected]).filter(|n| self.exists(*n));
        let mut tag = None;
        for n in points {
            let (handle, hot) = self.handle(ui, &axes, n, n == selected, actions);
            if hot {
                tag = Some((n, handle));
            }
        }
        if let Some((n, grip)) = tag {
            let text = format!("{} · {}", self.kind(n).name(), self.values_text(n));
            let tag = Tag::new(ui, text, label_mono(ui.style()));
            // On the side away from the 0 dB line, so the curve stays free.
            let (above, below) = (grip.top() - 5.0 - tag.size().y, grip.bottom() + 5.0);
            let low = grip.center().y > axes.y(0.0) + 1.0;
            let y = if above < axes.rect.top() || low && below + tag.size().y < axes.rect.bottom() {
                below
            } else {
                above
            };
            let at = pos2(grip.center().x - tag.size().x / 2.0, y);
            tag.paint(ui, &ui.painter_at(axes.rect), axes.rect, at);
        } else if let Some(at) = pointer.filter(|_| response.hovered()) {
            // The place of the new point.
            let look = Grip {
                filled: false,
                off: true,
                edge: 1.0,
            };
            let rect = Rect::from_center_size(at, GRIP);
            let painter = ui.painter_at(axes.rect);
            handle::grip(ui, &painter, rect, "+", label_font(ui.style()), look);
        }
    }

    /// Show the handle of point `n` and change the point that the user moves.
    /// Give its box and tell if the pointer has it.
    fn handle(
        &self,
        ui: &Ui,
        axes: &FrequencyAxes,
        n: usize,
        selected: bool,
        actions: &mut Vec<Action>,
    ) -> (Rect, bool) {
        let (place, kind) = (POINT[n], self.kind(n));
        let level = if kind.has_gain() {
            self.values[place.gain]
        } else {
            kind.q_level(self.values[place.q])
        };
        let at = axes.point(self.values[place.freq], level);
        let room = axes.rect.shrink2(GRIP / 2.0);
        let grip = Rect::from_center_size(room.clamp(at), GRIP);
        let id = self.part_id("handle", n);
        let response = ui.interact(grip.expand(REACH), id, Sense::click_and_drag());
        response.widget_info(|| {
            let info = &self.infos[place.freq];
            let position = f64::from(info.to_normalized(self.values[place.freq]));
            egui::WidgetInfo::slider(true, position, format!("Point {} handle", n + 1))
        });
        if response.clicked() || response.secondary_clicked() || response.drag_started() {
            self.select(ui.ctx(), n);
        }
        let wheel = wheel::turn_points(ui, &response, response.id);
        if response.double_clicked() {
            actions.push(self.reset(n));
        } else if wheel != 0.0 {
            actions.extend(self.turn_q(ui, n, wheel, true));
        } else if response.dragged() {
            self.drag(ui, axes, &response, (n, at), actions);
        }
        response.context_menu(|ui| self.point_menu(ui, n, actions));
        let targets = (self.moves(n)).map(|index| LearnTarget::Device(self.id(), index));
        learn::mark(&response, self.controller, &targets);

        let hot = response.hovered() || response.dragged();
        let look = Grip {
            filled: selected,
            off: self.state(n) == eq::STATE_OFF,
            edge: Palette::of_ui(ui)
                .line_width
                .max(if hot { 2.0 } else { 1.0 }),
        };
        let painter = ui.painter_at(axes.rect);
        let text = (n + 1).to_string();
        handle::grip(ui, &painter, grip, &text, label_font(ui.style()), look);
        response
            .on_hover_and_drag_cursor(CursorIcon::Move)
            .hint_with(|| self.handle_hint(n));
        (grip, hot)
    }

    /// Give the two parameters that a drag of point `n` changes.
    fn moves(&self, n: usize) -> [usize; 2] {
        let place = POINT[n];
        let level = if self.kind(n).has_gain() {
            place.gain
        } else {
            place.q
        };
        [place.freq, level]
    }

    /// Move point `n`, whose handle is at `at`, with the drag of `response`.
    fn drag(
        &self,
        ui: &Ui,
        axes: &FrequencyAxes,
        response: &Response,
        (n, at): (usize, Pos2),
        actions: &mut Vec<Action>,
    ) {
        if ui.input(|i| i.modifiers.alt) {
            // The handle stays: only the quality changes.
            let step = handle::drag_step(ui, response);
            actions.extend(self.turn_q(ui, n, -step.y, false));
            handle::keep_place(ui, response, at);
        } else if let Some(at) = handle::drag_place(ui, response, at) {
            let (place, kind) = (POINT[n], self.kind(n));
            let level = axes.db(at.y);
            let second = if kind.has_gain() {
                (place.gain, level)
            } else {
                (place.q, kind.q_at_level(level))
            };
            let changes = [(place.freq, axes.hz(at.x)), second].map(|(index, value)| {
                let (info, now) = (&self.infos[index], self.values[index]);
                let id = self.part_id("hand", index);
                (index, snap::settle(ui, id, info, now, value))
            });
            actions.push(DeviceAction::Params(self.id(), changes.to_vec()).into());
        }
    }

    fn handle_hint(&self, n: usize) -> String {
        let place = POINT[n];
        let kind = self.kind(n);
        let (drag, double_click) = if kind.has_gain() {
            ("frequency and gain. Wheel: Q", "0 dB")
        } else {
            ("frequency and Q", "default Q")
        };
        let gain = if kind.has_gain() {
            format!(", {}", self.text(place.gain))
        } else {
            String::new()
        };
        let limit = if self.device.old_ranges && n < 4 {
            let info = &self.infos[place.freq];
            format!(
                "\nThis point goes from {} to {}: a modulator, a MIDI controller or a key of \
                 an older project moves it.",
                info.format(info.min),
                info.format(info.max)
            )
        } else {
            String::new()
        };
        format!(
            "Point {}: {}, {}{gain}, Q {}\nDrag: {drag}. Shift: fine steps. Double-click: \
             {double_click}. Right-click: type. Delete: remove.{limit}",
            n + 1,
            kind.name(),
            self.text(place.freq),
            self.text(place.q),
        )
    }

    /// Show the menu of a point: the types, on or off, and remove.
    fn point_menu(&self, ui: &mut Ui, n: usize, actions: &mut Vec<Action>) {
        let parts = self.moves(n).map(|index| {
            let target = LearnTarget::Device(self.id(), index);
            (self.infos[index].name, target)
        });
        learn::part_items(ui, self.controller, &parts, actions);
        ui.separator();
        let current = self.kind(n);
        for kind in PointType::ALL {
            let text = match kind.name().split_once("cut ") {
                Some((side, slope)) => format!("{side}cut {slope} dB/octave"),
                None => kind.name().to_owned(),
            };
            if ui.radio(kind == current, text).clicked() {
                if kind != current {
                    actions.push(self.set_kind(n, kind));
                }
                ui.close();
            }
        }
        ui.separator();
        let mut on = self.state(n) == eq::STATE_ON;
        if menu_check(ui, true, &mut on, ("On", KeyCommand::PanelSwitch)).clicked() {
            actions.push(self.toggle(n));
            ui.close();
        }
        if ui.add(menu_button("Remove", KeyCommand::Delete)).clicked() {
            actions.push(self.remove(n));
            ui.close();
        }
    }

    /// Show the menu of the picture. `at` is the frequency and the gain of the click.
    fn picture_menu(&self, ui: &mut Ui, at: Option<(f32, f32)>, actions: &mut Vec<Action>) {
        if ui
            .add(menu_button("Add a point here", KeyCommand::AddPoint))
            .clicked()
        {
            if let Some(at) = at {
                self.add_at(ui.ctx(), at, actions);
            }
            ui.close();
        }
        ui.separator();
        for points in START_POINTS {
            if ui
                .button(format!("Set {points} points"))
                .hint("Put flat points in place of all points of this EQ")
                .clicked()
            {
                let values = eq::start_values(points);
                let changes = values.into_iter().enumerate();
                let changes = changes.filter(|(index, _)| *index != eq::OUTPUT);
                actions.push(self.edit("Set EQ points", changes.collect()));
                self.select(ui.ctx(), 0);
                ui.close();
            }
        }
        ui.separator();
        for points in START_POINTS {
            let current = self.controller.eq_start_points() == points;
            if ui
                .radio(current, format!("New EQs start with {points} points"))
                .clicked()
            {
                actions.push(AnalyzerAction::EqStartPoints(points).into());
                ui.close();
            }
        }
    }

    /// Show the controls of the selected point and the output.
    fn controls(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let n = self.selected(ui.ctx());
        let place = POINT[n];
        let id = self.id();
        let target = ParamTarget {
            learn: |index| Some(LearnTarget::Device(id, index)),
            action: |index, value| {
                if index == place.kind {
                    self.set_kind(n, PointType::from_value(value))
                } else {
                    Action::Device(DeviceAction::Param(id, index, value))
                }
            },
            favorites_of: None,
            favorites: Vec::new(),
            mapping: (self.controller.rack_of_device(id))
                .map(|owner| (owner, MacroSource::Device(id))),
        };
        let reasons = |index: usize| {
            if index == eq::OUTPUT {
                None
            } else if !self.exists(n) {
                Some(NO_POINT)
            } else if index == place.gain && !self.kind(n).has_gain() {
                Some(NO_GAIN)
            } else {
                None
            }
        };
        let salt = self.part_id("knobs", 0);
        let knobs = Knobs::new(self.controller, salt, self.infos, &self.values, &target)
            .with_reasons(&reasons);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (index, label) in [
                (place.kind, "Type"),
                (place.freq, "Freq"),
                (place.gain, "Gain"),
                (place.q, "Q"),
            ] {
                knobs.control_labeled(ui, index, label, actions);
            }
            let attach = |ui: &Ui, button: &Response, actions: &mut Vec<Action>| {
                knobs.attach(ui, button, place.state, actions)
            };
            ui.vertical(|ui| self.buttons(ui, n, &attach, actions));
            knobs.control_labeled(ui, eq::OUTPUT, "Output", actions);
        });
    }

    /// Show the buttons of the selected point, one above the other. `attach` gives the switch of
    /// the point the parts of a control (see [`Knobs::attach`]).
    fn buttons(
        &self,
        ui: &mut Ui,
        n: usize,
        attach: &dyn Fn(&Ui, &Response, &mut Vec<Action>) -> bool,
        actions: &mut Vec<Action>,
    ) {
        ui.spacing_mut().item_spacing.y = 4.0;
        ui.spacing_mut().interact_size.y = BUTTON.y;
        ui.spacing_mut().button_padding = vec2(4.0, 1.0);
        let exists = self.exists(n);
        let state = self.state(n);
        let (text, hint) = match state {
            eq::STATE_ON => ("On", "The point is on. Click to turn it off (Enter)"),
            eq::STATE_OFF => ("Off", "The point is off. Click to turn it on (Enter)"),
            _ => ("Add", "Add the point (Enter)"),
        };
        let button = Button::new(text).selected(state == eq::STATE_ON);
        let switch = ui.add_sized(BUTTON, button).hint(hint);
        // A place without a point has no state for a controller.
        let is_click = !exists || attach(ui, &switch, actions);
        if is_click && switch.clicked() {
            actions.push(self.toggle(n));
        }
        ui.add_enabled_ui(exists, |ui| {
            let listening = self.controller.eq_listening() == Some((self.id(), n));
            let listen = ui
                .add_sized(BUTTON, Button::new("Listen").selected(listening))
                .hint("Hold to hear only the range of this point")
                .why(NO_POINT);
            if listen.is_pointer_button_down_on() && !listening {
                actions.push(AnalyzerAction::ListenEqPoint(Some((self.id(), n))).into());
            }
            if ui
                .add_sized(BUTTON, Button::new("Remove"))
                .hint("Remove the point (Delete). Its automation stays")
                .why(NO_POINT)
                .clicked()
            {
                actions.push(self.remove(n));
            }
        });
    }

    /// Do the keys of the selected point: Delete removes it, Enter turns it on
    /// or off, the arrows move it, Page Up and Page Down change the quality.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let n = self.selected(ui.ctx());
        let (delete, enter, steps, fine) = ui.input_mut(|input| {
            let mut count = |key| input.count_and_consume_key(Modifiers::NONE, key) as f32;
            let delete = count(Key::Delete) + count(Key::Backspace);
            let enter = count(Key::Enter);
            let steps = [
                count(Key::ArrowRight) - count(Key::ArrowLeft),
                count(Key::ArrowUp) - count(Key::ArrowDown),
                count(Key::PageUp) - count(Key::PageDown),
            ];
            (delete, enter, steps, input.modifiers.shift)
        });
        if enter > 0.0 {
            actions.push(self.toggle(n));
        }
        if !self.exists(n) {
            return;
        }
        if delete > 0.0 {
            actions.push(self.remove(n));
            return;
        }
        let [along, up, quality] = steps;
        let PointParams { freq, gain, q, .. } = POINT[n];
        // A semitone, 0.5 dB and 1/6 octave, or fine: 10 cents, 0.1 dB and 1/24 octave.
        let (cents, db, octave) = if fine {
            (10.0, 0.1, 24.0)
        } else {
            (100.0, 0.5, 6.0)
        };
        let mut set = |index: usize, value: f32| {
            let value = self.infos[index].clamp(value);
            actions.push(DeviceAction::Param(self.id(), index, value).into());
        };
        if along != 0.0 {
            let ratio = 2.0_f32.powf(along * cents / 1_200.0);
            set(freq, self.values[freq] * ratio);
        }
        if up != 0.0 && self.kind(n).has_gain() {
            set(gain, self.values[gain] + up * db);
        }
        if quality != 0.0 {
            set(q, self.values[q] * 2.0_f32.powf(quality / octave));
        }
    }
}
