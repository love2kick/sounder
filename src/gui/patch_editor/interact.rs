//! The mouse and the keys in the graph: select, move, connect, copy and paste.

use eframe::egui::{self, Rect, Ui, Vec2, vec2};
use sounder_patch::model::Graph;
use sounder_patch::{ModuleId, Patch};

use super::keys::{self, Keys};
use super::layout::Layout;
use super::{Drag, Hit, State, clipboard_id, edit_graph, has_keys};
use crate::controller::PatchOwner;
use crate::gui::actions::{Action, SynthAction};

/// Handle the clicks, the drags and the keys of the graph.
#[expect(
    clippy::too_many_arguments,
    reason = "the graph needs the patch, its open level, the layout and the state"
)]
pub(super) fn interact(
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
pub(super) fn paste_part(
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
    Some(Action::Synth(SynthAction::SetPatch(
        owner,
        Box::new(patch),
        "Paste modules".into(),
        None,
    )))
}
