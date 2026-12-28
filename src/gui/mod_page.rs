//! The Mod page of a synth panel: the route list ([`route_list`]) and the editors of the kit
//! modulators ([`modulators`]): the drawn LFOs with a snap grid, the DAHDSR envelopes
//! and the performer lanes. An instrument without a Mod page shows them in a section ([`section`]).

use eframe::egui::{self, RichText, Ui};
use sounder_modkit::EnvDef;
use sounder_modkit::lfo::LfoDef;
use sounder_modkit::performer::LaneDef;
use sounder_modkit::source::{MAX_ENVELOPES, MAX_LANES, MAX_LFOS};

use self::env_editor::env_editor;
use self::lane_editor::lane_editor;
use self::lfo_editor::lfo_editor;
use self::route_list::route_list;
use super::actions::Action;
use super::mod_kit::{Editor, KitView, editor_id};
use super::source_rail;

mod editor_parts;
mod env_editor;
mod lane_editor;
mod lfo_editor;
mod route_list;

/// Show the Mod page: the route list and the editors of the LFOs, envelopes
/// and lanes of the Mod kit. The source rail is at its left.
pub fn mod_page(ui: &mut Ui, kit: &KitView<'_>, actions: &mut Vec<Action>) {
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new("Routes").small().strong());
            route_list(ui, kit, actions);
        });
        ui.separator();
        ui.vertical(|ui| {
            ui.label(RichText::new("LFOs, envelopes and lanes").small().strong());
            modulators(ui, kit, actions);
        });
    });
}

/// Show the Mod kit section of a plugin panel: the source rail, the route
/// list and the modulator editors, in a section that the user can close.
pub fn section(ui: &mut Ui, view: &KitView<'_>, actions: &mut Vec<Action>) {
    let routes = view.mods().routes.len();
    egui::CollapsingHeader::new(format!("Mod kit · {routes} routes"))
        .id_salt(("kit section", view.owner))
        .default_open(routes > 0)
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                source_rail::source_rail(ui, view, 240.0, actions);
                ui.vertical(|ui| route_list(ui, view, actions));
                ui.separator();
                ui.vertical(|ui| modulators(ui, view, actions));
            });
        });
}

/// Show the editors of the kit modulators: a tab for each LFO, envelope and
/// lane of the patch, buttons for new ones and the editor of the selected tab.
pub fn modulators(ui: &mut Ui, view: &KitView<'_>, actions: &mut Vec<Action>) {
    let kit = view.place.kit;
    let mods = view.mods();
    let id = editor_id(view.owner);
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
            ui.weak("Add an LFO, an envelope or a lane. A route from the rail adds them too.");
        }
    }
}
