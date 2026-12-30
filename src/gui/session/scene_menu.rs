//! The menu of a scene.

use eframe::egui::{RichText, Ui};

use super::line_items::{line_length_items, line_name_items, to_arrangement_items};
use super::scene_cell::Line;
use super::toolbar::learn_items;
use crate::controller::{GridPart, LearnTarget};
use crate::gui::actions::{Action, AskNameAction, SceneAction};
use crate::gui::menus;
use crate::gui::shortcuts::{KeyCommand, menu_button};

/// Show the menu of a line: the usual actions first, all others under "More". `window` gets the
/// scene whose settings window opens.
pub(super) fn scene_menu(
    ui: &mut Ui,
    line: Line<'_>,
    window: &mut Option<usize>,
    actions: &mut Vec<Action>,
) {
    let Line { scene, model, .. } = line;
    ui.label(RichText::new(format!("{} {}", scene + 1, model.name)).strong());
    let plays = line.controller.project().line_plays(scene);
    let launch = Action::Scene(SceneAction::Launch(scene));
    item(
        ui,
        true,
        ("Launch", Some(KeyCommand::Launch)),
        launch,
        actions,
    );
    let from_here = Action::Scene(SceneAction::PlayLines(Some(scene)));
    item(
        ui,
        plays,
        ("Play in order from here", None),
        from_here,
        actions,
    );
    ui.separator();
    look_items(ui, line, actions);
    ui.separator();
    place_items(ui, line, actions);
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
            *window = Some(scene);
            ui.close();
        }
        learn_items(
            ui,
            line.controller,
            LearnTarget::LaunchScene(scene),
            "MIDI learn: launch this scene",
            actions,
        );
    });
}

/// Show the items for the name, the length and the color of a line.
fn look_items(ui: &mut Ui, line: Line<'_>, actions: &mut Vec<Action>) {
    let scene = line.scene;
    ui.menu_button("Rename", |ui| {
        let name = |name: &str| Action::Scene(SceneAction::NameFromList(scene, name.to_owned()));
        line_name_items(ui, name, actions);
        ui.separator();
        if ui
            .add(menu_button("Other name…", KeyCommand::Rename))
            .clicked()
        {
            actions.push(AskNameAction::Scene(scene).into());
            ui.close();
        }
    });
    ui.menu_button("Length and repeats", |ui| {
        line_length_items(ui, line, actions);
    });
    ui.menu_button("Color", |ui| {
        menus::color_items(
            ui,
            line.model.color,
            "No color",
            |color| Action::Scene(SceneAction::Color(scene, color)),
            actions,
        );
    });
}

/// Show the items that copy, insert and move lines.
fn place_items(ui: &mut Ui, line: Line<'_>, actions: &mut Vec<Action>) {
    let scene = line.scene;
    let count = line.controller.project().scenes().len();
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
    item(ui, scene > 0, ("Move up", None), up, actions);
    let down = Action::Scene(SceneAction::Move(scene, scene + 1));
    item(ui, scene + 1 < count, ("Move down", None), down, actions);
}

/// Show a menu item that does `action` and closes the menu.
fn item(
    ui: &mut Ui,
    enabled: bool,
    (text, command): (&str, Option<KeyCommand>),
    action: Action,
    actions: &mut Vec<Action>,
) {
    if ui
        .add_enabled(enabled, menu_button(text, command))
        .clicked()
    {
        actions.push(action);
        ui.close();
    }
}
