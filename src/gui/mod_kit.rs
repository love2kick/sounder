//! The Mod kit in the synth panels (Synth v2, Supernova and Mono).
//!
//! - The source chips: drag a chip onto a knob and a new route modulates the
//!   knob with 50 % ([`chips`], [`knob`]).
//! - The rings: each route on a knob shows an arc outside the dial in the
//!   color of its source, to both sides for a bipolar route. A right-click
//!   on the knob shows each ring with its amount, polarity, on switch and a
//!   remove button ([`knob_menu`]).
//! - The route list ([`route_list`]) and the editors of the kit modulators
//!   ([`modulators`]): the drawn LFOs with a snap grid, the DAHDSR envelopes
//!   and the performer lanes.
//!
//! Each change sends the full new patch ([`Action::SetMods`]). The controller
//! makes one undo step of fast changes of the same routes.

use eframe::egui::{
    self, Color32, ComboBox, DragValue, Id, Pos2, Rect, Response, RichText, Sense, Shape, Slider,
    Stroke, StrokeKind, Ui, pos2, vec2,
};
use sounder_dsp::ParamInfo;
use sounder_modkit::curve::{bend, snap};
use sounder_modkit::lfo::{LfoDef, LfoMode, MAX_POINTS, Point};
use sounder_modkit::performer::{LaneDef, MAX_STEPS};
use sounder_modkit::source::{MAX_ENVELOPES, MAX_LANES, MAX_LFOS};
use sounder_modkit::{EnvDef, ModPatch, Route, Source, Target};
use sounder_ui::knob;

use super::actions::Action;
use crate::controller::mods::{ModOwner, ModPlace};
use crate::gui::info::Hint;

/// The amount of a route that a dropped chip makes.
const NEW_AMOUNT: f32 = 0.5;

/// The size of the LFO, envelope and lane editors in points.
const EDITOR_SIZE: [f32; 2] = [320.0, 96.0];

/// The radius of a point handle of the LFO editor in points.
const HANDLE: f32 = 4.0;

/// The grid choices of the LFO and lane editors: the number of parts.
const GRIDS: [u32; 5] = [0, 4, 8, 16, 32];

/// The sync choices in quarter notes, with their names. 0 is the free rate.
const SYNCS: [(f32, &str); 9] = [
    (0.0, "Free"),
    (0.125, "1/32"),
    (0.25, "1/16"),
    (0.5, "1/8"),
    (1.0, "1/4"),
    (2.0, "1/2"),
    (4.0, "1 bar"),
    (8.0, "2 bars"),
    (16.0, "4 bars"),
];

/// The payload of a drag of a source chip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KitSource(pub Source);

/// The Mod kit of one instrument for the panel.
pub struct KitView<'a> {
    /// The instrument.
    pub owner: ModOwner,
    /// The patch, the parameters and the kit of the synth.
    pub place: ModPlace<'a>,
}

impl KitView<'_> {
    fn mods(&self) -> &ModPatch {
        &self.place.mods
    }

    /// Push the action that replaces the patch with a copy that `change` changes.
    fn edit(&self, actions: &mut Vec<Action>, change: impl FnOnce(&mut ModPatch)) {
        let mut mods = self.mods().clone();
        change(&mut mods);
        actions.push(Action::SetMods(self.owner, mods));
    }

    /// Give the routes on parameter `index` with their route indices.
    fn routes_on(&self, index: usize) -> impl Iterator<Item = (usize, &Route)> {
        self.mods()
            .routes
            .iter()
            .enumerate()
            .filter(move |(_, r)| r.target == Target::Param(index as u16))
    }

    /// Give the name of `source` in this synth.
    fn name(&self, source: Source) -> &'static str {
        self.place.kit.source_name(source)
    }
}

/// Give the color of a source.
pub fn source_color(source: Source) -> Color32 {
    match source {
        Source::Lfo(_) => Color32::from_rgb(80, 200, 140),
        Source::Env(_) => Color32::from_rgb(240, 160, 60),
        Source::Macro(_) => Color32::from_rgb(230, 200, 80),
        Source::Lane(_) => Color32::from_rgb(120, 220, 230),
        Source::Velocity | Source::ReleaseVelocity | Source::Key => {
            Color32::from_rgb(180, 130, 240)
        }
        Source::Random | Source::Voice | Source::NoteOn | Source::NoteOff => {
            Color32::from_rgb(230, 110, 140)
        }
        Source::Follower => Color32::from_rgb(200, 200, 200),
        _ => Color32::from_rgb(90, 170, 240),
    }
}

/// Show the source chips: drag one onto a knob to modulate it. `all` shows
/// all sources, else the LFOs and the envelopes that the synth has and the
/// most used sources.
pub fn chips(ui: &mut Ui, view: &KitView<'_>, all: bool) {
    let kit = view.place.kit;
    let lfos = kit.first_lfo + view.mods().lfos.len();
    let envelopes = kit.first_envelope + view.mods().envelopes.len();
    let lanes = view.mods().lanes.len();
    let shown = |source: Source| {
        all || match source {
            // The kit modulators that exist and the next one of each kind.
            Source::Lfo(n) => usize::from(n) <= lfos,
            Source::Env(n) => usize::from(n) <= envelopes,
            Source::Lane(n) => usize::from(n) <= lanes,
            Source::Macro(n) => n < 2,
            other => matches!(
                other,
                Source::Velocity | Source::Key | Source::ModWheel | Source::Aftertouch
            ),
        }
    };
    for source in kit.sources().filter(|s| shown(*s)) {
        chip(ui, view, source);
    }
}

/// Show one source chip.
fn chip(ui: &mut Ui, view: &KitView<'_>, source: Source) {
    let name = view.name(source);
    ui.dnd_drag_source(
        Id::unique(("kit chip", view.owner, source.index())),
        KitSource(source),
        |ui| {
            ui.label(
                RichText::new(name)
                    .small()
                    .color(Color32::BLACK)
                    .background_color(source_color(source)),
            )
        },
    )
    .response
    .hint_with(|| format!("Drag {name} onto a knob: a new route modulates the knob with 50 %"));
}

/// Give the number of rings of the routes on the knob of parameter `index`.
pub fn ring_count(view: &KitView<'_>, index: usize) -> usize {
    view.routes_on(index).count()
}

/// Paint the rings of the routes on the knob of parameter `index` and take a
/// dropped source chip. `response` is the knob, `position` its value from 0
/// to 1. Give the number of rings.
pub fn knob(
    ui: &Ui,
    view: &KitView<'_>,
    response: &Response,
    index: usize,
    position: f32,
    actions: &mut Vec<Action>,
) -> usize {
    let mut rings = 0;
    for (_, route) in view.routes_on(index) {
        let mut color = source_color(route.source);
        if !route.on {
            color = color.gamma_multiply(0.3);
        }
        knob::modulation_ring(ui, response.rect, position, route.amount, color, rings);
        if route.bipolar || route.source.is_bipolar() {
            knob::modulation_ring(ui, response.rect, position, -route.amount, color, rings);
        }
        rings += 1;
    }
    if !view.place.kit.is_target(index) {
        return rings;
    }
    if response.dnd_hover_payload::<KitSource>().is_some() {
        ui.painter().rect_stroke(
            response.rect,
            3.0,
            Stroke::new(2.0, ui.visuals().selection.stroke.color),
            StrokeKind::Inside,
        );
    }
    if let Some(source) = super::dnd::take::<KitSource>(&response.clone()) {
        actions.push(Action::AddModRoute(
            view.owner,
            Route::new(source.0, index as u16, NEW_AMOUNT),
        ));
    }
    rings
}

/// Show the rings of the knob of parameter `index` in its right-click menu:
/// the amount, the polarity, the on switch and a remove button of each.
pub fn knob_menu(ui: &mut Ui, view: &KitView<'_>, index: usize, actions: &mut Vec<Action>) {
    let routes: Vec<(usize, Route)> = view.routes_on(index).map(|(i, r)| (i, *r)).collect();
    if routes.is_empty() {
        return;
    }
    ui.separator();
    ui.label(RichText::new("Modulation rings").small().strong());
    for (route_index, route) in routes {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(view.name(route.source))
                    .small()
                    .color(Color32::BLACK)
                    .background_color(source_color(route.source)),
            );
            route_controls(ui, view, route_index, route, actions);
        });
    }
}

/// Show the amount, the polarity, the on switch and the remove button of route `index`.
fn route_controls(
    ui: &mut Ui,
    view: &KitView<'_>,
    index: usize,
    route: Route,
    actions: &mut Vec<Action>,
) {
    let mut amount = route.amount;
    let slider = ui
        .add(
            Slider::new(&mut amount, -1.0..=1.0)
                .show_value(false)
                .clamping(egui::SliderClamping::Always),
        )
        .hint("The amount: a part of the range of the knob. Double-click: 0.");
    if slider.changed() || slider.double_clicked() {
        let amount = if slider.double_clicked() { 0.0 } else { amount };
        view.edit(actions, |m| m.routes[index].amount = amount);
    }
    ui.label(format!("{:+.0} %", route.amount * 100.0));
    let mut bipolar = route.bipolar;
    if ui
        .checkbox(&mut bipolar, "±")
        .hint("Bipolar: a source from 0 to 1 moves the knob to both sides")
        .changed()
    {
        view.edit(actions, |m| m.routes[index].bipolar = bipolar);
    }
    let mut on = route.on;
    if ui
        .checkbox(&mut on, "On")
        .hint("Turn the route off to hear the sound without it. It keeps its settings.")
        .changed()
    {
        view.edit(actions, |m| m.routes[index].on = on);
    }
    if ui
        .small_button("🗑")
        .hint("Remove the route (and the routes on its amount)")
        .clicked()
    {
        view.edit(actions, |m| m.remove_route(index));
        ui.close();
    }
}

/// Show the route list: one row for each route with its source, target,
/// amount, polarity, curve, aux source and on switch.
pub fn route_list(ui: &mut Ui, view: &KitView<'_>, actions: &mut Vec<Action>) {
    let routes = &view.mods().routes;
    if routes.is_empty() {
        ui.weak("No routes. Drag a source chip onto a knob, or add a route here.");
    }
    egui::ScrollArea::vertical()
        .id_salt(("kit routes", view.owner))
        .max_height(170.0)
        .show(ui, |ui| {
            egui::Grid::new(("kit route grid", view.owner))
                .num_columns(7)
                .striped(true)
                .show(ui, |ui| {
                    for header in ["Source", "Target", "Amount", "±", "Curve", "Aux", ""] {
                        ui.label(RichText::new(header).small().strong());
                    }
                    ui.end_row();
                    for (index, route) in routes.iter().enumerate() {
                        route_row(ui, view, index, *route, actions);
                        ui.end_row();
                    }
                });
        });
    let first_target = (0..view.place.infos.len()).find(|i| view.place.kit.is_target(*i));
    if let Some(target) = first_target
        && ui
            .button("+ Route")
            .hint("Add a route from LFO 1. Change its source and target in the list.")
            .clicked()
    {
        actions.push(Action::AddModRoute(
            view.owner,
            Route::new(Source::Lfo(0), target as u16, 0.25),
        ));
    }
}

/// Show one row of the route list.
fn route_row(
    ui: &mut Ui,
    view: &KitView<'_>,
    index: usize,
    route: Route,
    actions: &mut Vec<Action>,
) {
    source_menu(ui, view, ("source", index), route.source, false, |source| {
        view.edit(actions, |m| {
            m.routes[index].source = source;
            view.place.kit.add_modulators(m, source);
        });
    });
    target_menu(ui, view, index, route.target, actions);
    ui.horizontal(|ui| {
        let mut amount = route.amount;
        let slider = ui.add(Slider::new(&mut amount, -1.0..=1.0).show_value(false));
        if slider.changed() {
            view.edit(actions, |m| m.routes[index].amount = amount);
        }
        if slider.double_clicked() {
            view.edit(actions, |m| m.routes[index].amount = 0.0);
        }
        ui.label(format!("{:+.0} %", route.amount * 100.0));
    });
    let mut bipolar = route.bipolar;
    if ui.checkbox(&mut bipolar, "").changed() {
        view.edit(actions, |m| m.routes[index].bipolar = bipolar);
    }
    let mut curve = route.curve;
    if ui
        .add(DragValue::new(&mut curve).range(-1.0..=1.0).speed(0.01))
        .hint("The curve of the source: up from 0 moves fast at the start")
        .changed()
    {
        view.edit(actions, |m| m.routes[index].curve = curve);
    }
    source_menu(ui, view, ("aux", index), route.aux, true, |aux| {
        view.edit(actions, |m| {
            m.routes[index].aux = aux;
            view.place.kit.add_modulators(m, aux);
        });
    });
    ui.horizontal(|ui| route_switches(ui, view, index, route, actions));
}

/// Show the on switch and the remove button of route `index`.
fn route_switches(
    ui: &mut Ui,
    view: &KitView<'_>,
    index: usize,
    route: Route,
    actions: &mut Vec<Action>,
) {
    let mut on = route.on;
    if ui.checkbox(&mut on, "On").changed() {
        view.edit(actions, |m| m.routes[index].on = on);
    }
    if ui.small_button("🗑").hint("Remove the route").clicked() {
        view.edit(actions, |m| m.remove_route(index));
    }
}

/// Show a menu of the sources of the synth. `off` adds the item "None".
fn source_menu(
    ui: &mut Ui,
    view: &KitView<'_>,
    salt: (&str, usize),
    current: Source,
    off: bool,
    mut pick: impl FnMut(Source),
) {
    let text = if current == Source::Off {
        "None"
    } else {
        view.name(current)
    };
    ComboBox::from_id_salt(("kit source", view.owner, salt))
        .width(96.0)
        .selected_text(text)
        .show_ui(ui, |ui| {
            if off
                && ui
                    .selectable_label(current == Source::Off, "None")
                    .clicked()
            {
                pick(Source::Off);
            }
            for source in view.place.kit.sources() {
                if ui
                    .selectable_label(current == source, view.name(source))
                    .clicked()
                {
                    pick(source);
                }
            }
        });
}

/// Show the menu of the targets of route `index`: the parameters that the
/// synth modulates and the amounts of the other routes.
fn target_menu(
    ui: &mut Ui,
    view: &KitView<'_>,
    index: usize,
    current: Target,
    actions: &mut Vec<Action>,
) {
    let infos: &[ParamInfo] = view.place.infos;
    let text = match current {
        Target::Param(param) => infos
            .get(usize::from(param))
            .map_or("?".to_owned(), |i| i.name.to_owned()),
        Target::Route(other) => format!("Route {} amount", other + 1),
    };
    ComboBox::from_id_salt(("kit target", view.owner, index))
        .width(140.0)
        .selected_text(text)
        .show_ui(ui, |ui| {
            for (param, info) in infos.iter().enumerate() {
                if view.place.kit.is_target(param) {
                    let target = Target::Param(param as u16);
                    if ui.selectable_label(current == target, info.name).clicked() {
                        view.edit(actions, |m| m.routes[index].target = target);
                    }
                }
            }
            ui.separator();
            for other in (0..view.mods().routes.len()).filter(|o| *o != index) {
                let target = Target::Route(other as u16);
                let name = format!("Route {} amount", other + 1);
                if ui.selectable_label(current == target, name).clicked() {
                    view.edit(actions, |m| m.routes[index].target = target);
                }
            }
        });
}

/// The kind of kit modulator that the editor shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Editor {
    Lfo(usize),
    Env(usize),
    Lane(usize),
}

/// Show the editors of the kit modulators: a tab for each LFO, envelope and
/// lane of the patch, buttons for new ones and the editor of the selected tab.
pub fn modulators(ui: &mut Ui, view: &KitView<'_>, actions: &mut Vec<Action>) {
    let kit = view.place.kit;
    let mods = view.mods();
    let id = Id::unique(("kit editor tab", view.owner));
    let mut tab = ui
        .data(|d| d.get_temp::<Editor>(id))
        .unwrap_or(Editor::Lfo(0));
    ui.horizontal_wrapped(|ui| {
        for n in 0..mods.lfos.len() {
            let name = format!("LFO {}", kit.first_lfo + n + 1);
            ui.selectable_value(&mut tab, Editor::Lfo(n), name);
        }
        for n in 0..mods.envelopes.len() {
            let name = format!("Env {}", kit.first_envelope + n + 1);
            ui.selectable_value(&mut tab, Editor::Env(n), name);
        }
        for n in 0..mods.lanes.len() {
            ui.selectable_value(&mut tab, Editor::Lane(n), format!("Lane {}", n + 1));
        }
        ui.separator();
        if kit.first_lfo + mods.lfos.len() < MAX_LFOS && ui.small_button("+ LFO").clicked() {
            tab = Editor::Lfo(mods.lfos.len());
            view.edit(actions, |m| m.lfos.push(LfoDef::default()));
        }
        if kit.first_envelope + mods.envelopes.len() < MAX_ENVELOPES
            && ui.small_button("+ Env").clicked()
        {
            tab = Editor::Env(mods.envelopes.len());
            view.edit(actions, |m| m.envelopes.push(EnvDef::default()));
        }
        if mods.lanes.len() < MAX_LANES && ui.small_button("+ Lane").clicked() {
            tab = Editor::Lane(mods.lanes.len());
            view.edit(actions, |m| m.lanes.push(LaneDef::default()));
        }
    });
    ui.data_mut(|d| d.insert_temp(id, tab));
    match tab {
        Editor::Lfo(n) if n < mods.lfos.len() => lfo_editor(ui, view, n, actions),
        Editor::Env(n) if n < mods.envelopes.len() => env_editor(ui, view, n, actions),
        Editor::Lane(n) if n < mods.lanes.len() => lane_editor(ui, view, n, actions),
        _ => {
            ui.weak("Add an LFO, an envelope or a lane. A dropped chip adds them too.");
        }
    }
}

/// Show the grid menu of an editor and give the grid (the number of parts, 0 for none).
fn grid_menu(ui: &mut Ui, id: Id) -> u32 {
    let mut grid = ui.data(|d| d.get_temp::<u32>(id)).unwrap_or(8);
    ComboBox::from_id_salt(id)
        .width(64.0)
        .selected_text(if grid == 0 {
            "No snap".to_owned()
        } else {
            format!("Snap {grid}")
        })
        .show_ui(ui, |ui| {
            for choice in GRIDS {
                let name = if choice == 0 {
                    "No snap".to_owned()
                } else {
                    format!("Snap {choice}")
                };
                ui.selectable_value(&mut grid, choice, name);
            }
        })
        .response
        .hint("The snap grid of the editor: the points and the steps go to its lines");
    ui.data_mut(|d| d.insert_temp(id, grid));
    grid
}

/// Show a menu of the sync choices for `value` (quarter notes, 0 for free).
fn sync_menu(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    value: f32,
    mut pick: impl FnMut(f32),
) {
    let name = SYNCS
        .iter()
        .find(|(beats, _)| *beats == value)
        .map_or_else(|| format!("{value} beats"), |(_, name)| (*name).to_owned());
    ComboBox::from_id_salt(id)
        .width(64.0)
        .selected_text(name)
        .show_ui(ui, |ui| {
            for (beats, name) in SYNCS {
                if ui.selectable_label(beats == value, name).clicked() {
                    pick(beats);
                }
            }
        });
}

/// Paint the background of an editor: the frame, the middle line and the grid.
fn editor_frame(ui: &Ui, rect: Rect, grid: u32, bipolar: bool) {
    let visuals = ui.visuals();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let line = Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color);
    for n in 1..grid {
        let x = rect.left() + rect.width() * n as f32 / grid as f32;
        painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], line);
        let y = rect.top() + rect.height() * n as f32 / grid as f32;
        painter.line_segment(
            [pos2(rect.left(), y), pos2(rect.right(), y)],
            Stroke::new(1.0, line.color.gamma_multiply(0.5)),
        );
    }
    if bipolar {
        let y = rect.center().y;
        painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], line);
    }
}

/// Give the screen point of an LFO point (phase, value) in `rect`.
fn to_screen(rect: Rect, x: f32, y: f32) -> Pos2 {
    pos2(
        rect.left() + rect.width() * x,
        rect.center().y - rect.height() * 0.5 * y,
    )
}

/// Give the phase and the value of a screen point in `rect`, on the grid.
fn from_screen(rect: Rect, at: Pos2, grid: u32) -> (f32, f32) {
    let x = ((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
    let y = ((rect.center().y - at.y) / (rect.height() * 0.5)).clamp(-1.0, 1.0);
    // The values snap on a grid from -1 to 1: half the parts on each side.
    (snap(x, grid), snap((y + 1.0) / 2.0, grid) * 2.0 - 1.0)
}

/// Show the editor of kit LFO `n`: the drawn shape and the settings.
///
/// Drag a point to move it. A double-click adds a point. A right-click on a
/// point removes it. A vertical drag with Alt on a segment changes its
/// curve. Shift+click on a point switches a step.
fn lfo_editor(ui: &mut Ui, view: &KitView<'_>, n: usize, actions: &mut Vec<Action>) {
    let lfo = &view.mods().lfos[n];
    let id = Id::unique(("kit lfo editor", view.owner, n));
    let grid = ui
        .horizontal(|ui| {
            let grid = grid_menu(ui, id.with("grid"));
            for (name, points) in [
                ("Sine", LfoDef::sine()),
                ("Triangle", LfoDef::triangle()),
                ("Saw", LfoDef::saw()),
                ("Ramp", LfoDef::ramp_down()),
                ("Square", LfoDef::square()),
            ] {
                if ui.small_button(name).clicked() {
                    view.edit(actions, |m| m.lfos[n].points = points);
                }
            }
            grid
        })
        .inner;
    let (rect, response) = ui.allocate_exact_size(
        vec2(EDITOR_SIZE[0], EDITOR_SIZE[1]),
        Sense::click_and_drag(),
    );
    let response = response.hint(
        "Drag a point to move it. Double-click: a new point. Right-click on a point: remove it. \
         Shift+click: a step. Alt+drag on a line: its curve.",
    );
    editor_frame(ui, rect, grid, true);
    let shape = sounder_modkit::lfo::Shape::new(&lfo.points);
    let line: Vec<Pos2> = (0..=160)
        .map(|i| {
            let x = i as f32 / 160.0;
            to_screen(rect, x, shape.value_at(x.min(0.999_9)))
        })
        .collect();
    let color = source_color(Source::Lfo(0));
    let painter = ui.painter_at(rect);
    painter.add(Shape::line(line, Stroke::new(1.5, color)));
    let points = &lfo.points;
    let near = |at: Pos2| {
        points
            .iter()
            .position(|p| to_screen(rect, p.x, p.y).distance(at) <= HANDLE * 2.0)
    };
    let held_id = id.with("held");
    let mut held: Option<usize> = ui.data(|d| d.get_temp(held_id)).flatten();
    for (i, point) in points.iter().enumerate() {
        let center = to_screen(rect, point.x, point.y);
        let active = held == Some(i);
        painter.circle_filled(center, HANDLE, sounder_ui::graphs::handle_color(ui, active));
        if point.step {
            painter.rect_stroke(
                Rect::from_center_size(center, vec2(HANDLE * 2.5, HANDLE * 2.5)),
                0.0,
                Stroke::new(1.0, color),
                StrokeKind::Outside,
            );
        }
    }
    let pointer = response.interact_pointer_pos();
    let alt = ui.input(|i| i.modifiers.alt);
    if response.drag_started() {
        held = pointer.and_then(near);
    }
    if response.dragged()
        && let Some(at) = pointer
    {
        if let Some(i) = held {
            let (x, y) = from_screen(rect, at, grid);
            view.edit(actions, |m| {
                let point = &mut m.lfos[n].points[i];
                point.x = x;
                point.y = y;
            });
        } else if alt {
            // The curve of the segment that starts before the pointer.
            let phase = ((at.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            if let Some(i) = points
                .iter()
                .enumerate()
                .filter(|(_, p)| p.x <= phase)
                .max_by(|a, b| a.1.x.total_cmp(&b.1.x))
                .map(|(i, _)| i)
            {
                let curve = (points[i].curve - response.drag_delta().y / 60.0).clamp(-1.0, 1.0);
                view.edit(actions, |m| m.lfos[n].points[i].curve = curve);
            }
        }
    }
    if response.drag_stopped() {
        held = None;
        // The points stay in phase order after a move.
        if points.windows(2).any(|w| w[0].x > w[1].x) {
            view.edit(actions, |m| {
                m.lfos[n].points.sort_by(|a, b| a.x.total_cmp(&b.x));
            });
        }
    }
    ui.data_mut(|d| d.insert_temp(held_id, held));
    if let Some(at) = response.interact_pointer_pos().or(response.hover_pos()) {
        if response.double_clicked() && near(at).is_none() && points.len() < MAX_POINTS {
            let (x, y) = from_screen(rect, at, grid);
            view.edit(actions, |m| {
                let lfo = &mut m.lfos[n];
                lfo.points.push(Point::new(x, y));
                lfo.points.sort_by(|a, b| a.x.total_cmp(&b.x));
            });
        }
        if response.secondary_clicked()
            && let Some(i) = near(at)
            && points.len() > 1
        {
            view.edit(actions, |m| {
                m.lfos[n].points.remove(i);
            });
        }
        if response.clicked()
            && ui.input(|i| i.modifiers.shift)
            && let Some(i) = near(at)
        {
            view.edit(actions, |m| m.lfos[n].points[i].step ^= true);
        }
    }
    lfo_settings(ui, view, n, actions);
}

/// Show the settings of kit LFO `n`: the rate or the sync, the mode, the
/// start phase, the delay, the rise and the sustain phase.
fn lfo_settings(ui: &mut Ui, view: &KitView<'_>, n: usize, actions: &mut Vec<Action>) {
    let settings = view.mods().lfos[n].settings;
    ui.horizontal_wrapped(|ui| {
        ui.label("Sync");
        sync_menu(ui, ("kit lfo sync", view.owner, n), settings.sync, |sync| {
            view.edit(actions, |m| m.lfos[n].settings.sync = sync);
        });
        if settings.sync == 0.0 {
            let mut rate = settings.rate;
            if ui
                .add(
                    DragValue::new(&mut rate)
                        .range(0.01..=100.0)
                        .speed(0.02)
                        .suffix(" Hz"),
                )
                .changed()
            {
                view.edit(actions, |m| m.lfos[n].settings.rate = rate);
            }
        }
        let mode = settings.mode;
        ComboBox::from_id_salt(("kit lfo mode", view.owner, n))
            .width(84.0)
            .selected_text(mode_name(mode))
            .show_ui(ui, |ui| {
                for choice in [
                    LfoMode::Retrigger,
                    LfoMode::Free,
                    LfoMode::OneShot,
                    LfoMode::Envelope,
                ] {
                    if ui
                        .selectable_label(mode == choice, mode_name(choice))
                        .clicked()
                    {
                        view.edit(actions, |m| m.lfos[n].settings.mode = choice);
                    }
                }
            });
        let fields: [(&str, f32, f32, &str); 4] = [
            ("Phase", settings.phase, 1.0, ""),
            ("Delay", settings.delay, 30.0, " s"),
            ("Rise", settings.rise, 30.0, " s"),
            ("Sustain", settings.sustain, 1.0, ""),
        ];
        for (field, (name, value, max, suffix)) in fields.into_iter().enumerate() {
            ui.label(name);
            let mut value = value;
            if ui
                .add(
                    DragValue::new(&mut value)
                        .range(0.0..=max)
                        .speed(0.005)
                        .suffix(suffix),
                )
                .changed()
            {
                view.edit(actions, |m| {
                    let s = &mut m.lfos[n].settings;
                    *[&mut s.phase, &mut s.delay, &mut s.rise, &mut s.sustain][field] = value;
                });
            }
        }
    });
}

/// Give the name of an LFO mode.
fn mode_name(mode: LfoMode) -> &'static str {
    match mode {
        LfoMode::Retrigger => "Retrigger",
        LfoMode::Free => "Free",
        LfoMode::OneShot => "One shot",
        LfoMode::Envelope => "Envelope",
    }
}

/// Give the level of a DAHDSR envelope at `t` seconds, with the note
/// released at `hold` seconds.
fn env_level(env: &EnvDef, t: f32, hold: f32) -> f32 {
    let held = |t: f32| {
        let mut t = t - env.delay;
        if t < 0.0 {
            return 0.0;
        }
        if t < env.attack {
            return bend(t / env.attack, env.attack_curve);
        }
        t -= env.attack + env.hold;
        if t < 0.0 {
            return 1.0;
        }
        if t < env.decay {
            return 1.0 - (1.0 - env.sustain) * bend(t / env.decay, env.decay_curve);
        }
        env.sustain
    };
    if t < hold {
        return held(t);
    }
    let from = held(hold);
    let t = t - hold;
    if t >= env.release {
        return 0.0;
    }
    from * (1.0 - bend(t / env.release.max(1e-6), env.release_curve))
}

/// Show the editor of kit envelope `n`: the shape and the settings.
fn env_editor(ui: &mut Ui, view: &KitView<'_>, n: usize, actions: &mut Vec<Action>) {
    let env = view.mods().envelopes[n];
    let (rect, response) =
        ui.allocate_exact_size(vec2(EDITOR_SIZE[0], EDITOR_SIZE[1]), Sense::hover());
    response.hint(
        "The envelope: delay, attack, hold, decay, sustain and release. The note ends at the line.",
    );
    editor_frame(ui, rect, 0, false);
    // The picture shows the segments and a held part as long as the attack and the decay.
    let hold = env.delay + env.attack + env.hold + env.decay;
    let sustain = (0.25 * hold).max(0.05);
    let total = (hold + sustain + env.release).max(1e-3);
    let line: Vec<Pos2> = (0..=160)
        .map(|i| {
            let t = total * i as f32 / 160.0;
            let level = env_level(&env, t, hold + sustain);
            pos2(
                rect.left() + rect.width() * t / total,
                rect.bottom() - 2.0 - (rect.height() - 4.0) * level,
            )
        })
        .collect();
    let painter = ui.painter_at(rect);
    painter.add(Shape::line(
        line,
        Stroke::new(1.5, source_color(Source::Env(0))),
    ));
    let x = rect.left() + rect.width() * (hold + sustain) / total;
    painter.line_segment(
        [pos2(x, rect.top()), pos2(x, rect.bottom())],
        Stroke::new(1.0, ui.visuals().weak_text_color()),
    );
    ui.horizontal_wrapped(|ui| {
        let fields: [(&str, f32, f32, &str); 9] = [
            ("Delay", env.delay, 30.0, " s"),
            ("Attack", env.attack, 30.0, " s"),
            ("Hold", env.hold, 30.0, " s"),
            ("Decay", env.decay, 30.0, " s"),
            ("Sustain", env.sustain, 1.0, ""),
            ("Release", env.release, 30.0, " s"),
            ("A curve", env.attack_curve, 1.0, ""),
            ("D curve", env.decay_curve, 1.0, ""),
            ("R curve", env.release_curve, 1.0, ""),
        ];
        for (field, (name, value, max, suffix)) in fields.into_iter().enumerate() {
            ui.label(name);
            let min = if field >= 6 { -1.0 } else { 0.0 };
            let mut value = value;
            if ui
                .add(
                    DragValue::new(&mut value)
                        .range(min..=max)
                        .speed(0.005)
                        .suffix(suffix),
                )
                .changed()
            {
                view.edit(actions, |m| {
                    let e = &mut m.envelopes[n];
                    *[
                        &mut e.delay,
                        &mut e.attack,
                        &mut e.hold,
                        &mut e.decay,
                        &mut e.sustain,
                        &mut e.release,
                        &mut e.attack_curve,
                        &mut e.decay_curve,
                        &mut e.release_curve,
                    ][field] = value;
                });
            }
        }
    });
}

/// Show the editor of lane `n`: the steps as bars and the settings.
///
/// A click or a drag sets the values of the steps under the pointer. A
/// right-click on a step switches its glide.
fn lane_editor(ui: &mut Ui, view: &KitView<'_>, n: usize, actions: &mut Vec<Action>) {
    let lane = &view.mods().lanes[n];
    let id = Id::unique(("kit lane editor", view.owner, n));
    let length = usize::from(lane.settings.length).max(1);
    let mut grid = 0;
    ui.horizontal(|ui| {
        grid = grid_menu(ui, id.with("grid"));
        ui.label("Steps");
        let mut steps = length;
        if ui
            .add(DragValue::new(&mut steps).range(1..=MAX_STEPS))
            .changed()
        {
            view.edit(actions, |m| {
                let lane = &mut m.lanes[n];
                lane.settings.length = steps as u8;
                if lane.steps.len() < steps {
                    lane.steps.resize(steps, Default::default());
                }
            });
        }
        ui.label("Step");
        sync_menu(
            ui,
            ("kit lane sync", view.owner, n),
            lane.settings.sync,
            |sync| {
                view.edit(actions, |m| m.lanes[n].settings.sync = sync);
            },
        );
        if lane.settings.sync == 0.0 {
            let mut rate = lane.settings.rate;
            if ui
                .add(
                    DragValue::new(&mut rate)
                        .range(0.01..=100.0)
                        .speed(0.05)
                        .suffix(" /s"),
                )
                .changed()
            {
                view.edit(actions, |m| m.lanes[n].settings.rate = rate);
            }
        }
        let mut retrigger = lane.settings.retrigger;
        if ui
            .checkbox(&mut retrigger, "Retrigger")
            .hint("Each note starts the lane at step 1. Off: the lane follows the song.")
            .changed()
        {
            view.edit(actions, |m| m.lanes[n].settings.retrigger = retrigger);
        }
    });
    let (rect, response) = ui.allocate_exact_size(
        vec2(EDITOR_SIZE[0], EDITOR_SIZE[1]),
        Sense::click_and_drag(),
    );
    let response = response
        .hint("Click or drag to set the steps. Right-click on a step: a glide to the next step.");
    editor_frame(ui, rect, grid, true);
    let width = rect.width() / length as f32;
    let painter = ui.painter_at(rect);
    let color = source_color(Source::Lane(0));
    for (i, step) in lane.steps.iter().take(length).enumerate() {
        let left = rect.left() + width * i as f32;
        let middle = rect.center().y;
        let top = middle - rect.height() * 0.5 * step.value;
        let bar = Rect::from_x_y_ranges(
            left + 1.0..=left + width - 1.0,
            top.min(middle)..=top.max(middle),
        );
        painter.rect_filled(bar, 1.0, color.gamma_multiply(0.7));
        if step.glide {
            let next = lane.steps.get((i + 1) % length).map_or(0.0, |s| s.value);
            painter.line_segment(
                [
                    pos2(left + width * 0.5, top),
                    pos2(left + width * 1.5, middle - rect.height() * 0.5 * next),
                ],
                Stroke::new(1.5, color),
            );
        }
    }
    if let Some(at) = response.interact_pointer_pos() {
        let i = (((at.x - rect.left()) / width) as usize).min(length - 1);
        if response.secondary_clicked() {
            view.edit(actions, |m| {
                let lane = &mut m.lanes[n];
                if lane.steps.len() <= i {
                    lane.steps.resize(i + 1, Default::default());
                }
                lane.steps[i].glide ^= true;
            });
        } else if response.dragged() || response.clicked() {
            let (_, value) = from_screen(rect, at, grid);
            view.edit(actions, |m| {
                let lane = &mut m.lanes[n];
                if lane.steps.len() <= i {
                    lane.steps.resize(i + 1, Default::default());
                }
                lane.steps[i].value = value;
            });
        }
    }
}

/// Show the Mod kit section of a plugin panel: the chips, the route list and
/// the modulator editors, in a section that the user can close.
pub fn section(ui: &mut Ui, view: &KitView<'_>, actions: &mut Vec<Action>) {
    let routes = view.mods().routes.len();
    egui::CollapsingHeader::new(format!("Mod kit · {routes} routes"))
        .id_salt(("kit section", view.owner))
        .default_open(routes > 0)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Drag to a knob:").small().weak());
                chips(ui, view, true);
            });
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| route_list(ui, view, actions));
                ui.separator();
                ui.vertical(|ui| modulators(ui, view, actions));
            });
        });
}
