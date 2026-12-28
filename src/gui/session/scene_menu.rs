//! The menu of a scene.

use eframe::egui::{Button, RichText, Ui};
use sounder_model::SceneModel;

use super::SessionUi;
use super::line_items::{line_length_items, line_name_items, to_arrangement_items};
use super::toolbar::learn_items;
use crate::controller::{Controller, GridPart, LearnTarget};
use crate::gui::actions::{Action, AskNameAction, SceneAction};
use crate::gui::menus;

/// Show the menu of a line: the usual actions first, all others under "More".
pub(super) fn scene_menu(
    ui: &mut Ui,
    controller: &Controller,
    scene: usize,
    model: &SceneModel,
    state: &mut SessionUi,
    actions: &mut Vec<Action>,
) {
    ui.label(RichText::new(format!("{} {}", scene + 1, model.name)).strong());
    let count = controller.project().scenes().len();
    let plays = controller.project().line_plays(scene);
    let launch = Action::Scene(SceneAction::Launch(scene));
    item(ui, true, "Launch", launch, actions);
    let from_here = Action::Scene(SceneAction::PlayLines(Some(scene)));
    item(ui, plays, "Play in order from here", from_here, actions);
    ui.separator();
    ui.menu_button("Rename", |ui| {
        let name = |name: &str| Action::Scene(SceneAction::NameFromList(scene, name.to_owned()));
        line_name_items(ui, name, actions);
        ui.separator();
        if ui.button("Other name…").clicked() {
            actions.push(AskNameAction::Scene(scene).into());
            ui.close();
        }
    });
    ui.menu_button("Length and repeats", |ui| {
        line_length_items(ui, controller, scene, model, actions);
    });
    ui.menu_button("Color", |ui| {
        menus::color_items(
            ui,
            model.color,
            "No color",
            |color| Action::Scene(SceneAction::Color(scene, color)),
            actions,
        );
    });
    ui.separator();
    if ui.button("Duplicate").clicked() {
        actions.push(SceneAction::Duplicate(scene).into());
        ui.close();
    }
    for (text, at) in [("Insert above", scene), ("Insert below", scene + 1)] {
        ui.menu_button(text, |ui| {
            let insert = |name: &str| Action::Scene(SceneAction::InsertNamed(at, name.to_owned()));
            line_name_items(ui, insert, actions);
            ui.separator();
            if ui.button("Without a name").clicked() {
                actions.push(SceneAction::Insert(at).into());
                ui.close();
            }
        });
    }
    let up = Action::Scene(SceneAction::Move(scene, scene.saturating_sub(1)));
    item(ui, scene > 0, "Move up", up, actions);
    let down = Action::Scene(SceneAction::Move(scene, scene + 1));
    item(ui, scene + 1 < count, "Move down", down, actions);
    ui.separator();
    to_arrangement_items(ui, plays, &GridPart::Lines(vec![scene]), actions);
    ui.separator();
    if ui.button("Delete").clicked() {
        actions.push(SceneAction::Remove(scene).into());
        ui.close();
    }
    ui.menu_button("More", |ui| {
        if ui
            .button("Tempo, time signature and follow action…")
            .clicked()
        {
            state.scene_window = Some(scene);
            ui.close();
        }
        learn_items(
            ui,
            controller,
            LearnTarget::LaunchScene(scene),
            "MIDI learn: launch this scene",
            actions,
        );
    });
}

/// Show a menu item that does `action` and closes the menu.
fn item(ui: &mut Ui, enabled: bool, text: &str, action: Action, actions: &mut Vec<Action>) {
    if ui.add_enabled(enabled, Button::new(text)).clicked() {
        actions.push(action);
        ui.close();
    }
}
