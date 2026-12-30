//! The panel of the time shaper: the buttons, the sound of the last bars ([`sound`]), the curves
//! over the pattern ([`curve`]) with the points that the user draws ([`points`]), and the knobs.
//!
//! The curves come from the formulas of the engine ([`time_shaper::Curves`]), the place of now and
//! the read position from the engine ([`ReadHead`]).
//!
//! While the pointer is on the panel, the keys of [`Panel::keys`] belong to it.

use eframe::egui::{Button, Id, Key, Modifiers, Response, RichText, Ui, vec2};
use sounder_dsp::effects::drawn_shape::LineKind;
use sounder_dsp::effects::time_shaper::{
    self, CHANGE, CurveParams, CurvePoint, Curves, DRAWN, GATE, GATE_WIDTH, LENGTH, MIX, PATTERN,
    SMOOTH, TIME_CURVE, VOLUME_CURVE, VOLUME_ON,
};
use sounder_dsp::{Playback, ReadHead};
use sounder_model::{DeviceModel, LearnTarget};
use sounder_ui::wheel;

use super::actions::{Action, DeviceAction};
use super::info::Hint;
use super::panel_parts::{PanelKnobs, Parts, menu_item, menu_item_with, panel_width};
use super::panel_window::DevicePanel;
use super::shortcuts::KeyCommand;
use super::{history_picture, knob_link, panel_window, picture};
use crate::controller::Controller;

mod curve;
mod points;
mod sound;

use points::Grid;

/// The width of the panel in points.
const WIDTH: f32 = 710.0;

/// The width of the picture of the sound in points.
const SOUND_WIDTH: f32 = 74.0;

/// The space between the two pictures in points.
const GAP: f32 = 4.0;

/// The height of the buttons in points.
const BUTTON_HEIGHT: f32 = 20.0;

/// The change of the mix for each point of a wheel turn.
const MIX_PER_POINT: f32 = 0.002;

/// The names and the hints of the lines.
const LINES: [(LineKind, &str, &str); 3] = [
    (
        LineKind::Corners,
        "Corners",
        "A straight line to the next point",
    ),
    (
        LineKind::Smooth,
        "Smooth line",
        "A smooth line to the next point. It never goes over a point",
    ),
    (
        LineKind::Steps,
        "Steps",
        "The value stays until the next point: a slice or a gate",
    ),
];

const NOT_DRAWN: &str = "Only the pattern Drawn has points. Click \"Draw this\" first.";

const CANNOT_DRAW: &str = "The curve is drawn already, or the parts of this pattern do not fit \
                           into the bars of this time signature.";

/// The curve whose points have handles: a state of the window, not a part of the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Time,
    Volume,
}

impl Tab {
    fn curve(self) -> &'static CurveParams {
        match self {
            Self::Time => &TIME_CURVE,
            Self::Volume => &VOLUME_CURVE,
        }
    }
}

/// The panel and its large window.
pub const PANEL: DevicePanel = DevicePanel::new(show, WIDTH, [1000.0, 440.0], 300.0).quiet();

/// Show the panel of a time shaper. In the large view (`large`) the pictures fill the window.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    device: &DeviceModel,
    large: bool,
    actions: &mut Vec<Action>,
) {
    let width = panel_width(ui, large, WIDTH);
    let name = "time shaper panel";
    let parts = Parts::new(controller, device, large, name, "Reset value");
    let signature = controller.play_signature();
    let bar_beats = 4.0 * f64::from(signature.numerator()) / f64::from(signature.denominator());
    let tab = tab(ui, &parts);
    let history = controller.level_history(device.id);
    let now = history.and_then(|history| history.now());
    let is_drawn = parts.values[PATTERN] as usize == DRAWN;
    let panel = Panel {
        curves: Curves::new(&parts.values, bar_beats),
        points: if tab == Tab::Volume || is_drawn {
            time_shaper::points(tab.curve(), &parts.values)
        } else {
            Vec::new()
        },
        now: now.and_then(|point| match point.playback {
            Playback::Read(head) => Some(head),
            _ => None,
        }),
        bar_beats,
        tab,
        parts,
    };
    let height = panel.parts.picture_height(ui, BUTTON_HEIGHT, 1.0);
    let shown = ui.vertical(|ui| {
        panel.parts.with_knobs(|knobs| {
            panel.buttons(ui, width, knobs, actions);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                panel.sound_picture(ui, vec2(SOUND_WIDTH, height));
                let size = vec2(width - SOUND_WIDTH - GAP, height);
                panel.curve_picture(ui, size, actions);
            });
            ui.horizontal_top(|ui| {
                let list = [(SMOOTH, "Smooth"), (GATE_WIDTH, "Gate width"), (MIX, "Mix")];
                panel.parts.knobs(ui, knobs, &list, knob_hint, actions);
                panel.parts.mark(ui);
                panel.drawing_controls(ui, knobs, actions);
            });
        });
    });
    let rect = shown.response.rect;
    if ui.is_rect_visible(rect) {
        history_picture::watch(ui, controller, device.id);
    }
    if panel_window::takes_keys(ui, rect) {
        panel.keys(ui, actions);
    }
}

fn tab_id(parts: &Parts<'_>) -> Id {
    Id::unique(("time shaper curve", parts.id.0))
}

/// Give the curve with the handles. An automation lane or a modulator that looks for its
/// parameter selects it.
fn tab(ui: &Ui, parts: &Parts<'_>) -> Tab {
    let learn = |index| Some(LearnTarget::Device(parts.id, index));
    if let Some(index) = knob_link::wanted_index(ui.ctx(), parts.infos.len(), learn) {
        let tab = if index >= VOLUME_ON {
            Tab::Volume
        } else {
            Tab::Time
        };
        ui.data_mut(|d| d.insert_temp(tab_id(parts), tab));
    }
    ui.data(|d| d.get_temp(tab_id(parts))).unwrap_or(Tab::Time)
}

/// The things that the rows need.
struct Panel<'a> {
    parts: Parts<'a>,
    curves: Curves,
    /// The points of the curve of the tab in the order of the time. None for a fixed pattern.
    points: Vec<CurvePoint>,
    /// The place of now, while the engine runs the device and the song plays.
    now: Option<ReadHead>,
    /// The length of a bar in quarter notes.
    bar_beats: f64,
    tab: Tab,
}

impl Panel<'_> {
    fn is_volume_on(&self) -> bool {
        self.parts.values[VOLUME_ON] >= 0.5
    }

    /// Tell if the curve of the tab has no effect now.
    fn is_off(&self) -> bool {
        self.tab == Tab::Volume && !self.is_volume_on()
    }

    /// Show the menus of the pattern, the choice of the curve, and Large.
    fn buttons(&self, ui: &mut Ui, width: f32, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.spacing_mut().interact_size.y = BUTTON_HEIGHT;
            for (index, hint) in [
                (
                    PATTERN,
                    "Pattern: how the sound moves in time (Left and Right on the picture)",
                ),
                (LENGTH, "Length of the pattern in bars"),
                (CHANGE, "Change: where a new pattern or curve starts"),
                (
                    GATE,
                    "Gate: closes the sound in each part of this length. The handle W sets how \
                     long it is open",
                ),
            ] {
                if matches!(index, CHANGE | GATE) {
                    ui.add_space(3.0);
                    ui.label(RichText::new(self.parts.infos[index].name).small());
                }
                if let Some(response) = knobs.bare().control(ui, index, "", actions) {
                    response.hint(hint);
                }
            }
            ui.add_space(6.0);
            for (tab, name, hint) in [
                (
                    Tab::Time,
                    "Time",
                    "Show the points of the time curve (Enter)",
                ),
                (
                    Tab::Volume,
                    "Volume",
                    "Show the points of the volume curve (Enter)",
                ),
            ] {
                let button = Button::selectable(self.tab == tab, name);
                let response = ui.add_sized(vec2(52.0, BUTTON_HEIGHT), button).hint(hint);
                if response.clicked() {
                    self.select_tab(ui, tab);
                }
            }
            self.parts.large_button(ui);
        });
    }

    fn select_tab(&self, ui: &Ui, tab: Tab) {
        ui.data_mut(|d| d.insert_temp(tab_id(&self.parts), tab));
    }

    /// Give the action that makes points from the present pattern, or `None` if it has no points
    /// for this time signature.
    fn draw_this(&self) -> Option<Action> {
        let (repeats, points) = time_shaper::pattern_points(&self.parts.values, self.bar_beats)?;
        let mut changes = time_shaper::point_params(&TIME_CURVE, &points);
        changes.extend([
            (PATTERN, DRAWN as f32),
            (TIME_CURVE.repeats, repeats as f32),
        ]);
        let label = "Draw this pattern";
        Some(Action::Device(DeviceAction::Edit(
            self.parts.id,
            label,
            changes,
        )))
    }

    /// Show the lines, the grid and the repeats of a drawn curve, and the switch of the volume
    /// curve.
    fn drawing_controls(&self, ui: &mut Ui, knobs: &PanelKnobs<'_>, actions: &mut Vec<Action>) {
        let size = vec2(74.0, BUTTON_HEIGHT);
        let has_points = self.tab == Tab::Volume || !self.points.is_empty();
        let off_button = |ui: &mut Ui, name: &str| {
            ui.add_enabled(false, Button::new(name).min_size(size))
                .why(NOT_DRAWN);
        };
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = vec2(3.0, 4.0);
            ui.spacing_mut().interact_size.y = size.y;
            ui.spacing_mut().button_padding.x = 3.0;
            ui.add_space((self.parts.knob_height() - 2.0 * size.y - 4.0) / 2.0);
            ui.horizontal(|ui| {
                for (line, name, hint) in LINES {
                    if !has_points {
                        off_button(ui, name);
                        continue;
                    }
                    let hint = format!(
                        "{hint}. It changes the line after the selected point (click a point), \
                         or all lines"
                    );
                    let button = Button::selectable(self.line(ui) == Some(line), name);
                    if ui.add_sized(size, button).hint(hint).clicked() {
                        actions.extend(self.set_line(self.selected(ui), line));
                    }
                }
                ui.add_space(6.0);
                let is_on = self.is_volume_on();
                let hint = "Volume curve: a level for each place of the pattern, for example a \
                            pump or a gate of your own";
                let state = (VOLUME_ON, if is_on { 0.0 } else { 1.0 }, is_on);
                let button = (vec2(90.0, size.y), "Volume curve", hint);
                (self.parts).switch(ui, knobs, button, state, actions);
            });
            ui.horizontal(|ui| {
                let present = self.grid(ui);
                for grid in Grid::ALL {
                    if !has_points {
                        off_button(ui, grid.name());
                        continue;
                    }
                    let button = Button::selectable(grid == present, grid.name());
                    let hint = "The grid of the points. Shift moves a point without the grid";
                    if ui.add_sized(size, button).hint(hint).clicked() {
                        ui.data_mut(|d| d.insert_temp(self.grid_id(), grid));
                    }
                }
                ui.add_space(6.0);
                let repeats = self.tab.curve().repeats;
                if let Some(response) = knobs.bare().control(ui, repeats, "", actions) {
                    response.hint(
                        "Repeats: how often the drawn curve runs in the pattern. The points are \
                         in its first run",
                    );
                }
                ui.add_space(6.0);
                let action = self.draw_this();
                let button = Button::new("Draw this").min_size(vec2(66.0, BUTTON_HEIGHT));
                let response = ui
                    .add_enabled(action.is_some(), button)
                    .hint("Make points from this pattern: the start of your own curve")
                    .why(CANNOT_DRAW);
                if response.clicked() {
                    actions.extend(action);
                    self.select_tab(ui, Tab::Time);
                }
            });
        });
    }

    /// Give the line of the selected point, or of all points if they have the same one.
    fn line(&self, ui: &Ui) -> Option<LineKind> {
        if let Some(n) = self.selected(ui) {
            return Some(self.points[n].line);
        }
        let first = self.points.first()?.line;
        (self.points.iter().all(|point| point.line == first)).then_some(first)
    }

    /// Change the mix with the wheel over `response`.
    fn turn_mix(&self, ui: &Ui, response: &Response, actions: &mut Vec<Action>) {
        let points = wheel::turn_points(ui, response, self.parts.part_id("wheel"));
        let value = self.parts.values[MIX] + points * MIX_PER_POINT;
        actions.extend(self.parts.roll_to(ui, MIX, value));
    }

    /// Show the menu of the picture or of a point.
    fn menu(&self, ui: &mut Ui, point: Option<usize>, actions: &mut Vec<Action>) {
        if let Some(n) = point {
            menu_item_with(
                ui,
                "Remove point",
                KeyCommand::Delete,
                self.remove_point(n),
                actions,
            );
            for (line, name, _) in LINES {
                menu_item(ui, name, self.set_line(Some(n), line), actions);
            }
            ui.separator();
        }
        menu_item(ui, "Draw this pattern", self.draw_this(), actions);
        ui.separator();
        let all = |curve: &CurveParams| -> Vec<usize> {
            let points = 0..time_shaper::MAX_POINTS;
            let points = points.flat_map(|n| [curve.time(n), curve.value(n), curve.line(n)]);
            points.chain([curve.count, curve.repeats]).collect()
        };
        for (name, list) in [
            ("Reset time curve", all(&TIME_CURVE)),
            ("Reset volume curve", all(&VOLUME_CURVE)),
            (
                "Reset pattern",
                vec![
                    PATTERN, LENGTH, CHANGE, GATE, GATE_WIDTH, SMOOTH, MIX, VOLUME_ON,
                ],
            ),
        ] {
            menu_item(ui, name, self.parts.reset(name, &list), actions);
        }
    }

    /// Do the keys of the panel: Left and Right change the pattern, Up and Down the mix, Page Up
    /// and Page Down the gate width, Enter the curve with the handles, Delete removes the point
    /// under the pointer. Shift gives fine steps.
    fn keys(&self, ui: &Ui, actions: &mut Vec<Action>) {
        let keys = picture::keys(ui);
        let removes = ui.input_mut(|input| {
            [Key::Delete, Key::Backspace]
                .map(|key| input.consume_key(Modifiers::NONE, key))
                .contains(&true)
        });
        if let Some(n) = self.hot_point(ui).filter(|_| removes) {
            actions.extend(self.remove_point(n));
        }
        if keys.enter {
            let other = if self.tab == Tab::Time {
                Tab::Volume
            } else {
                Tab::Time
            };
            self.select_tab(ui, other);
        }
        let [along, up, page] = keys.steps;
        let step = if keys.fine { 0.005 } else { 0.05 };
        for (index, change) in [
            (PATTERN, along),
            (MIX, up * step),
            (GATE_WIDTH, page * step),
        ] {
            if change != 0.0 {
                let value = self.parts.values[index] + change;
                actions.push(self.parts.set(index, value));
            }
        }
    }
}

/// Tell what the knob with a label does.
fn knob_hint(label: &str) -> &'static str {
    match label {
        "Smooth" => {
            "Smooth: the length of the fades at each jump of the curve and at each edge of the gate"
        }
        "Gate width" => "Gate width: the open part of each step of the gate",
        _ => "Mix: the input against the pattern",
    }
}
