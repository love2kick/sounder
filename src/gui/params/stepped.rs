//! A parameter with steps: a menu or switches.

use eframe::egui::{self, AtomExt, ComboBox, Id, Response, Ui};
use sounder_dsp::ParamInfo;

use super::cell::cell;
use super::step_text::{
    SMALLEST_STEP_FONT, fit_step_text, step_font_size, step_font_sizes, step_text_width,
};
use crate::gui::actions::Action;
use crate::gui::info::Hint;

/// Show the menu of a stepped parameter in a knob cell of `size`.
#[expect(
    clippy::too_many_arguments,
    reason = "one menu needs the parameter, its texts, its value and its action"
)]
pub(super) fn stepped(
    ui: &mut Ui,
    id: Id,
    info: &ParamInfo,
    name: &str,
    mark: &str,
    size: egui::Vec2,
    value: f32,
    action: &impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) -> Response {
    let mut step = value as usize;
    let label = if mark.is_empty() || name.is_empty() {
        name.to_owned()
    } else {
        format!("{name} · {mark}")
    };
    cell(ui, size, &label, |ui| {
        let width = size.x - 4.0;
        // The own area keeps the width: a cut name does not make the menu wider.
        ui.scope(|ui| {
            ui.set_max_width(width);
            let text_width = step_text_width(ui, width);
            let font_size = step_font_size(ui, info.steps, text_width);
            let text = fit_step_text(ui, &info.format(value), text_width, font_size);
            ComboBox::from_id_salt(id)
                .width(width)
                .truncate()
                .selected_text(text.atom_shrink(true))
                .show_ui(ui, |ui| {
                    for (n, step_name) in info.steps.iter().enumerate() {
                        if ui.selectable_value(&mut step, n, *step_name).changed() {
                            actions.push(action(n as f32));
                        }
                    }
                })
                .response
                // The hover text is also the name of the menu for screen readers
                // and the window tools: it must be there in each frame.
                .hint(format!("{}: {}", info.name, info.format(value)))
        })
        .inner
    })
}

/// The most steps that a skin with switches shows as switches.
const MAX_SWITCHES: usize = 4;

/// Give the width of one switch of `info` in a cell of `size`: two steps
/// one above the other, three or four in two columns.
fn switch_width(info: &ParamInfo, size: egui::Vec2) -> (usize, f32) {
    let columns = if info.steps.len() <= 2 { 1 } else { 2 };
    (columns, (size.x - 6.0) / columns as f32 - 1.0)
}

/// Tell if the steps of `info` show as switches in a cell of `size`: 4 or
/// fewer steps whose names fit their switch at the smallest font size.
pub(super) fn switches_fit(ui: &Ui, info: &ParamInfo, size: egui::Vec2) -> bool {
    let (_, width) = switch_width(info, size);
    let font = egui::FontId::proportional(SMALLEST_STEP_FONT);
    info.steps.len() <= MAX_SWITCHES
        && info.steps.iter().all(|step| {
            let galley =
                ui.painter()
                    .layout_no_wrap((*step).to_owned(), font.clone(), egui::Color32::WHITE);
            galley.size().x <= width - 4.0
        })
}

/// Show a step parameter as switches (see [`switch_width`]). A click
/// selects a step.
pub(super) fn switches(
    ui: &mut Ui,
    info: &ParamInfo,
    name: &str,
    size: egui::Vec2,
    value: f32,
    action: &impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) -> Response {
    let step = value.max(0.0).round() as usize;
    let (columns, width) = switch_width(info, size);
    let font_size = step_font_size(ui, info.steps, width - 2.0);
    let height = step_font_sizes(ui)[0] + 2.0;
    cell(ui, size, name, |ui| {
        let spacing = ui.spacing_mut();
        spacing.item_spacing = egui::vec2(2.0, 1.0);
        spacing.button_padding = egui::vec2(1.0, 0.0);
        spacing.interact_size.y = height;
        let mut all: Option<Response> = None;
        for (row, names) in info.steps.chunks(columns).enumerate() {
            ui.horizontal(|ui| {
                ui.add_space(2.0);
                for (column, step_name) in names.iter().enumerate() {
                    let n = row * columns + column;
                    let text = fit_step_text(ui, step_name, width - 2.0, font_size);
                    let response = ui
                        .add_sized([width, height], egui::Button::selectable(n == step, text))
                        .hint(format!("{}: {step_name}", info.name));
                    if response.clicked() && n != step {
                        actions.push(action(n as f32));
                    }
                    all = Some(match all.take() {
                        Some(all) => all | response,
                        None => response,
                    });
                }
            });
        }
        all.expect("a step parameter has steps")
    })
}
