//! The context menus of the graph.

use eframe::egui::{self, Key, Pos2, RichText, TextEdit, Ui, Vec2, vec2};
use sounder_patch::library::Category;
use sounder_patch::model::Graph;
use sounder_patch::{ModuleKind, Patch, PatchKind};

use super::interact::paste_part;
use super::{Hit, State, clipboard_id, edit_graph};
use crate::controller::PatchOwner;
use crate::gui::actions::Action;

/// Show the right-click menu of the graph at `place` (graph points) for `target`.
#[expect(
    clippy::too_many_arguments,
    reason = "the menu needs the patch, its open level, the state and the place"
)]
pub(super) fn context_menu(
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
pub(super) fn add_menu(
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
