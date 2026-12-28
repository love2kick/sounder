//! Menu items for a line: its length, its repeats, its name and its copy in the arrangement.

use eframe::egui::{Button, Ui};

use super::cell_text::bars_text;
use super::scene_cell::Line;
use crate::controller::{ArrangePlace, GridPart};
use crate::gui::actions::{Action, AskNameAction, SceneAction};
use crate::gui::info::Hint;

/// The lengths in bars that the menus of a line and of a clip show.
pub(super) const LENGTHS: [u32; 6] = [1, 2, 4, 8, 16, 32];

/// The numbers of repeats that the menu of a line shows.
const REPEATS: [u32; 5] = [1, 2, 3, 4, 8];

/// Show the lengths of a line: the longest clip, or a number of bars.
pub(super) fn line_length_items(ui: &mut Ui, line: Line<'_>, actions: &mut Vec<Action>) {
    let Line {
        controller,
        scene,
        model,
    } = line;
    let fixed = model.fixed_bars();
    let auto = if fixed.is_none() {
        let now = f64::from(controller.line_bars(scene));
        format!("Longest clip (now {})", bars_text(now, 4))
    } else {
        "Longest clip".to_owned()
    };
    let mut item = |ui: &mut Ui, text: String, bars: Option<u32>| {
        if ui.radio(fixed == bars, text).clicked() {
            actions.push(SceneAction::Bars(scene, bars).into());
            ui.close();
        }
    };
    item(ui, auto, None);
    // A length from the console or an agent that is not in the list.
    let other = fixed.filter(|bars| !LENGTHS.contains(bars));
    for bars in LENGTHS.into_iter().chain(other) {
        item(ui, bars_text(f64::from(bars), 4), Some(bars));
    }
    ui.separator();
    ui.weak("New clips and recordings get this length.");
    ui.weak("It cuts no clip.");
    ui.separator();
    ui.label("Repeats in order and in the song");
    line_repeat_items(ui, line, actions);
}

/// Show the numbers of repeats of a line in one row.
fn line_repeat_items(ui: &mut Ui, line: Line<'_>, actions: &mut Vec<Action>) {
    let Line { scene, model, .. } = line;
    let now = model.repeat_count();
    let other = Some(now).filter(|n| !REPEATS.contains(n));
    ui.horizontal(|ui| {
        for repeats in REPEATS.into_iter().chain(other) {
            if ui
                .selectable_label(now == repeats, format!("×{repeats}"))
                .clicked()
            {
                actions.push(SceneAction::Repeats(scene, repeats).into());
                ui.close();
            }
        }
    });
}

/// Show the names for a line, each with the action that `action` gives.
pub(super) fn line_name_items(
    ui: &mut Ui,
    action: impl Fn(&str) -> Action,
    actions: &mut Vec<Action>,
) {
    for name in sounder_model::LINE_NAMES {
        if ui.button(name).clicked() {
            actions.push(action(name));
            ui.close();
        }
    }
}

/// Show the names for a new line at the end of the lines, in the first free row.
pub(super) fn new_line_items(ui: &mut Ui, scene: usize, actions: &mut Vec<Action>) {
    let insert = |name: &str| Action::Scene(SceneAction::InsertNamed(scene, name.to_owned()));
    line_name_items(ui, insert, actions);
    ui.separator();
    if ui.button("Other name…").clicked() {
        actions.push(SceneAction::AddUntil(scene + 1).into());
        actions.push(AskNameAction::Scene(scene).into());
        ui.close();
    }
}

/// Show the two menu items that copy a part of the grid into the arrangement.
pub(super) fn to_arrangement_items(
    ui: &mut Ui,
    enabled: bool,
    part: &GridPart,
    actions: &mut Vec<Action>,
) {
    let end = "Copy it to the end of the song, on its tracks. All values of the clips go along.";
    let head = "Copy it to the play head. It replaces the clips in its range.";
    for (text, hint, place) in [
        ("To the arrangement, at the end", end, ArrangePlace::End),
        (
            "To the arrangement, at the play head",
            head,
            ArrangePlace::PlayHead,
        ),
    ] {
        if ui
            .add_enabled(enabled, Button::new(text))
            .hint(hint)
            .clicked()
        {
            actions.push(SceneAction::ToArrangement(part.clone(), place).into());
            ui.close();
        }
    }
}
