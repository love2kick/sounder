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
//! [`SynthAction::SetPatch`]: one undo step. A knob drag gives its value at most
//! each `DRAG_COMMIT` and at the release, with one merge key: one step.

use eframe::egui::{self, Color32, Id, Pos2, RichText, Ui, Vec2, vec2};
use sounder_patch::model::Graph;
use sounder_patch::{ModuleId, Patch, PatchKind};

use super::actions::{
    Action, AskNameAction, DeviceAction, InstrumentAction, ShowAction, SynthAction,
};
use super::tabs::ViewTab;
use crate::controller::{Controller, LearnTarget, PatchOwner};
use crate::gui::info::Hint;
use crate::settings::PatchTab;
use cache::{Cache, cache};
use graph::{ERROR_COLOR, graph};
use side::side;
use zoom::Camera;

mod cache;
mod graph;
mod interact;
mod keys;
mod layout;
mod menus;
mod params;
mod side;
mod zoom;

pub use keys::hold as hold_keys;
pub use zoom::{Request as ZoomRequest, ask as ask_zoom};

/// The name of the graph for the screen readers and the window tests.
pub const GRAPH_LABEL: &str = "Patch graph";

/// The width of the side panel of the graph in points.
const SIDE_WIDTH: f32 = 220.0;

/// The smallest height of the graph in points.
const MIN_HEIGHT: f32 = 180.0;

/// The color of an audio cable.
pub const AUDIO_COLOR: Color32 = Color32::from_rgb(236, 150, 64);

/// The color of a control cable.
pub const CONTROL_COLOR: Color32 = Color32::from_rgb(92, 160, 236);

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
    /// A cable from an output port (the module and the port) to the pointer. `taken` is the
    /// input that the cable came off. The patch changes at the release.
    Cable {
        from: (ModuleId, u8),
        taken: Option<(ModuleId, u8)>,
    },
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

impl State {
    /// Open the graph of the sub-patch module `id` of the open graph.
    fn open_sub_patch(&mut self, id: ModuleId) {
        self.path.push(id);
        self.change_graph();
    }

    /// Start again after another graph opened: the selection and the drag are of the old one.
    fn change_graph(&mut self) {
        self.selected.clear();
        self.cable = None;
        self.drag = None;
        self.camera.pan = Vec2::ZERO;
    }
}

/// The open level of a patch: what all parts of the graph view read.
#[derive(Clone, Copy)]
struct OpenGraph<'a> {
    owner: PatchOwner,
    patch: &'a Patch,
    /// The graph of `patch` that shows.
    graph: &'a Graph,
    cache: &'a Cache,
}

impl OpenGraph<'_> {
    /// Give a copy of the patch with `edit` on the graph at `path`, as an action of
    /// one undo step `label`, or `None` if the graph is gone.
    fn edit(
        &self,
        path: &[ModuleId],
        label: &str,
        edit: impl FnOnce(&mut Graph),
    ) -> Option<Action> {
        let mut patch = self.patch.clone();
        edit(patch.graph.graph_at_mut(path)?);
        Some(Action::Synth(SynthAction::SetPatch(
            self.owner,
            Box::new(patch),
            label.to_owned(),
            None,
        )))
    }

    /// Give the action that removes cable `index` of the graph at `path`.
    fn remove_cable(&self, path: &[ModuleId], index: usize) -> Option<Action> {
        self.edit(path, "Remove cable", |g| {
            if index < g.cables.len() {
                g.cables.remove(index);
            }
        })
    }

    /// Give the title of module `id`, or an empty text.
    fn title(&self, id: ModuleId) -> String {
        let module = self.graph.module(id);
        module.map(|m| m.title()).unwrap_or_default()
    }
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
        state.change_graph();
    }
    let cache = cache(ui, owner, patch, &state.path);
    view_row(
        ui,
        controller,
        (owner, in_tab),
        &cache,
        &mut state.view,
        actions,
    );
    match state.view {
        View::Panel => panel(ui, patch, false, actions),
        View::EditPanel => panel(ui, patch, true, actions),
        View::Graph => {
            path_bar(ui, patch, &mut state);
            graph_view(ui, (owner, patch), &cache, &mut state, actions);
        }
    }
    ui.data_mut(|d| d.insert_temp(id, state));
}

/// Show the buttons over the editor: the views, the status, "Save patch…" and, outside of a tab
/// (`in_tab`), the buttons for more room.
fn view_row(
    ui: &mut Ui,
    controller: &Controller,
    (owner, in_tab): (PatchOwner, bool),
    cache: &Cache,
    shown: &mut View,
    actions: &mut Vec<Action>,
) {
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
                .selectable_label(*shown == view, RichText::new(text).strong())
                .hint(hint)
                .clicked()
            {
                *shown = view;
            }
        }
        ui.separator();
        status(ui, cache);
        if ui
            .small_button("Save patch…")
            .hint("Save the patch with its knobs as a preset with a name and tags: it shows in the browser under Patches")
            .clicked()
        {
            actions.push(AskNameAction::Preset(controller.patch_preset_owner(owner)).into());
        }
        if !in_tab {
            if ui
                .small_button("Open as a tab")
                .hint("Show this patch as a tab of the view tab bar: the editor gets the room of the window")
                .clicked()
            {
                actions.push(ShowAction::Tab(ViewTab::Patch(patch_tab(owner))).into());
            }
            super::patch_window::button(ui, patch_tab(owner));
        }
    });
}

/// Show the graph of the open level and its side panel.
fn graph_view(
    ui: &mut Ui,
    (owner, patch): (PatchOwner, &Patch),
    cache: &Cache,
    state: &mut State,
    actions: &mut Vec<Action>,
) {
    ui.horizontal_top(|ui| {
        // The graph fits the visible part of the device panel: its
        // own view moves with the wheel, not the panel.
        let visible = ui.clip_rect().intersect(ui.available_rect_before_wrap());
        let width = (visible.width() - SIDE_WIDTH - 8.0).max(240.0);
        let height = (visible.height() - 6.0).max(MIN_HEIGHT);
        let open = |state: &State| {
            let graph = patch.graph.graph_at(&state.path)?;
            Some(OpenGraph {
                owner,
                patch,
                graph,
                cache,
            })
        };
        if let Some(open) = open(state) {
            graph(ui, open, state, vec2(width, height), actions);
        }
        ui.vertical(|ui| {
            ui.set_width(SIDE_WIDTH);
            egui::ScrollArea::vertical()
                .id_salt(state_id(owner).with("side"))
                .max_height(height)
                .show(ui, |ui| {
                    // A double-click in the graph can open a sub-patch.
                    if let Some(open) = open(state) {
                        side(ui, open, state, actions);
                    }
                });
        });
    });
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
            let panel = super::patch_panel::Panel {
                owner,
                patch,
                edit,
                values,
            };
            super::patch_panel::show(ui, controller, &panel, target, actions);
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
            match controller.instrument_chain_name(id) {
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
                PatchOwner::Track(track) => LearnTarget::Instrument(track, index),
                PatchOwner::Device(id) => LearnTarget::Device(id, index),
            })
        },
        action: |index, value| match owner {
            PatchOwner::Track(track) => InstrumentAction::Param(track, index, value).into(),
            PatchOwner::Device(id) => DeviceAction::Param(id, index, value).into(),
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
    state.change_graph();
}

/// Give the selected modules of the open graph of `owner`, for the window tests.
#[cfg(test)]
pub fn selected(ctx: &egui::Context, owner: PatchOwner) -> Vec<ModuleId> {
    ctx.data(|d| d.get_temp::<State>(state_id(owner)))
        .map(|s| s.selected)
        .unwrap_or_default()
}

/// Give the number of the selected cable of the open graph of `owner`, for the window tests.
#[cfg(test)]
pub fn selected_cable(ctx: &egui::Context, owner: PatchOwner) -> Option<usize> {
    let state = ctx.data(|d| d.get_temp::<State>(state_id(owner)));
    state.unwrap_or_default().cable
}

/// Give the screen place of output `output` and input `input` of two
/// modules of the top graph, from the top left of the graph, for the window tests.
#[cfg(test)]
pub fn test_ports(patch: &Patch, from: (ModuleId, u8), to: (ModuleId, u8)) -> (Vec2, Vec2) {
    let cache = Cache::new(patch, &[]);
    let layout = layout::Layout {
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
mod tests;
