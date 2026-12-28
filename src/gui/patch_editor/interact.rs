//! The mouse and the keys in the graph: select, move, connect, copy and paste.

use eframe::egui::{self, Pos2, Rect, Response, Ui, Vec2, vec2};
use sounder_patch::ModuleId;
use sounder_patch::model::Graph;

use super::keys::{self, Keys};
use super::layout::Layout;
use super::{Drag, Hit, OpenGraph, State, clipboard_id, has_keys};
use crate::gui::actions::{Action, SynthAction};

/// The clicks, the drags and the keys of the graph in one frame.
pub(super) struct Interaction<'a> {
    pub(super) open: OpenGraph<'a>,
    /// The places at the start of the frame.
    pub(super) layout: &'a Layout<'a>,
    /// The response of the canvas.
    pub(super) response: &'a Response,
    /// The path of the open graph.
    pub(super) path: Vec<ModuleId>,
    pub(super) state: &'a mut State,
    pub(super) actions: &'a mut Vec<Action>,
}

impl Interaction<'_> {
    /// Handle the clicks, the drags and the keys of the graph.
    pub(super) fn run(mut self, ui: &Ui) {
        let press = ui.input(|i| i.pointer.press_origin());
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if self.response.drag_started()
            && let Some(start) = press
        {
            self.start_drag(ui, start, pointer);
        }
        if !self.response.dragged() && !self.response.drag_stopped() {
            // The release was not here: another view was open.
            self.state.drag = None;
        }
        self.move_drag(ui);
        if self.response.drag_stopped() {
            self.end_drag(pointer);
        }
        if self.response.clicked() {
            let shift = ui.input(|i| i.modifiers.shift);
            self.click(pointer.and_then(|p| self.layout.hit(p)), shift);
        }
        if self.response.double_clicked()
            && let Some(Hit::Module(id)) = pointer.and_then(|p| self.layout.hit(p))
            && self.open.graph.module(id).is_some_and(|m| m.sub.is_some())
        {
            self.state.open_sub_patch(id);
            return;
        }
        if has_keys(ui.ctx()) && !ui.ctx().egui_wants_keyboard_input() {
            self.keys(ui);
        }
    }

    /// Ask for a change of the open graph: one undo step `label`.
    fn edit(&mut self, label: &str, edit: impl FnOnce(&mut Graph)) {
        self.actions.extend(self.open.edit(&self.path, label, edit));
    }

    /// Start the drag of the thing at `start`, the place of the press.
    fn start_drag(&mut self, ui: &Ui, start: Pos2, pointer: Option<Pos2>) {
        let shift = ui.input(|i| i.modifiers.shift);
        // The way of the pointer before egui knew that this is a drag.
        let before = pointer.map_or(Vec2::ZERO, |p| p - start - self.response.drag_delta());
        let layout = self.layout;
        self.state.drag = match layout.hit(start) {
            Some(Hit::Output(id, port)) => Some(Drag::Cable {
                from: (id, port),
                taken: None,
            }),
            Some(Hit::Input(id, port)) => self.take_cable(id, port),
            Some(Hit::Module(id)) => {
                if !self.state.selected.contains(&id) {
                    if !shift {
                        self.state.selected.clear();
                    }
                    self.state.selected.push(id);
                }
                Some(Drag::Move(before / layout.camera.zoom()))
            }
            Some(Hit::Cable(_)) | None if shift => Some(Drag::Select(layout.to_graph(start))),
            Some(Hit::Cable(_)) | None => {
                self.state.camera.pan += before;
                Some(Drag::View)
            }
        };
    }

    /// Take the last cable off input `port` of module `id`: it follows the pointer. The
    /// release removes it or connects it with another input, in one undo step.
    fn take_cable(&self, id: ModuleId, port: u8) -> Option<Drag> {
        let mut cables = self.open.graph.cables.iter().rev();
        let cable = cables.find(|c| c.to == id && c.input == port).copied()?;
        Some(Drag::Cable {
            from: (cable.from, cable.output),
            taken: Some((id, port)),
        })
    }

    /// Move the modules or the view with the pointer.
    fn move_drag(&mut self, ui: &Ui) {
        let delta = self.response.drag_delta();
        match &mut self.state.drag {
            Some(Drag::Move(way)) => *way += delta / self.layout.camera.zoom(),
            Some(Drag::View) if self.response.dragged() => {
                self.state.camera.pan += delta;
                ui.set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            _ => {}
        }
    }

    /// End the drag at `pointer`: connect, move or select.
    fn end_drag(&mut self, pointer: Option<Pos2>) {
        match self.state.drag.take() {
            Some(Drag::Cable { from, taken }) => {
                let target = pointer.and_then(|p| match self.layout.hit(p) {
                    Some(Hit::Input(to, input)) => Some((to, input)),
                    _ => None,
                });
                self.drop_cable(from, taken, target);
            }
            Some(Drag::Move(delta)) if delta != Vec2::ZERO => {
                let selected = self.state.selected.clone();
                self.edit("Move modules", |g| {
                    for id in &selected {
                        if let Some(module) = g.module_mut(*id) {
                            module.position.0 += delta.x;
                            module.position.1 += delta.y;
                        }
                    }
                });
            }
            Some(Drag::Select(start)) => {
                if let Some(end) = pointer {
                    self.select_area(start, end);
                }
            }
            _ => {}
        }
    }

    /// End the drag of a cable from the output `from` on the input `target`: take it off the
    /// input `taken`, and connect the ports if they have no cable yet.
    fn drop_cable(
        &mut self,
        from: (ModuleId, u8),
        taken: Option<(ModuleId, u8)>,
        target: Option<(ModuleId, u8)>,
    ) {
        if taken == target {
            return;
        }
        let mut cables = self.open.graph.cables.iter();
        let new = target
            .filter(|to| !cables.any(|c| ((c.from, c.output), (c.to, c.input)) == (from, *to)));
        let label = match (new, taken) {
            (Some(_), _) => "Connect",
            (None, Some(_)) => "Remove cable",
            (None, None) => return,
        };
        self.edit(label, |g| {
            if let Some((id, port)) = taken {
                g.disconnect(id, port, Some(from));
            }
            if let Some((to, input)) = new {
                // The ports exist: the editor shows only real ports.
                let _ = g.connect(from.0, from.1, to, input);
            }
        });
    }

    /// Select the modules between the graph point `start` and the screen point `end`.
    fn select_area(&mut self, start: Pos2, end: Pos2) {
        let layout = self.layout;
        let start = layout.camera.to_screen(layout.corner, start);
        let area = Rect::from_two_pos(start, end);
        let modules = self.open.graph.modules.iter().map(|m| m.id);
        self.state.selected = modules
            .filter(|id| layout.rect(*id).is_some_and(|r| area.intersects(r)))
            .collect();
        self.state.cable = None;
    }

    /// Select what a click hit. `shift` adds a module to the selection or takes it out.
    fn click(&mut self, hit: Option<Hit>, shift: bool) {
        let state = &mut *self.state;
        match hit {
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

    /// Handle the keys of the graph: Delete, Ctrl+A, Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+D.
    fn keys(&mut self, ui: &Ui) {
        let Keys {
            delete,
            all,
            copy,
            cut,
            paste,
            duplicate,
        } = keys::take(ui.ctx());
        if all {
            self.state.selected = self.open.graph.modules.iter().map(|m| m.id).collect();
        }
        if (copy || cut || duplicate) && !self.state.selected.is_empty() {
            let part = self.open.graph.extract(&self.state.selected);
            if duplicate {
                self.paste(&part, vec2(24.0, 24.0));
            } else {
                ui.data_mut(|d| d.insert_temp(clipboard_id(), part));
            }
        }
        if (delete || cut) && !self.state.selected.is_empty() {
            let selected = std::mem::take(&mut self.state.selected);
            let label = if cut { "Cut modules" } else { "Remove modules" };
            self.edit(label, |g| {
                for id in selected {
                    // The selection holds only modules of this graph.
                    let _ = g.remove(id);
                }
            });
        } else if delete && let Some(index) = self.state.cable.take() {
            self.actions
                .extend(self.open.remove_cable(&self.path, index));
        }
        if paste && let Some(part) = ui.data(|d| d.get_temp::<Graph>(clipboard_id())) {
            self.paste_at_pointer(ui, &part);
        }
    }

    /// Paste `part` with its first module under the pointer.
    fn paste_at_pointer(&mut self, ui: &Ui, part: &Graph) {
        let pointer = ui
            .input(|i| i.pointer.hover_pos())
            .map(|p| self.layout.to_graph(p));
        let first = part.modules.first().map(|m| m.position);
        let offset = match (pointer, first) {
            (Some(p), Some((x, y))) => vec2(p.x - x, p.y - y),
            _ => vec2(24.0, 24.0),
        };
        self.paste(part, offset);
    }

    /// Paste `part` moved by `offset`, and select the new modules.
    fn paste(&mut self, part: &Graph, offset: Vec2) {
        let action = paste_part(self.open, &self.path, part, offset, self.state);
        self.actions.extend(action);
    }
}

/// Give the action that pastes `part` into the graph at `path`, moved by
/// `offset`, and select the new modules.
pub(super) fn paste_part(
    open: OpenGraph<'_>,
    path: &[ModuleId],
    part: &Graph,
    offset: Vec2,
    state: &mut State,
) -> Option<Action> {
    let mut patch = open.patch.clone();
    let ids = patch
        .graph
        .graph_at_mut(path)?
        .paste(part, (offset.x, offset.y))
        .ok()?;
    state.selected = ids;
    state.cable = None;
    Some(Action::Synth(SynthAction::SetPatch(
        open.owner,
        Box::new(patch),
        "Paste modules".into(),
        None,
    )))
}
