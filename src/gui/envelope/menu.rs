//! The context menu of a lane: ramps, shapes, and the scale and the stretch of the points.

use eframe::egui::containers::menu::{MenuConfig, SubMenuButton};
use eframe::egui::{self, PopupCloseBehavior, Ui};

use super::{LaneEdit, LaneState};
use crate::controller::{AutomationShape, ScaleFrom, ShapeEdit};
use crate::gui::actions::{Action, AutomationAction};
use crate::gui::info::Hint;

/// The factors of the menu for the values of the selected points.
const SCALE_FACTORS: [(&str, f32); 6] = [
    ("25 %", 0.25),
    ("50 %", 0.5),
    ("75 %", 0.75),
    ("125 %", 1.25),
    ("150 %", 1.5),
    ("200 %", 2.0),
];

/// The factors of the menu for the time of the selected points.
const TIME_FACTORS: [(&str, f64); 5] = [
    ("× 0.5", 0.5),
    ("× 0.667", 2.0 / 3.0),
    ("× 0.75", 0.75),
    ("× 1.5", 1.5),
    ("× 2", 2.0),
];

/// The context menu of a lane: the ramps, the shapes, the scale and the stretch.
pub(super) fn lane_menu(
    ui: &mut Ui,
    lane: &LaneEdit<'_>,
    state: &mut LaneState,
    actions: &mut Vec<Action>,
) {
    let (owner, target) = (lane.owner, lane.target);
    let range = state.range_of(owner, target);
    let quarter = f64::from(sounder_core::time::TICKS_PER_QUARTER);
    for (shape, hint) in [
        (
            AutomationShape::RampUp,
            "Fade in: one line from the low to the high value over the selected range",
        ),
        (
            AutomationShape::RampDown,
            "Fade out: one line from the high to the low value over the selected range",
        ),
    ] {
        let item = ui.add_enabled(range.is_some(), egui::Button::new(shape.name()));
        if item.clicked()
            && let Some(range) = range
        {
            // The indexes of the points change. The range stays for the next shape.
            state.selection = None;
            let edit = ShapeEdit {
                shape,
                range,
                cycle: quarter,
                values: None,
            };
            actions.push(AutomationAction::WriteShape(owner, target, edit).into());
            ui.close();
        }
        item.hint(hint).why(format!(
            "{}: select a range first (Shift+drag on the lane)",
            shape.name()
        ));
    }
    ui.add_enabled_ui(range.is_some(), |ui| {
        ui.menu_button("Shape", |ui| {
            let Some(range) = range else {
                return;
            };
            if let Some((low, high)) = (lane.shape_values)(range) {
                let (low, high) = (lane.scale.format(low), lane.scale.format(high));
                ui.label(format!("{low} to {high}"))
                    .hint("The values of the shape: the lowest and the highest value of the range");
            }
            for shape in AutomationShape::ALL.into_iter().filter(|s| s.repeats()) {
                let cycle = lane.cycle.unwrap_or(quarter);
                let hint = format!(
                    "One cycle is one step of the Snap: {} beats",
                    ((cycle / quarter) * 1_000.0).round() / 1_000.0
                );
                if ui.button(shape.name()).hint(hint).clicked() {
                    // The indexes of the points change. The range stays for the next shape.
                    state.selection = None;
                    let edit = ShapeEdit {
                        shape,
                        range,
                        cycle,
                        values: None,
                    };
                    actions.push(AutomationAction::WriteShape(owner, target, edit).into());
                    ui.close();
                }
            }
        });
    })
    .response
    .why("Shape: select a range first (Shift+drag on the lane)");
    points_menu(ui, lane, state, actions);
}

/// The menu parts that change the selected points, or the points inside the
/// range if no point is selected.
fn points_menu(ui: &mut Ui, lane: &LaneEdit<'_>, state: &mut LaneState, actions: &mut Vec<Action>) {
    let (owner, target) = (lane.owner, lane.target);
    let mut indexes = state.selected(owner, target).to_vec();
    if indexes.is_empty()
        && let Some((start, end)) = state.range_of(owner, target)
    {
        // The points on the edges keep the values outside the range.
        indexes = (0..lane.points.len())
            .filter(|&i| lane.points[i].tick > start && lane.points[i].tick < end)
            .collect();
    }
    let why = "Select two or more points first (Shift+drag on the lane, or Ctrl+click)";
    let enabled = indexes.len() > 1;
    ui.add_enabled_ui(enabled, |ui| {
        // A click on "From" keeps the menu open.
        let stays = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
        let menu = SubMenuButton::new("Scale the values").config(stays);
        menu.ui(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("From");
                for (from, name) in [
                    (ScaleFrom::Top, "Top"),
                    (ScaleFrom::Middle, "Middle"),
                    (ScaleFrom::Bottom, "Bottom"),
                ] {
                    ui.selectable_value(&mut state.scale_from, from, name)
                        .hint("The value that stays the same");
                }
            });
            for (text, factor) in SCALE_FACTORS {
                if ui.button(text).clicked() {
                    let from = state.scale_from;
                    let indexes = indexes.clone();
                    actions.push(Action::Automation(AutomationAction::ScalePoints(
                        owner, target, indexes, factor, from,
                    )));
                    ui.close();
                }
            }
        });
    })
    .response
    .why(why);
    ui.add_enabled_ui(enabled, |ui| {
        ui.menu_button("Stretch the points", |ui| {
            for (text, factor) in TIME_FACTORS {
                if ui
                    .button(text)
                    .hint("The first point stays. The points replace the points that they cover.")
                    .clicked()
                {
                    // The indexes and the range do not fit the new points.
                    state.clear();
                    let indexes = indexes.clone();
                    actions.push(Action::Automation(AutomationAction::StretchPoints(
                        owner, target, indexes, factor,
                    )));
                    ui.close();
                }
            }
        });
    })
    .response
    .why(why);
}
