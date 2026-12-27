//! The editor of a Sounder Patch in the device panel: the panel (the face
//! of the device, see [`super::patch_panel`]) and the graph of modules.
//!
//! The graph shows each module as a box with its input ports on the left
//! edge and its output ports on the right edge. A drag from an output port
//! to an input port makes a cable. A drag from an input port takes its last
//! cable off (a drop on another input connects it there). The color
//! of a cable is its rate (orange: audio, blue: control), the line is solid
//! for a signal of each voice and dashed for one signal for all voices. A
//! cable or a module with a compile error is red, and the hover text tells
//! the error.
//!
//! A drag on a box moves the selected boxes, a drag on the empty graph and
//! the mouse wheel move the view, a drag with Shift selects the boxes in a
//! rectangle. The wheel with Ctrl zooms (see [`zoom`]). Delete
//! removes the selection, Ctrl+C, Ctrl+X, Ctrl+V and Ctrl+D copy, cut,
//! paste and duplicate modules (also into another patch), Ctrl+A selects
//! all. A double-click on a sub-patch opens it, "↑" goes back up. The side
//! panel shows the parameters of the selected module as knobs, the code of
//! a Core module with its errors, or the settings of the patch.
//!
//! Each edit makes a new patch and gives it to the controller in one
//! [`Action::SetPatch`]: one undo step. A knob drag gives its value at most
//! each [`DRAG_COMMIT`] and at the release, with one merge key: one step.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    self, Align2, Color32, ComboBox, FontId, Id, Key, Modifiers, Pos2, Rect, RichText, Sense,
    Shape, Stroke, TextEdit, Ui, Vec2, pos2, vec2,
};
use sounder_dsp::param::ParamInfo;
use sounder_patch::compile::{Analysis, CablePath};
use sounder_patch::library::{Category, OutRate, Rate};
use sounder_patch::model::{BOX_TITLE, BOX_WIDTH, Graph, PORT_ROW};
use sounder_patch::{ModuleId, ModuleKind, Patch, PatchKind, Voicing};
use sounder_ui::knob::{self, KnobText};

use super::actions::Action;
use super::tabs::ViewTab;
use crate::controller::{Controller, PatchOwner};
use crate::gui::info::Hint;
use crate::settings::PatchTab;
use keys::Keys;
pub use keys::hold as hold_keys;
use zoom::Camera;
pub use zoom::{Request as ZoomRequest, ask as ask_zoom};

mod keys;
mod zoom;

/// The name of the graph for the screen readers and the window tests.
pub const GRAPH_LABEL: &str = "Patch graph";

/// The width of the side panel of the graph in points.
const SIDE_WIDTH: f32 = 220.0;

/// The smallest height of the graph in points.
const MIN_HEIGHT: f32 = 180.0;

/// The distance in points from a port that grabs it.
const PORT_GRAB: f32 = 7.0;

/// The distance in points from a cable that grabs it.
const CABLE_GRAB: f32 = 5.0;

/// The points of a drawn cable curve.
const CURVE_POINTS: usize = 16;

/// The longest time between two patch changes of a knob drag.
const DRAG_COMMIT: Duration = Duration::from_millis(120);

/// The color of an audio cable.
pub const AUDIO_COLOR: Color32 = Color32::from_rgb(236, 150, 64);

/// The color of a control cable.
pub const CONTROL_COLOR: Color32 = Color32::from_rgb(92, 160, 236);

/// The color of a cable or a module with an error.
const ERROR_COLOR: Color32 = Color32::from_rgb(230, 70, 70);

/// The view of a patch in the device panel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    /// The panel: the face of the device.
    #[default]
    Panel,
    /// The panel with its grid, to place the controls.
    EditPanel,
    /// The graph of modules.
    Graph,
}

/// A drag on the graph.
#[derive(Debug, Clone, PartialEq)]
enum Drag {
    /// A new cable from an output port: the module and the port.
    Cable(ModuleId, u8),
    /// The selected modules move by the drag, in graph points.
    Move(Vec2),
    /// A selection rectangle from a point of the graph.
    Select(Pos2),
    /// The view moves with the pointer.
    View,
}

/// A thing under the pointer in the graph.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Hit {
    Output(ModuleId, u8),
    Input(ModuleId, u8),
    Module(ModuleId),
    Cable(usize),
}

/// The state of the editor of one patch, in the memory of the window.
#[derive(Debug, Clone, Default)]
struct State {
    view: View,
    /// The sub-patch modules from the top graph to the open graph.
    path: Vec<ModuleId>,
    selected: Vec<ModuleId>,
    /// The index of the selected cable of the open graph.
    cable: Option<usize>,
    /// The place and the zoom of the view.
    camera: Camera,
    /// The zoom button that the user clicked in this frame.
    zoom: Option<ZoomRequest>,
    drag: Option<Drag>,
    /// The place of the right-click menu in the graph, and its target.
    menu: Option<(Pos2, Option<Hit>)>,
    /// The search text of the module menu.
    search: String,
    /// The text of the code editor and the module it belongs to.
    code: Option<(String, String)>,
    /// The parameter of a knob drag (module path, index), its value, and
    /// the time of the last change it gave.
    knob: Option<(String, usize, f32, f64)>,
}

/// Give the ID of the editor state of `owner`.
fn state_id(owner: PatchOwner) -> Id {
    Id::unique(("patch editor", owner_key(owner)))
}

/// Give a number for `owner` for the IDs and the merge keys.
fn owner_key(owner: PatchOwner) -> (u8, u32) {
    match owner {
        PatchOwner::Track(track) => (0, track.0),
        PatchOwner::Device(id) => (1, id.0),
    }
}

/// Show `view` for the patch of `owner`.
pub fn set_view(ctx: &egui::Context, owner: PatchOwner, view: View) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<State>(state_id(owner)).view = view);
}

/// The ports of one module of the open graph.
#[derive(Debug, Clone)]
struct Ports {
    inputs: Vec<(String, Rate)>,
    outputs: Vec<(String, OutRate)>,
}

/// What the editor knows of a patch. It changes only when the patch or the
/// open graph changes, so the frames reuse it.
struct Cache {
    patch: Patch,
    path: Vec<ModuleId>,
    analysis: Analysis,
    /// The ports of each module of the open graph.
    ports: HashMap<ModuleId, Ports>,
    /// The problems of each module of the open graph.
    problems: HashMap<ModuleId, Vec<String>>,
    /// The cables of the open graph with an error, by index.
    bad_cables: HashMap<usize, String>,
}

impl Cache {
    fn new(patch: &Patch, path: &[ModuleId]) -> Self {
        let analysis = sounder_patch::analyze(patch);
        let graph = patch.graph.graph_at(path).cloned().unwrap_or_default();
        let prefix = path_prefix(path);
        let ports = graph
            .modules
            .iter()
            .map(|m| {
                let ports = Ports {
                    inputs: m.inputs().into_iter().map(|p| (p.name, p.rate)).collect(),
                    outputs: m.outputs().into_iter().map(|p| (p.name, p.rate)).collect(),
                };
                (m.id, ports)
            })
            .collect();
        let mut problems: HashMap<ModuleId, Vec<String>> = HashMap::new();
        let mut bad_cables = HashMap::new();
        for problem in &analysis.problems {
            if let Some(id) = problem.module.as_deref().and_then(|p| local_id(p, &prefix)) {
                problems.entry(id).or_default().push(problem.text.clone());
            }
            if let Some(index) = problem
                .cable
                .as_ref()
                .and_then(|c| cable_index(&graph, c, &prefix))
            {
                bad_cables.insert(index, problem.text.clone());
            }
        }
        Self {
            patch: patch.clone(),
            path: path.to_vec(),
            analysis,
            ports,
            problems,
            bad_cables,
        }
    }

    /// Give the rate and the voicing (`true` for each voice) of output
    /// `output` of module `id` of the open graph. A sub-patch output has the
    /// signal of its output module inside.
    fn signal(&self, graph: &Graph, id: ModuleId, output: u8) -> Option<(Rate, bool)> {
        let prefix = path_prefix(&self.path);
        let module = graph.module(id)?;
        let (path, port) = match &module.sub {
            Some(sub) => {
                let inner = sub.modules.iter().find(|m| {
                    m.kind == ModuleKind::SubOut && m.sub_port() == usize::from(output)
                })?;
                (format!("{prefix}{id}/{}", inner.id), 0)
            }
            None => (format!("{prefix}{id}"), usize::from(output)),
        };
        let signals = self.analysis.signals.get(&path)?;
        Some((*signals.rates.get(port)?, signals.poly))
    }
}

/// Give the path prefix of the modules of the graph at `path`: `""` or `"5/"`.
fn path_prefix(path: &[ModuleId]) -> String {
    path.iter().map(|id| format!("{id}/")).collect()
}

/// Give the ID in the open graph of the module path `path`, or of the
/// sub-patch module in the open graph that holds it.
fn local_id(path: &str, prefix: &str) -> Option<ModuleId> {
    let rest = path.strip_prefix(prefix)?;
    let first = rest.split('/').next()?;
    first.parse().ok().map(ModuleId)
}

/// Give the index of the cable of `graph` with the paths of `cable`.
fn cable_index(graph: &Graph, cable: &CablePath, prefix: &str) -> Option<usize> {
    let from = cable
        .from
        .strip_prefix(prefix)?
        .parse()
        .ok()
        .map(ModuleId)?;
    let to = cable.to.strip_prefix(prefix)?.parse().ok().map(ModuleId)?;
    graph.cables.iter().position(|c| {
        c.from == from && c.to == to && c.output == cable.output && c.input == cable.input
    })
}

/// Give the cache of the patch of `owner` at `path`: the one of the last
/// frame if nothing changed.
fn cache(ui: &Ui, owner: PatchOwner, patch: &Patch, path: &[ModuleId]) -> Arc<Cache> {
    let id = state_id(owner).with("cache");
    if let Some(cache) = ui.data(|d| d.get_temp::<Arc<Cache>>(id))
        && cache.path == path
        && cache.patch == *patch
    {
        return cache;
    }
    let cache = Arc::new(Cache::new(patch, path));
    ui.data_mut(|d| d.insert_temp(id, Arc::clone(&cache)));
    cache
}

/// The ID of the clipboard of modules, the same for all patches.
fn clipboard_id() -> Id {
    Id::unique("patch module clipboard")
}

/// The pass number of the last frame with the pointer on a graph, so the
/// device panel leaves the keys to the graph.
fn hover_id() -> Id {
    Id::unique("patch graph hovered")
}

/// Tell if the pointer was on a patch graph in the last frame: then the keys
/// (Delete, Ctrl+C, Ctrl+V) belong to the graph, not to the device panel.
pub fn has_keys(ctx: &egui::Context) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(hover_id()))
        .is_some_and(|last| last + 1 >= pass)
}

/// Give a copy of the patch of `owner` with `edit` on the graph at `path`,
/// as an action of one undo step `label`, or `None` if the graph is gone.
fn edit_graph(
    patch: &Patch,
    owner: PatchOwner,
    path: &[ModuleId],
    label: &str,
    edit: impl FnOnce(&mut Graph),
) -> Option<Action> {
    let mut patch = patch.clone();
    edit(patch.graph.graph_at_mut(path)?);
    Some(Action::SetPatch(
        owner,
        Box::new(patch),
        label.to_owned(),
        None,
    ))
}

/// Show the editor of the patch of `owner`: the view buttons, then the
/// panel or the graph. `panel` shows the panel (the knobs of the device).
/// `in_tab` tells if the editor is the content of a patch tab.
fn show(
    ui: &mut Ui,
    controller: &Controller,
    owner: PatchOwner,
    panel: impl FnOnce(&mut Ui, &Patch, bool, &mut Vec<Action>),
    in_tab: bool,
    actions: &mut Vec<Action>,
) {
    let fallback;
    let patch = match controller.patch_ref(owner) {
        Some(patch) => patch,
        None => {
            fallback = controller
                .patch(owner)
                .unwrap_or_else(|_| Patch::new(PatchKind::Instrument, "Init"));
            &fallback
        }
    };
    let id = state_id(owner);
    let mut state: State = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    // A sub-patch that an undo removed closes.
    while patch.graph.graph_at(&state.path).is_none() {
        state.path.pop();
    }
    let cache = cache(ui, owner, patch, &state.path);
    ui.horizontal(|ui| {
        for (view, text, hint) in [
            (View::Panel, "Panel", "The panel: the face of the device"),
            (
                View::EditPanel,
                "Edit panel",
                "Place knobs, sliders, buttons and displays on the panel",
            ),
            (View::Graph, "Graph", "The modules and the cables of the patch"),
        ] {
            // The tabs of the shared synth window style (see `synth_ui::tabs`).
            if ui
                .selectable_label(state.view == view, RichText::new(text).strong())
                .hint(hint)
                .clicked()
            {
                state.view = view;
            }
        }
        ui.separator();
        status(ui, &cache);
        if ui
            .small_button("Save patch…")
            .hint("Save the patch with its knobs as a preset with a name and tags: it shows in the browser under Patches")
            .clicked()
        {
            actions.push(Action::OpenSavePreset(controller.patch_preset_owner(owner)));
        }
        if !in_tab {
            if ui
                .small_button("Open as a tab")
                .hint("Show this patch as a tab of the view tab bar: the editor gets the room of the window")
                .clicked()
            {
                actions.push(Action::OpenTab(ViewTab::Patch(patch_tab(owner))));
            }
            super::patch_window::button(ui, patch_tab(owner));
        }
    });
    match state.view {
        View::Panel => panel(ui, patch, false, actions),
        View::EditPanel => panel(ui, patch, true, actions),
        View::Graph => {
            path_bar(ui, patch, &mut state);
            ui.horizontal_top(|ui| {
                // The graph fits the visible part of the device panel: its
                // own view moves with the wheel, not the panel.
                let visible = ui.clip_rect().intersect(ui.available_rect_before_wrap());
                let width = (visible.width() - SIDE_WIDTH - 8.0).max(240.0);
                let height = (visible.height() - 6.0).max(MIN_HEIGHT);
                graph(
                    ui,
                    owner,
                    patch,
                    &cache,
                    &mut state,
                    vec2(width, height),
                    actions,
                );
                ui.vertical(|ui| {
                    ui.set_width(SIDE_WIDTH);
                    egui::ScrollArea::vertical()
                        .id_salt(id.with("side"))
                        .max_height(height)
                        .show(ui, |ui| side(ui, owner, patch, &cache, &mut state, actions));
                });
            });
        }
    }
    ui.data_mut(|d| d.insert_temp(id, state));
}

/// Show a Sounder Patch device: the editor with the panel of the knobs of
/// `values` (the device parameters) and their `target`. An instrument with
/// granular modules shows its samples first. `in_tab` tells if the editor
/// is the content of a patch tab.
pub fn device<L, A>(
    ui: &mut Ui,
    controller: &Controller,
    owner: PatchOwner,
    values: &[f32],
    target: &super::params::ParamTarget<L, A>,
    in_tab: bool,
    actions: &mut Vec<Action>,
) where
    L: Fn(usize) -> Option<crate::controller::LearnTarget>,
    A: Fn(usize, f32) -> Action,
{
    if let Some(patch) = controller.patch_ref(owner) {
        super::patch_samples::show(ui, controller, owner, patch, actions);
    }
    show(
        ui,
        controller,
        owner,
        |ui, patch, edit, actions| {
            super::patch_panel::show(ui, controller, owner, patch, edit, values, target, actions);
        },
        in_tab,
        actions,
    );
}

/// Give the instrument, the device or the rack chain of a patch tab.
pub fn tab_owner(controller: &Controller, tab: PatchTab) -> sounder_plugin::Owner {
    controller.patch_preset_owner(match tab {
        PatchTab::Track(track) => PatchOwner::Track(track),
        PatchTab::Device(id) => PatchOwner::Device(id),
    })
}

/// Give the patch tab of `owner`.
fn patch_tab(owner: PatchOwner) -> PatchTab {
    match owner {
        PatchOwner::Track(track) => PatchTab::Track(track),
        PatchOwner::Device(id) => PatchTab::Device(id),
    }
}

/// Give the name of a patch tab: "<track> patch", "<track> <chain> patch" or
/// "<track> effect patch".
pub fn tab_label(controller: &Controller, tab: PatchTab) -> String {
    let project = controller.project();
    match tab {
        PatchTab::Track(track) => {
            let name = project.track(track).map_or("?", |t| t.name.as_str());
            format!("◇ {name} patch")
        }
        PatchTab::Device(id) => {
            let channel = project
                .device_channel(id)
                .map(|c| project.channel_label(c))
                .unwrap_or_default();
            match controller.chain_patch_chain(id) {
                Some(chain) => format!("◇ {channel} {chain} patch"),
                None => format!("◇ {channel} effect patch"),
            }
        }
    }
}

/// Show the content of a patch tab: the editor of the patch with the room of the tab.
pub fn tab_content(ui: &mut Ui, controller: &Controller, tab: PatchTab, actions: &mut Vec<Action>) {
    ui.label(RichText::new(tab_label(controller, tab)).strong());
    content(ui, controller, tab, actions);
}

/// Show the editor of the patch of `tab` with all the room of `ui`.
pub fn content(ui: &mut Ui, controller: &Controller, tab: PatchTab, actions: &mut Vec<Action>) {
    let Some(owner) = controller.patch_owner(tab_owner(controller, tab)) else {
        return;
    };
    let project = controller.project();
    let values: &[f32] = match owner {
        PatchOwner::Track(track) => project
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .map_or(&[], |i| i.params.as_slice()),
        PatchOwner::Device(id) => controller.device_param_values(id).unwrap_or_default(),
    };
    let target = super::params::ParamTarget {
        learn: |index| {
            Some(match owner {
                PatchOwner::Track(track) => {
                    crate::controller::LearnTarget::Instrument(track, index)
                }
                PatchOwner::Device(id) => crate::controller::LearnTarget::Device(id, index),
            })
        },
        action: |index, value| match owner {
            PatchOwner::Track(track) => Action::InstrumentParam(track, index, value),
            PatchOwner::Device(id) => Action::DeviceParam(id, index, value),
        },
        favorites_of: None,
        favorites: Vec::new(),
        mapping: match owner {
            PatchOwner::Track(_) => None,
            PatchOwner::Device(id) => super::chain_patch::mapping(controller, id),
        },
    };
    device(ui, controller, owner, values, &target, true, actions);
}

/// Show if the patch compiles, or the number of errors with the list as the hover text.
fn status(ui: &mut Ui, cache: &Cache) {
    let problems = &cache.analysis.problems;
    if problems.is_empty() {
        ui.label(RichText::new("✔ Plays").small().weak())
            .hint("The patch compiles: it plays");
    } else {
        let text = format!("⚠ {} errors", problems.len());
        ui.label(RichText::new(text).small().color(ERROR_COLOR))
            .hint_with(|| {
                let lines: Vec<&str> = problems.iter().map(|p| p.text.as_str()).collect();
                format!(
                    "The patch is silent until these errors go:\n{}",
                    lines.join("\n")
                )
            });
    }
}

/// Show the zoom buttons and the path of the open graph: "Patch" and the open sub-patches, a
/// click goes back to that level.
fn path_bar(ui: &mut Ui, patch: &Patch, state: &mut State) {
    ui.horizontal(|ui| {
        // First in the row: the path of the open sub-patch does not move them.
        state.zoom = zoom::buttons(ui, state.camera);
        ui.separator();
        if ui
            .add_enabled(!state.path.is_empty(), egui::Button::new("↑").small())
            .hint("Go up to the graph around this sub-patch")
            .clicked()
        {
            leave(state, state.path.len() - 1);
        }
        let mut target = None;
        if ui.small_button("Patch").hint("The top graph").clicked() {
            target = Some(0);
        }
        let mut graph = &patch.graph;
        for (depth, id) in state.path.iter().enumerate() {
            let Some(module) = graph.module(*id) else {
                break;
            };
            ui.label("›");
            if ui
                .small_button(module.title())
                .hint("Go to this sub-patch")
                .clicked()
            {
                target = Some(depth + 1);
            }
            match module.sub.as_deref() {
                Some(sub) => graph = sub,
                None => break,
            }
        }
        if let Some(depth) = target {
            leave(state, depth);
        }
    });
}

/// Show the graph at `depth` of the path: the selection and the view start again.
fn leave(state: &mut State, depth: usize) {
    state.path.truncate(depth);
    state.selected.clear();
    state.cable = None;
    state.camera.pan = Vec2::ZERO;
}

/// The places of the modules of the open graph on the screen.
struct Layout<'a> {
    /// The top left of the view on the screen.
    corner: Pos2,
    camera: Camera,
    graph: &'a Graph,
    cache: &'a Cache,
    /// The move of the selected modules in graph points while a drag moves them.
    moved: Vec2,
    selected: &'a [ModuleId],
}

impl Layout<'_> {
    /// Give the box of module `id` on the screen.
    fn rect(&self, id: ModuleId) -> Option<Rect> {
        let module = self.graph.module(id)?;
        let ports = self.cache.ports.get(&id)?;
        let rows = ports.inputs.len().max(ports.outputs.len()).max(1);
        let mut min = pos2(module.position.0, module.position.1);
        if self.selected.contains(&id) {
            min += self.moved;
        }
        Some(Rect::from_min_size(
            self.camera.to_screen(self.corner, min),
            vec2(BOX_WIDTH, BOX_TITLE + PORT_ROW * rows as f32 + 4.0) * self.camera.zoom(),
        ))
    }

    /// Give the graph place under the screen place `pos`.
    fn to_graph(&self, pos: Pos2) -> Pos2 {
        self.camera.to_graph(self.corner, pos)
    }

    /// Give the area of the modules `ids` in graph points, or `None` without modules.
    fn area(&self, ids: impl Iterator<Item = ModuleId>) -> Option<Rect> {
        ids.filter_map(|id| self.rect(id))
            .reduce(|a, b| a.union(b))
            .map(|r| Rect::from_min_max(self.to_graph(r.min), self.to_graph(r.max)))
    }

    /// Give the height of port row `port` of the box `rect`.
    fn port_y(&self, rect: Rect, port: u8) -> f32 {
        rect.top() + (BOX_TITLE + PORT_ROW * (f32::from(port) + 0.5)) * self.camera.zoom()
    }

    /// Give the place of input port `port` of `id`.
    fn input(&self, id: ModuleId, port: u8) -> Option<Pos2> {
        let rect = self.rect(id)?;
        Some(pos2(rect.left(), self.port_y(rect, port)))
    }

    /// Give the place of output port `port` of `id`.
    fn output(&self, id: ModuleId, port: u8) -> Option<Pos2> {
        let rect = self.rect(id)?;
        Some(pos2(rect.right(), self.port_y(rect, port)))
    }

    /// Give the points of the curve of cable `index`.
    fn cable(&self, index: usize) -> Option<Vec<Pos2>> {
        let cable = self.graph.cables.get(index)?;
        let from = self.output(cable.from, cable.output)?;
        let to = self.input(cable.to, cable.input)?;
        Some(curve(from, to, self.camera.zoom()))
    }

    /// Give the port of module `id` at `pos`: the nearest one. The ports of a
    /// small graph are close together.
    fn port_hit(&self, id: ModuleId, pos: Pos2) -> Option<Hit> {
        let ports = self.cache.ports.get(&id)?;
        let outputs = (0..ports.outputs.len() as u8)
            .filter_map(|port| Some((self.output(id, port)?, Hit::Output(id, port))));
        let inputs = (0..ports.inputs.len() as u8)
            .filter_map(|port| Some((self.input(id, port)?, Hit::Input(id, port))));
        outputs
            .chain(inputs)
            .map(|(at, hit)| (at.distance(pos), hit))
            .filter(|(distance, _)| *distance <= self.port_grab())
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, hit)| hit)
    }

    /// Give the distance in points from a port that grabs it: it leaves room
    /// for the box in a small graph.
    fn port_grab(&self) -> f32 {
        (PORT_GRAB * self.camera.zoom()).clamp(3.0, 10.0)
    }

    /// Give the thing at `pos`: a port first, then a box, then a cable.
    fn hit(&self, pos: Pos2) -> Option<Hit> {
        for module in self.graph.modules.iter().rev() {
            let Some(rect) = self.rect(module.id) else {
                continue;
            };
            if !rect.expand(self.port_grab()).contains(pos) {
                continue;
            }
            if let Some(hit) = self.port_hit(module.id, pos) {
                return Some(hit);
            }
            if rect.contains(pos) {
                return Some(Hit::Module(module.id));
            }
        }
        (0..self.graph.cables.len()).find_map(|index| {
            let points = self.cable(index)?;
            let near = points
                .windows(2)
                .any(|w| distance_to_segment(pos, w[0], w[1]) <= CABLE_GRAB);
            near.then_some(Hit::Cable(index))
        })
    }
}

/// Give the points of a cable curve from an output to an input: a cubic
/// Bezier curve that leaves to the right and comes in from the left. It has the
/// same form at each `zoom`.
fn curve(from: Pos2, to: Pos2, zoom: f32) -> Vec<Pos2> {
    let reach = ((to.x - from.x).abs() * 0.5).clamp(30.0 * zoom, 160.0 * zoom);
    let p = [from, from + vec2(reach, 0.0), to - vec2(reach, 0.0), to];
    (0..=CURVE_POINTS)
        .map(|n| {
            let t = n as f32 / CURVE_POINTS as f32;
            let u = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            let x = p.iter().zip(w).map(|(p, w)| p.x * w).sum();
            let y = p.iter().zip(w).map(|(p, w)| p.y * w).sum();
            pos2(x, y)
        })
        .collect()
}

/// Give the distance from `pos` to the segment from `a` to `b`.
fn distance_to_segment(pos: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let length = ab.length_sq();
    if length <= f32::EPSILON {
        return pos.distance(a);
    }
    let t = ((pos - a).dot(ab) / length).clamp(0.0, 1.0);
    pos.distance(a + ab * t)
}

/// Give the stroke of a signal: the color of its rate, wider for each voice.
fn signal_stroke(signal: Option<(Rate, bool)>) -> (Stroke, bool) {
    match signal {
        Some((rate, poly)) => {
            let color = match rate {
                Rate::Audio => AUDIO_COLOR,
                Rate::Control => CONTROL_COLOR,
            };
            (Stroke::new(if poly { 2.4 } else { 1.6 }, color), poly)
        }
        None => (Stroke::new(1.4, Color32::GRAY), true),
    }
}

/// Give the text of a signal for people.
fn signal_text(signal: Option<(Rate, bool)>) -> &'static str {
    match signal {
        Some((Rate::Audio, true)) => "audio, each voice",
        Some((Rate::Audio, false)) => "audio, one for all voices",
        Some((Rate::Control, true)) => "control, each voice",
        Some((Rate::Control, false)) => "control, one for all voices",
        None => "no signal (an error)",
    }
}

/// Paint a cable or a line of `points`: solid for each voice, dashed for all voices.
fn paint_line(painter: &egui::Painter, points: Vec<Pos2>, stroke: Stroke, solid: bool) {
    if solid {
        painter.add(Shape::line(points, stroke));
    } else {
        painter.extend(Shape::dashed_line(&points, stroke, 6.0, 3.0));
    }
}

/// Show the graph of the open level in a canvas of `size`.
fn graph(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    cache: &Cache,
    state: &mut State,
    size: Vec2,
    actions: &mut Vec<Action>,
) {
    let Some(graph) = patch.graph.graph_at(&state.path) else {
        return;
    };
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let enabled = ui.is_enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, enabled, GRAPH_LABEL));
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals().clone();
    painter.rect_filled(rect, 3.0, visuals.extreme_bg_color);
    let pointer = ui.input(|i| i.pointer.hover_pos());
    // A window over the graph takes the wheel and the keys.
    let hovered = ui.rect_contains_pointer(rect);
    let mut request = state.zoom.take();
    if hovered {
        let pass = ui.ctx().cumulative_pass_nr();
        ui.data_mut(|d| d.insert_temp(hover_id(), pass));
        request = zoom::take_input(ui, rect, &mut state.camera).or(request);
    }
    let moved = match &state.drag {
        Some(Drag::Move(delta)) => *delta,
        _ => Vec2::ZERO,
    };
    let selected = state.selected.clone();
    let mut layout = Layout {
        corner: rect.min,
        camera: state.camera,
        graph,
        cache,
        moved,
        selected: &selected,
    };
    if let Some(request) = request {
        let all = layout.area(graph.modules.iter().map(|m| m.id));
        let chosen = layout.area(selected.iter().copied());
        let anchor = pointer.filter(|_| hovered).unwrap_or(rect.center()) - rect.min;
        state
            .camera
            .apply(request, rect.size(), anchor, (all, chosen));
        layout.camera = state.camera;
    }
    let layout = layout;
    let zoom = state.camera.zoom();

    zoom::paint_grid(&painter, rect, state.camera, visuals.faint_bg_color);
    interact(ui, owner, patch, graph, &layout, &response, state, actions);
    let hit = pointer.filter(|_| hovered).and_then(|p| layout.hit(p));

    // The cables under the boxes.
    for (index, cable) in graph.cables.iter().enumerate() {
        let Some(points) = layout.cable(index) else {
            continue;
        };
        let bounds = Rect::from_points(&points);
        if !bounds.intersects(rect) {
            continue;
        }
        let signal = cache.signal(graph, cable.from, cable.output);
        let (mut stroke, solid) = signal_stroke(signal);
        let error = cache.bad_cables.get(&index);
        if error.is_some() {
            stroke.color = ERROR_COLOR;
        }
        if state.cable == Some(index) || hit == Some(Hit::Cable(index)) {
            stroke.width += 1.5;
        }
        paint_line(&painter, points, stroke, solid);
        if hit == Some(Hit::Cable(index)) {
            let title = |id: ModuleId| graph.module(id).map(|m| m.title()).unwrap_or_default();
            let ports = |id: ModuleId| cache.ports.get(&id);
            let output = ports(cable.from)
                .and_then(|p| p.outputs.get(usize::from(cable.output)))
                .map_or("?", |p| p.0.as_str());
            let input = ports(cable.to)
                .and_then(|p| p.inputs.get(usize::from(cable.input)))
                .map_or("?", |p| p.0.as_str());
            let mut text = format!(
                "{}.{output} → {}.{input}: {}. Click to select it, Delete removes it, \
                 right-click for more.",
                title(cable.from),
                title(cable.to),
                signal_text(signal)
            );
            if let Some(error) = error {
                text = format!("{error}\n{text}");
            }
            response.clone().hint(text);
        }
    }

    // The boxes with their ports.
    for module in &graph.modules {
        let Some(module_rect) = layout.rect(module.id) else {
            continue;
        };
        if !module_rect.intersects(rect) {
            continue;
        }
        let ports = &cache.ports[&module.id];
        let selected = state.selected.contains(&module.id);
        let problems = cache.problems.get(&module.id);
        let fill = if selected {
            visuals.selection.bg_fill
        } else {
            visuals.widgets.inactive.bg_fill
        };
        painter.rect_filled(module_rect, 4.0, fill);
        let small = super::small_font(ui.style());
        let port_text = state.camera.text_size(small.size);
        // Without the port names, the title gets the whole box.
        let title_rect = match port_text {
            Some(_) => Rect::from_min_size(module_rect.min, vec2(BOX_WIDTH, BOX_TITLE) * zoom),
            None => module_rect,
        };
        // A selected box keeps its color when the title has the whole box.
        if port_text.is_some() || !selected {
            painter.rect_filled(title_rect, 4.0, visuals.widgets.active.bg_fill);
        }
        let outline = match problems {
            Some(_) => Stroke::new(2.0, ERROR_COLOR),
            None if hit == Some(Hit::Module(module.id)) => visuals.widgets.hovered.fg_stroke,
            None => Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color),
        };
        painter.rect_stroke(module_rect, 4.0, outline, egui::StrokeKind::Inside);
        let mut title = module.title();
        if module.sub.is_some() {
            title = format!("▣ {title}");
        }
        let title_font = zoom::title_size(state.camera, title_rect);
        if let Some(size) = title_font {
            painter.text(
                title_rect.left_center() + vec2(5.0, 0.0),
                Align2::LEFT_CENTER,
                fit(&title, zoom::chars_in(title_rect.width() - 10.0, size)),
                FontId::proportional(size),
                visuals.strong_text_color(),
            );
        } else if hit == Some(Hit::Module(module.id)) && problems.is_none() {
            response.clone().hint(title);
        }
        let poly = cache
            .analysis
            .signals
            .get(&format!("{}{}", path_prefix(&state.path), module.id))
            .is_some_and(|s| s.poly);
        if let Some(size) = title_font.filter(|_| poly && port_text.is_some()) {
            painter.text(
                title_rect.right_center() - vec2(4.0, 0.0),
                Align2::RIGHT_CENTER,
                "≡",
                FontId::proportional(size),
                visuals.weak_text_color(),
            );
        }
        let radius = (3.5 * zoom).max(1.5);
        let port_name = |at: Pos2, align: Align2, name: &str| {
            let Some(size) = port_text else { return };
            let side = if align == Align2::LEFT_CENTER {
                6.0
            } else {
                -6.0
            };
            painter.text(
                at + vec2(side * zoom, 0.0),
                align,
                fit(name, 11),
                FontId::new(size, small.family.clone()),
                visuals.text_color(),
            );
        };
        for (port, (name, rate)) in ports.inputs.iter().enumerate() {
            let at = pos2(module_rect.left(), layout.port_y(module_rect, port as u8));
            let color = match rate {
                Rate::Audio => AUDIO_COLOR,
                Rate::Control => CONTROL_COLOR,
            };
            painter.circle_filled(at, radius, color);
            port_name(at, Align2::LEFT_CENTER, name);
        }
        for (port, (name, _)) in ports.outputs.iter().enumerate() {
            let at = pos2(module_rect.right(), layout.port_y(module_rect, port as u8));
            let (stroke, _) = signal_stroke(cache.signal(graph, module.id, port as u8));
            painter.circle_filled(at, radius, stroke.color);
            port_name(at, Align2::RIGHT_CENTER, name);
        }
        if let Some(problems) = problems
            && hit == Some(Hit::Module(module.id))
        {
            response.clone().hint(problems.join("\n"));
        }
    }

    // A new cable follows the pointer. A selection rectangle shows its area.
    match &state.drag {
        Some(Drag::Cable(from, output)) => {
            if let (Some(start), Some(end)) = (layout.output(*from, *output), pointer) {
                let (stroke, solid) = signal_stroke(cache.signal(graph, *from, *output));
                paint_line(
                    &painter,
                    curve(start, end, state.camera.zoom()),
                    stroke,
                    solid,
                );
            }
        }
        Some(Drag::Select(start)) => {
            if let Some(end) = pointer {
                let area = Rect::from_two_pos(state.camera.to_screen(rect.min, *start), end);
                painter.rect_stroke(
                    area,
                    2.0,
                    visuals.selection.stroke,
                    egui::StrokeKind::Inside,
                );
            }
        }
        _ => {}
    }
    if graph.modules.is_empty() {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Right-click or \"+ Module\" to add a module",
            FontId::proportional(13.0),
            visuals.weak_text_color(),
        );
    }
    if hovered && hit.is_none() && state.drag.is_none() {
        response.clone().hint(
            "The modules of the patch. Drag from an output (right) to an input (left): a cable. \
             Drag a box to move it, drag the empty graph or turn the wheel to move the view. \
             Shift+drag: select. Ctrl+wheel: zoom. \
             Orange: audio, blue: control. Solid: each voice, dashed: one for all voices.",
        );
    }
    let menu_place = layout.to_graph(pointer.unwrap_or(rect.center()));
    if response.secondary_clicked() {
        state.menu = Some((menu_place, pointer.and_then(|p| layout.hit(p))));
    }
    let menu = state.menu;
    response.context_menu(|ui| {
        if let Some((place, target)) = menu {
            context_menu(ui, owner, patch, graph, state, place, target, actions);
        }
    });
}

/// Give `text` with at most `chars` characters, with "…" at a cut.
fn fit(text: &str, chars: usize) -> String {
    if text.chars().count() <= chars {
        text.to_owned()
    } else {
        let cut: String = text.chars().take(chars.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

/// Handle the clicks, the drags and the keys of the graph.
#[expect(
    clippy::too_many_arguments,
    reason = "the graph needs the patch, its open level, the layout and the state"
)]
fn interact(
    ui: &Ui,
    owner: PatchOwner,
    patch: &Patch,
    graph: &Graph,
    layout: &Layout<'_>,
    response: &egui::Response,
    state: &mut State,
    actions: &mut Vec<Action>,
) {
    let path = state.path.clone();
    let press = ui.input(|i| i.pointer.press_origin());
    let pointer = ui.input(|i| i.pointer.interact_pos());
    if response.drag_started()
        && let Some(start) = press
    {
        let shift = ui.input(|i| i.modifiers.shift);
        // The way of the pointer before egui knew that this is a drag.
        let before = pointer.map_or(Vec2::ZERO, |p| p - start - response.drag_delta());
        state.drag = match layout.hit(start) {
            Some(Hit::Output(id, port)) => Some(Drag::Cable(id, port)),
            Some(Hit::Input(id, port)) => {
                // Take the last cable off the input: it follows the pointer.
                let cable = graph
                    .cables
                    .iter()
                    .rev()
                    .find(|c| c.to == id && c.input == port)
                    .copied();
                cable.map(|cable| {
                    actions.extend(edit_graph(patch, owner, &path, "Remove cable", |g| {
                        g.disconnect(id, port, Some((cable.from, cable.output)));
                    }));
                    Drag::Cable(cable.from, cable.output)
                })
            }
            Some(Hit::Module(id)) => {
                if !state.selected.contains(&id) {
                    if !shift {
                        state.selected.clear();
                    }
                    state.selected.push(id);
                }
                Some(Drag::Move(before / layout.camera.zoom()))
            }
            Some(Hit::Cable(_)) | None if shift => Some(Drag::Select(layout.to_graph(start))),
            Some(Hit::Cable(_)) | None => {
                state.camera.pan += before;
                Some(Drag::View)
            }
        };
    }
    match &mut state.drag {
        Some(Drag::Move(delta)) => *delta += response.drag_delta() / layout.camera.zoom(),
        Some(Drag::View) if response.dragged() => {
            state.camera.pan += response.drag_delta();
            ui.set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        _ => {}
    }
    if response.drag_stopped() {
        match state.drag.take() {
            Some(Drag::Cable(from, output)) => {
                if let Some(Hit::Input(to, input)) = pointer.and_then(|p| layout.hit(p)) {
                    let exists = graph
                        .cables
                        .iter()
                        .any(|c| (c.from, c.output, c.to, c.input) == (from, output, to, input));
                    if !exists {
                        actions.extend(edit_graph(patch, owner, &path, "Connect", |g| {
                            // The ports exist: the editor shows only real ports.
                            let _ = g.connect(from, output, to, input);
                        }));
                    }
                }
            }
            Some(Drag::Move(delta)) if delta != Vec2::ZERO => {
                let selected = state.selected.clone();
                actions.extend(edit_graph(patch, owner, &path, "Move modules", |g| {
                    for id in &selected {
                        if let Some(module) = g.module_mut(*id) {
                            module.position.0 += delta.x;
                            module.position.1 += delta.y;
                        }
                    }
                }));
            }
            Some(Drag::Select(start)) => {
                if let Some(end) = pointer {
                    let start = layout.camera.to_screen(layout.corner, start);
                    let area = Rect::from_two_pos(start, end);
                    state.selected.clear();
                    for module in &graph.modules {
                        if layout.rect(module.id).is_some_and(|r| area.intersects(r)) {
                            state.selected.push(module.id);
                        }
                    }
                    state.cable = None;
                }
            }
            _ => {}
        }
    }
    if response.clicked() {
        let shift = ui.input(|i| i.modifiers.shift);
        match pointer.and_then(|p| layout.hit(p)) {
            Some(Hit::Module(id) | Hit::Output(id, _) | Hit::Input(id, _)) => {
                state.cable = None;
                if shift {
                    if let Some(at) = state.selected.iter().position(|s| *s == id) {
                        state.selected.remove(at);
                    } else {
                        state.selected.push(id);
                    }
                } else {
                    state.selected = vec![id];
                }
            }
            Some(Hit::Cable(index)) => {
                state.selected.clear();
                state.cable = Some(index);
            }
            None => {
                state.selected.clear();
                state.cable = None;
            }
        }
    }
    if response.double_clicked()
        && let Some(Hit::Module(id)) = pointer.and_then(|p| layout.hit(p))
        && graph.module(id).is_some_and(|m| m.sub.is_some())
    {
        state.path.push(id);
        state.selected.clear();
        state.cable = None;
        state.camera.pan = Vec2::ZERO;
        return;
    }
    if has_keys(ui.ctx()) && !ui.ctx().egui_wants_keyboard_input() {
        do_keys(ui, owner, patch, graph, layout, state, actions);
    }
}

/// Handle the keys of the graph: Delete, Ctrl+A, Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+D.
fn do_keys(
    ui: &Ui,
    owner: PatchOwner,
    patch: &Patch,
    graph: &Graph,
    layout: &Layout<'_>,
    state: &mut State,
    actions: &mut Vec<Action>,
) {
    let Keys {
        delete,
        all,
        copy,
        cut,
        paste,
        duplicate,
    } = keys::take(ui.ctx());
    let path = state.path.clone();
    if all {
        state.selected = graph.modules.iter().map(|m| m.id).collect();
    }
    if (copy || cut || duplicate) && !state.selected.is_empty() {
        let part = graph.extract(&state.selected);
        if duplicate {
            actions.extend(paste_part(
                patch,
                owner,
                &path,
                &part,
                vec2(24.0, 24.0),
                state,
            ));
        } else {
            ui.data_mut(|d| d.insert_temp(clipboard_id(), part));
        }
    }
    if (delete || cut) && !state.selected.is_empty() {
        let selected = std::mem::take(&mut state.selected);
        let label = if cut { "Cut modules" } else { "Remove modules" };
        actions.extend(edit_graph(patch, owner, &path, label, |g| {
            for id in selected {
                // The selection holds only modules of this graph.
                let _ = g.remove(id);
            }
        }));
    } else if delete && let Some(index) = state.cable.take() {
        actions.extend(edit_graph(patch, owner, &path, "Remove cable", |g| {
            if index < g.cables.len() {
                g.cables.remove(index);
            }
        }));
    }
    if paste && let Some(part) = ui.data(|d| d.get_temp::<Graph>(clipboard_id())) {
        // The copy goes to the pointer: its first module under it.
        let pointer = ui
            .input(|i| i.pointer.hover_pos())
            .map(|p| layout.to_graph(p));
        let first = part.modules.first().map(|m| m.position);
        let offset = match (pointer, first) {
            (Some(p), Some((x, y))) => vec2(p.x - x, p.y - y),
            _ => vec2(24.0, 24.0),
        };
        actions.extend(paste_part(patch, owner, &path, &part, offset, state));
    }
}

/// Give the action that pastes `part` into the graph at `path`, moved by
/// `offset`, and select the new modules.
fn paste_part(
    patch: &Patch,
    owner: PatchOwner,
    path: &[ModuleId],
    part: &Graph,
    offset: Vec2,
    state: &mut State,
) -> Option<Action> {
    let mut patch = patch.clone();
    let ids = patch
        .graph
        .graph_at_mut(path)?
        .paste(part, (offset.x, offset.y))
        .ok()?;
    state.selected = ids;
    state.cable = None;
    Some(Action::SetPatch(
        owner,
        Box::new(patch),
        "Paste modules".into(),
        None,
    ))
}

/// Show the right-click menu of the graph at `place` (graph points) for `target`.
#[expect(
    clippy::too_many_arguments,
    reason = "the menu needs the patch, its open level, the state and the place"
)]
fn context_menu(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    graph: &Graph,
    state: &mut State,
    place: Pos2,
    target: Option<Hit>,
    actions: &mut Vec<Action>,
) {
    let path = state.path.clone();
    match target {
        Some(Hit::Cable(index)) => {
            if ui.button("Remove cable").clicked() {
                actions.extend(edit_graph(patch, owner, &path, "Remove cable", |g| {
                    if index < g.cables.len() {
                        g.cables.remove(index);
                    }
                }));
                ui.close();
            }
        }
        Some(Hit::Input(id, port)) => {
            if ui.button("Remove the cables of this input").clicked() {
                actions.extend(edit_graph(patch, owner, &path, "Disconnect", |g| {
                    g.disconnect(id, port, None);
                }));
                ui.close();
            }
        }
        Some(Hit::Module(id) | Hit::Output(id, _)) => {
            let Some(module) = graph.module(id) else {
                return;
            };
            ui.label(RichText::new(module.title()).strong());
            if module.sub.is_some() && ui.button("Open the sub-patch").clicked() {
                state.path.push(id);
                state.selected.clear();
                state.camera.pan = Vec2::ZERO;
                ui.close();
            }
            if ui.button("Duplicate (Ctrl+D)").clicked() {
                let ids = if state.selected.contains(&id) {
                    state.selected.clone()
                } else {
                    vec![id]
                };
                let part = graph.extract(&ids);
                actions.extend(paste_part(
                    patch,
                    owner,
                    &path,
                    &part,
                    vec2(24.0, 24.0),
                    state,
                ));
                ui.close();
            }
            if ui.button("Remove (Delete)").clicked() {
                actions.extend(edit_graph(patch, owner, &path, "Remove module", |g| {
                    let _ = g.remove(id);
                }));
                state.selected.retain(|s| *s != id);
                ui.close();
            }
        }
        None => {
            add_menu(ui, owner, patch, state, place, actions);
            let clipboard = ui.data(|d| d.get_temp::<Graph>(clipboard_id()));
            if let Some(part) = clipboard
                && ui.button("Paste (Ctrl+V)").clicked()
            {
                let first = part.modules.first().map_or((0.0, 0.0), |m| m.position);
                let offset = vec2(place.x - first.0, place.y - first.1);
                actions.extend(paste_part(patch, owner, &path, &part, offset, state));
                ui.close();
            }
        }
    }
}

/// Show the menu of the module kinds with a search field. A click adds a
/// module of the kind at `place` (graph points) of the open graph.
fn add_menu(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    state: &mut State,
    place: Pos2,
    actions: &mut Vec<Action>,
) {
    let search = ui.add(
        TextEdit::singleline(&mut state.search)
            .hint_text("Search modules")
            .desired_width(170.0),
    );
    search.request_focus();
    let query = state.search.trim().to_lowercase();
    let effect = patch.kind == PatchKind::Effect;
    let allowed = |kind: ModuleKind| {
        !(effect && matches!(kind, ModuleKind::VoiceIn | ModuleKind::MpeIn))
            && (!state.path.is_empty() || !matches!(kind, ModuleKind::SubIn | ModuleKind::SubOut))
    };
    let mut chosen = None;
    if query.is_empty() {
        for category in categories() {
            ui.menu_button(category.name(), |ui| {
                for kind in ModuleKind::ALL
                    .into_iter()
                    .filter(|k| k.category() == category)
                {
                    if ui
                        .add_enabled(allowed(kind), egui::Button::new(kind.name()))
                        .clicked()
                    {
                        chosen = Some(kind);
                    }
                }
            });
        }
    } else {
        let matches: Vec<ModuleKind> = ModuleKind::ALL
            .into_iter()
            .filter(|k| {
                k.name().to_lowercase().contains(&query)
                    || k.label().contains(&query)
                    || k.category().name().to_lowercase().contains(&query)
            })
            .collect();
        if matches.is_empty() {
            ui.weak("No module");
        }
        for kind in matches {
            let text = format!("{} · {}", kind.name(), kind.category().name());
            if ui
                .add_enabled(allowed(kind), egui::Button::new(text))
                .clicked()
            {
                chosen = Some(kind);
            }
        }
        if search.lost_focus()
            && ui.input(|i| i.key_pressed(Key::Enter))
            && let Some(first) = ModuleKind::ALL
                .into_iter()
                .find(|k| allowed(*k) && k.name().to_lowercase().contains(&query))
        {
            chosen = Some(first);
        }
    }
    if let Some(kind) = chosen {
        let path = state.path.clone();
        let mut new = None;
        actions.extend(edit_graph(patch, owner, &path, "Add module", |g| {
            if let Ok(id) = g.add(kind) {
                if let Some(module) = g.module_mut(id) {
                    module.position = (place.x, place.y);
                }
                new = Some(id);
            }
        }));
        state.selected = new.into_iter().collect();
        state.search.clear();
        ui.close();
    }
}

/// The categories of the module menu, in order.
fn categories() -> [Category; 12] {
    [
        Category::Io,
        Category::Source,
        Category::Filter,
        Category::Envelope,
        Category::Modulation,
        Category::Math,
        Category::Logic,
        Category::Delay,
        Category::Spectral,
        Category::Effect,
        Category::Structure,
        Category::Core,
    ]
}

/// Show the side panel: the selected module, the selected cable, or the patch.
fn side(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    cache: &Cache,
    state: &mut State,
    actions: &mut Vec<Action>,
) {
    let Some(graph) = patch.graph.graph_at(&state.path) else {
        return;
    };
    ui.horizontal(|ui| {
        let center = zoom::new_module_place(state.camera);
        ui.menu_button("+ Module", |ui| {
            add_menu(ui, owner, patch, state, center, actions);
        })
        .response
        .hint("Add a module from the library: search or pick a group");
        if ui
            .small_button("Arrange")
            .hint("Put the modules in columns in the order of the signal")
            .clicked()
        {
            let path = state.path.clone();
            actions.extend(edit_graph(
                patch,
                owner,
                &path,
                "Arrange modules",
                Graph::arrange,
            ));
            state.camera.pan = Vec2::ZERO;
        }
    });
    ui.separator();
    match (state.selected.as_slice(), state.cable) {
        ([id], _) => {
            if let Some(module) = graph.module(*id) {
                module_side(ui, owner, patch, cache, state, module.clone(), actions);
            }
        }
        ([], Some(index)) => cable_side(ui, owner, patch, cache, graph, state, index, actions),
        ([], None) => patch_side(ui, owner, patch, cache, actions),
        (many, _) => {
            ui.label(format!("{} modules", many.len()));
            ui.weak("Delete removes them. Ctrl+C copies them, Ctrl+D duplicates them.");
        }
    }
}

/// Show the selected cable: its ends, its signal and a remove button.
#[expect(
    clippy::too_many_arguments,
    reason = "the side panel needs the patch, its open level, the state and the cable"
)]
fn cable_side(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    cache: &Cache,
    graph: &Graph,
    state: &mut State,
    index: usize,
    actions: &mut Vec<Action>,
) {
    let Some(cable) = graph.cables.get(index) else {
        state.cable = None;
        return;
    };
    let title = |id: ModuleId| graph.module(id).map(|m| m.title()).unwrap_or_default();
    ui.label(RichText::new("Cable").strong());
    ui.label(format!("{} → {}", title(cable.from), title(cable.to)));
    ui.weak(signal_text(cache.signal(graph, cable.from, cable.output)));
    if let Some(error) = cache.bad_cables.get(&index) {
        ui.colored_label(ERROR_COLOR, error);
    }
    if ui.button("Remove cable").clicked() {
        let path = state.path.clone();
        actions.extend(edit_graph(patch, owner, &path, "Remove cable", |g| {
            if index < g.cables.len() {
                g.cables.remove(index);
            }
        }));
        state.cable = None;
    }
}

/// Show the settings of the patch: the voices, the knob names, the errors
/// and the legend of the cables.
fn patch_side(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    cache: &Cache,
    actions: &mut Vec<Action>,
) {
    ui.label(RichText::new(&patch.name).strong());
    ui.weak(format!(
        "{} · {} modules",
        match patch.kind {
            PatchKind::Instrument => "Instrument",
            PatchKind::Effect => "Effect",
        },
        patch.graph.module_count()
    ));
    if patch.kind == PatchKind::Instrument {
        let mut voices = patch.voices;
        ui.horizontal(|ui| {
            ui.label("Voices");
            let response = ui.add(egui::DragValue::new(&mut voices).range(1..=32));
            if response.changed() {
                let mut new = patch.clone();
                new.voices = voices;
                let merge = format!("patch voices {:?}", owner_key(owner));
                actions.push(Action::SetPatch(
                    owner,
                    Box::new(new),
                    "Voices".into(),
                    Some(merge),
                ));
            }
        });
    }
    for problem in &cache.analysis.problems {
        ui.colored_label(ERROR_COLOR, RichText::new(&problem.text).small());
    }
    ui.separator();
    ui.label(RichText::new("Cables").small().strong());
    for (rate, poly, text) in [
        (Rate::Audio, true, "Audio, each voice"),
        (Rate::Audio, false, "Audio, one for all"),
        (Rate::Control, true, "Control, each voice"),
        (Rate::Control, false, "Control, one for all"),
    ] {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(36.0, 10.0), Sense::hover());
            let (stroke, solid) = signal_stroke(Some((rate, poly)));
            let points = vec![rect.left_center(), rect.right_center()];
            paint_line(ui.painter(), points, stroke, solid);
            ui.label(RichText::new(text).small());
        });
    }
    ui.label(
        RichText::new("≡ on a box: the module runs for each voice.")
            .small()
            .weak(),
    );
}

/// Show the selected module: its name, its voicing, its parameters as
/// knobs, its code (Core) and its errors.
fn module_side(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    cache: &Cache,
    state: &mut State,
    module: sounder_patch::Module,
    actions: &mut Vec<Action>,
) {
    let path = state.path.clone();
    let id = module.id;
    ui.label(RichText::new(module.title()).strong());
    ui.weak(format!(
        "{} · {}",
        module.kind.name(),
        module.kind.category().name()
    ));
    let name_id = state_id(owner).with(("name", id));
    let mut name: String = ui
        .data(|d| d.get_temp(name_id))
        .unwrap_or_else(|| module.name.clone());
    let response = ui.add(
        TextEdit::singleline(&mut name)
            .hint_text(module.kind.name())
            .desired_width(SIDE_WIDTH - 10.0),
    );
    if response.changed() {
        ui.data_mut(|d| d.insert_temp(name_id, name.clone()));
    }
    if response.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(name_id));
        if name != module.name {
            actions.extend(edit_graph(patch, owner, &path, "Name module", |g| {
                if let Some(m) = g.module_mut(id) {
                    m.name = name.trim().to_owned();
                }
            }));
        }
    }
    if module.kind != ModuleKind::SubPatch {
        ui.horizontal(|ui| {
            ui.label("Voices");
            let mut voicing = module.voicing;
            ComboBox::from_id_salt(state_id(owner).with(("voicing", id)))
                .selected_text(match voicing {
                    Voicing::Auto => "Auto",
                    Voicing::Mono => "One for all",
                    Voicing::Poly => "Each voice",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut voicing, Voicing::Auto, "Auto");
                    ui.selectable_value(&mut voicing, Voicing::Mono, "One for all");
                    ui.selectable_value(&mut voicing, Voicing::Poly, "Each voice");
                });
            if voicing != module.voicing {
                actions.extend(edit_graph(patch, owner, &path, "Voicing", |g| {
                    if let Some(m) = g.module_mut(id) {
                        m.voicing = voicing;
                    }
                }));
            }
        });
    }
    if let Some(problems) = cache.problems.get(&id) {
        for problem in problems {
            ui.colored_label(ERROR_COLOR, RichText::new(problem).small());
        }
    }
    if module.sub.is_some() && ui.button("Open the sub-patch").clicked() {
        state.path.push(id);
        state.selected.clear();
        state.camera.pan = Vec2::ZERO;
        return;
    }
    if module.kind == ModuleKind::Core {
        code_editor(ui, owner, patch, state, &module, actions);
    }
    params(ui, owner, patch, state, &module, actions);
}

/// Show the code of a Core module in a text box. "Apply" (or Ctrl+Enter)
/// sets it; the error of the text shows below while the user types.
fn code_editor(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    state: &mut State,
    module: &sounder_patch::Module,
    actions: &mut Vec<Action>,
) {
    let key = format!("{}{}", path_prefix(&state.path), module.id);
    if state.code.as_ref().is_none_or(|(k, _)| *k != key) {
        state.code = Some((key.clone(), module.code.clone()));
    }
    let Some((_, text)) = &mut state.code else {
        return;
    };
    ui.label(RichText::new("Code").small().strong());
    let response = ui.add(
        TextEdit::multiline(text)
            .code_editor()
            .desired_rows(8)
            .desired_width(SIDE_WIDTH - 10.0),
    );
    let error = sounder_patch::core::CoreProgram::compile(text).err();
    match &error {
        Some(error) => {
            ui.colored_label(ERROR_COLOR, RichText::new(error.to_string()).small());
        }
        None if *text != module.code => {
            ui.weak("Not applied yet.");
        }
        None => {}
    }
    let submit =
        response.has_focus() && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
    let changed = *text != module.code;
    let apply = ui
        .add_enabled(changed && error.is_none(), egui::Button::new("Apply code"))
        .hint("Set the code: the ports and the parameters follow it (Ctrl+Enter)")
        .clicked();
    if (apply || submit) && changed && error.is_none() {
        let code = text.clone();
        let path = state.path.clone();
        let id = module.id;
        actions.extend(edit_graph(patch, owner, &path, "Core code", |g| {
            if let Some(m) = g.module_mut(id) {
                // The code compiled above: the set does not fail.
                let _ = m.set_code(&code);
            }
        }));
    }
}

/// Show the parameters of a module: a knob for each continuous parameter,
/// a menu for each stepped parameter, three knobs in a row.
fn params(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    state: &mut State,
    module: &sounder_patch::Module,
    actions: &mut Vec<Action>,
) {
    let specs = module.param_specs();
    if specs.is_empty() {
        return;
    }
    // A kind parameter has its scale (log or linear) and its unit.
    let infos: Vec<ParamInfo> = match module.kind {
        ModuleKind::Core => specs
            .iter()
            .map(|s| ParamInfo::linear("", s.min, s.max, s.default, sounder_dsp::param::Unit::None))
            .collect(),
        kind => kind.params().to_vec(),
    };
    ui.label(RichText::new("Parameters").small().strong());
    let key = format!("{}{}", path_prefix(&state.path), module.id);
    let (stepped, continuous): (Vec<usize>, Vec<usize>) =
        (0..specs.len()).partition(|i| !specs[*i].steps.is_empty());
    for index in stepped {
        let spec = &specs[index];
        let value = module.params.get(index).copied().unwrap_or(spec.default);
        let mut step = value.round().max(0.0) as usize;
        ui.horizontal(|ui| {
            ui.label(&spec.name);
            ComboBox::from_id_salt(state_id(owner).with((&key, index)))
                .selected_text(spec.steps.get(step).copied().unwrap_or("?"))
                .show_ui(ui, |ui| {
                    for (n, name) in spec.steps.iter().enumerate() {
                        ui.selectable_value(&mut step, n, *name);
                    }
                });
        });
        if step as f32 != value {
            actions.extend(set_param(
                patch,
                owner,
                &state.path,
                module.id,
                index,
                step as f32,
            ));
        }
    }
    let rows: Vec<&[usize]> = continuous.chunks(3).collect();
    for row in rows {
        ui.horizontal_top(|ui| {
            for &index in row {
                param_knob(
                    ui,
                    owner,
                    patch,
                    state,
                    module,
                    &specs[index],
                    &infos[index],
                    index,
                    actions,
                );
            }
        });
    }
}

/// Give the action that sets parameter `index` of module `id` at `path`.
fn set_param(
    patch: &Patch,
    owner: PatchOwner,
    path: &[ModuleId],
    id: ModuleId,
    index: usize,
    value: f32,
) -> Option<Action> {
    edit_graph(patch, owner, path, "Module parameter", |g| {
        if let Some(m) = g.module_mut(id) {
            // The index comes from the parameter list of the module.
            let _ = m.set_param(&id.to_string(), &(index + 1).to_string(), value);
        }
    })
}

/// Show the knob of one module parameter. A drag gives the new value at
/// most each [`DRAG_COMMIT`] and at the release, in one undo step; a
/// double-click gives the default.
#[expect(
    clippy::too_many_arguments,
    reason = "a knob needs the module, its parameter and the state of the drag"
)]
fn param_knob(
    ui: &mut Ui,
    owner: PatchOwner,
    patch: &Patch,
    state: &mut State,
    module: &sounder_patch::Module,
    spec: &sounder_patch::model::ParamSpec,
    info: &ParamInfo,
    index: usize,
    actions: &mut Vec<Action>,
) {
    let key = format!("{}{}", path_prefix(&state.path), module.id);
    let stored = module.params.get(index).copied().unwrap_or(spec.default);
    let value = match &state.knob {
        Some((k, i, v, _)) if *k == key && *i == index => *v,
        _ => stored,
    };
    let text = if module.kind == ModuleKind::Core {
        format!("{value:.3}")
    } else {
        info.format(value)
    };
    let position = info.to_normalized(value);
    let response = knob::knob(
        ui,
        position,
        &KnobText {
            name: &spec.name,
            value: &text,
            mark: "",
        },
        spec.min < 0.0 && (spec.min + spec.max).abs() < f32::EPSILON,
        &knob::KnobStyle::Ring,
    )
    .hint(format!(
        "{}: {text}. Drag up or down{}, Shift for fine steps. Double-click: the default.",
        spec.name,
        super::params::wheel_hint(ui.ctx())
    ));
    let now = ui.input(|i| i.time);
    let merge = format!("patch param {:?} {key} {index}", owner_key(owner));
    let commit = |value: f32| {
        let mut action = set_param(patch, owner, &state.path, module.id, index, value);
        if let Some(Action::SetPatch(_, _, _, slot)) = &mut action {
            *slot = Some(merge.clone());
        }
        action
    };
    let turned = super::params::turned(ui, &response, response.id, info, value);
    if response.double_clicked() {
        actions.extend(commit(spec.default));
    } else if let Some(new) = turned {
        actions.extend(commit(spec.clamp(new)));
    } else if response.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let new = spec.clamp(info.from_normalized(position + knob::drag_delta(&response, fine)));
        let last = match &state.knob {
            Some((k, i, _, time)) if *k == key && *i == index => *time,
            _ => now,
        };
        let mut time = last;
        if now - last >= DRAG_COMMIT.as_secs_f64() {
            actions.extend(commit(new));
            time = now;
        }
        state.knob = Some((key, index, new, time));
    } else if response.drag_stopped()
        && let Some((_, _, new, _)) = state.knob.take()
    {
        actions.extend(commit(new));
    }
}

/// Give the selected modules of the open graph of `owner`, for the window tests.
#[cfg(test)]
pub fn selected(ctx: &egui::Context, owner: PatchOwner) -> Vec<ModuleId> {
    ctx.data(|d| d.get_temp::<State>(state_id(owner)))
        .map(|s| s.selected)
        .unwrap_or_default()
}

/// Give the screen place of output `output` and input `input` of two
/// modules of the top graph, from the top left of the graph, for the window tests.
#[cfg(test)]
pub fn test_ports(patch: &Patch, from: (ModuleId, u8), to: (ModuleId, u8)) -> (Vec2, Vec2) {
    let cache = Cache::new(patch, &[]);
    let layout = Layout {
        corner: Pos2::ZERO,
        camera: Camera::default(),
        graph: &patch.graph,
        cache: &cache,
        moved: Vec2::ZERO,
        selected: &[],
    };
    let out = layout.output(from.0, from.1).unwrap_or(Pos2::ZERO);
    let input = layout.input(to.0, to.1).unwrap_or(Pos2::ZERO);
    (out.to_vec2(), input.to_vec2())
}

/// Give the camera of the graph of `owner`, for the window tests.
#[cfg(test)]
pub fn camera(ctx: &egui::Context, owner: PatchOwner) -> Camera {
    ctx.data(|d| d.get_temp::<State>(state_id(owner)))
        .unwrap_or_default()
        .camera
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cables_and_problems_map_to_the_open_graph() {
        assert_eq!(local_id("5/2", "5/"), Some(ModuleId(2)));
        assert_eq!(local_id("5/2/7", "5/"), Some(ModuleId(2)));
        assert_eq!(local_id("4", "5/"), None);
        assert_eq!(fit("Oscillator", 4), "Osc…");
        let curve = curve(pos2(0.0, 0.0), pos2(100.0, 50.0), 1.0);
        assert_eq!(curve.first(), Some(&pos2(0.0, 0.0)));
        assert_eq!(curve.last(), Some(&pos2(100.0, 50.0)));
        assert!(distance_to_segment(pos2(5.0, 1.0), pos2(0.0, 0.0), pos2(10.0, 0.0)) < 1.01);
        let mut patch = sounder_patch::factory::init_instrument();
        let osc = patch.graph.modules[1].id;
        let lfo = patch.graph.add(ModuleKind::Lfo).unwrap();
        patch.graph.connect_named(osc, "Out", lfo, "Rate").unwrap();
        let cache = Cache::new(&patch, &[]);
        assert!(cache.problems.contains_key(&lfo));
        assert_eq!(cache.bad_cables.len(), 1);
        assert_eq!(
            cache.signal(&patch.graph, osc, 0),
            Some((Rate::Audio, true))
        );
    }
}
