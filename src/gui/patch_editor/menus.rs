//! The context menus of the graph.

use eframe::egui::{self, Key, Pos2, RichText, TextEdit, Ui, vec2};
use sounder_patch::library::Category;
use sounder_patch::model::Graph;
use sounder_patch::{ModuleId, ModuleKind, PatchKind};

use super::interact::paste_part;
use super::{Hit, OpenGraph, State, clipboard_id};
use crate::gui::actions::Action;
use crate::gui::shortcuts::{KeyCommand, menu_button};

/// Show the right-click menu of the graph at `place` (graph points) for `target`.
pub(super) fn context_menu(
    ui: &mut Ui,
    open: OpenGraph<'_>,
    state: &mut State,
    (place, target): (Pos2, Option<Hit>),
    actions: &mut Vec<Action>,
) {
    let path = state.path.clone();
    match target {
        Some(Hit::Cable(index)) => {
            if ui.button("Remove cable").clicked() {
                actions.extend(open.remove_cable(&path, index));
                ui.close();
            }
        }
        Some(Hit::Input(id, port)) => {
            if ui.button("Remove the cables of this input").clicked() {
                actions.extend(open.edit(&path, "Disconnect", |g| {
                    g.disconnect(id, port, None);
                }));
                ui.close();
            }
        }
        Some(Hit::Module(id) | Hit::Output(id, _)) => module_items(ui, open, state, id, actions),
        None => {
            add_menu(ui, open, state, place, actions);
            let clipboard = ui.data(|d| d.get_temp::<Graph>(clipboard_id()));
            if let Some(part) = clipboard
                && ui.add(menu_button("Paste", KeyCommand::Paste)).clicked()
            {
                let first = part.modules.first().map_or((0.0, 0.0), |m| m.position);
                let offset = vec2(place.x - first.0, place.y - first.1);
                actions.extend(paste_part(open, &path, &part, offset, state));
                ui.close();
            }
        }
    }
}

/// Show the menu items of module `id`: open, duplicate and remove.
fn module_items(
    ui: &mut Ui,
    open: OpenGraph<'_>,
    state: &mut State,
    id: ModuleId,
    actions: &mut Vec<Action>,
) {
    let path = state.path.clone();
    let Some(module) = open.graph.module(id) else {
        return;
    };
    ui.label(RichText::new(module.title()).strong());
    if module.sub.is_some() && ui.button("Open the sub-patch").clicked() {
        state.open_sub_patch(id);
        ui.close();
    }
    if ui
        .add(menu_button("Duplicate", KeyCommand::Duplicate))
        .clicked()
    {
        let ids = if state.selected.contains(&id) {
            state.selected.clone()
        } else {
            vec![id]
        };
        let part = open.graph.extract(&ids);
        actions.extend(paste_part(open, &path, &part, vec2(24.0, 24.0), state));
        ui.close();
    }
    // Delete removes all selected modules, this entry only this one.
    let others = state.selected.contains(&id) && state.selected.len() > 1;
    let key = (!others).then_some(KeyCommand::Delete);
    if ui.add(menu_button("Remove", key)).clicked() {
        actions.extend(open.edit(&path, "Remove module", |g| {
            let _ = g.remove(id);
        }));
        state.selected.retain(|s| *s != id);
        ui.close();
    }
}

/// Show the menu of the module kinds with a search field. A click adds a
/// module of the kind at `place` (graph points) of the open graph.
pub(super) fn add_menu(
    ui: &mut Ui,
    open: OpenGraph<'_>,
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
    let kinds = Kinds {
        effect: open.patch.kind == PatchKind::Effect,
        top: state.path.is_empty(),
    };
    let chosen = if query.is_empty() {
        kinds.categories(ui)
    } else {
        kinds.found(ui, &query, &search)
    };
    if let Some(kind) = chosen {
        let path = state.path.clone();
        let mut new = None;
        actions.extend(open.edit(&path, "Add module", |g| {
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

/// The module kinds that the open graph can have.
struct Kinds {
    /// The patch is an effect: it has no voices.
    effect: bool,
    /// The open graph is the top graph: it has no ports of a sub-patch.
    top: bool,
}

impl Kinds {
    /// Tell if the open graph can have a module of `kind`.
    fn allow(&self, kind: ModuleKind) -> bool {
        !(self.effect && matches!(kind, ModuleKind::VoiceIn | ModuleKind::MpeIn))
            && (!self.top || !matches!(kind, ModuleKind::SubIn | ModuleKind::SubOut))
    }

    /// Show the button of `kind`. Tell if the person clicked it.
    fn button(&self, ui: &mut Ui, kind: ModuleKind, text: String) -> bool {
        ui.add_enabled(self.allow(kind), egui::Button::new(text))
            .clicked()
    }

    /// Show a menu for each category. Give the chosen kind.
    fn categories(&self, ui: &mut Ui) -> Option<ModuleKind> {
        let mut chosen = None;
        for category in categories() {
            ui.menu_button(category.name(), |ui| {
                let kinds = ModuleKind::ALL.into_iter();
                for kind in kinds.filter(|k| k.category() == category) {
                    if self.button(ui, kind, kind.name().to_owned()) {
                        chosen = Some(kind);
                    }
                }
            });
        }
        chosen
    }

    /// Show the kinds that `query` finds. Enter in the field `search` takes the first one.
    /// Give the chosen kind.
    fn found(&self, ui: &mut Ui, query: &str, search: &egui::Response) -> Option<ModuleKind> {
        let mut chosen = None;
        let matches: Vec<ModuleKind> = ModuleKind::ALL
            .into_iter()
            .filter(|k| {
                k.name().to_lowercase().contains(query)
                    || k.label().contains(query)
                    || k.category().name().to_lowercase().contains(query)
            })
            .collect();
        if matches.is_empty() {
            ui.weak("No module");
        }
        for kind in matches {
            let text = format!("{} · {}", kind.name(), kind.category().name());
            if self.button(ui, kind, text) {
                chosen = Some(kind);
            }
        }
        if search.lost_focus()
            && ui.input(|i| i.key_pressed(Key::Enter))
            && let Some(first) = ModuleKind::ALL
                .into_iter()
                .find(|k| self.allow(*k) && k.name().to_lowercase().contains(query))
        {
            chosen = Some(first);
        }
        chosen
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
