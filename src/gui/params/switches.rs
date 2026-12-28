//! The switches of a parameter with few steps, for the skins that show them.

use eframe::egui::{Button, Color32, FontId, Response, Ui, Vec2, vec2};
use sounder_dsp::ParamInfo;

use super::cell::cell;
use super::control::Control;
use super::step_text::{SMALLEST_STEP_FONT, fit_step_text, step_font_size, step_font_sizes};
use crate::gui::actions::Action;
use crate::gui::info::Hint;

/// The most steps that a skin with switches shows as switches.
const MAX_SWITCHES: usize = 4;

/// Give the width of one switch of `info` in a cell of `size`: two steps
/// one above the other, three or four in two columns.
fn switch_width(info: &ParamInfo, size: Vec2) -> (usize, f32) {
    let columns = if info.steps.len() <= 2 { 1 } else { 2 };
    (columns, (size.x - 6.0) / columns as f32 - 1.0)
}

/// Tell if the steps of `info` show as switches in a cell of `size`: 4 or
/// fewer steps whose names fit their switch at the smallest font size.
pub(super) fn switches_fit(ui: &Ui, info: &ParamInfo, size: Vec2) -> bool {
    let (_, width) = switch_width(info, size);
    let font = FontId::proportional(SMALLEST_STEP_FONT);
    info.steps.len() <= MAX_SWITCHES
        && info.steps.iter().all(|step| {
            let galley =
                ui.painter()
                    .layout_no_wrap((*step).to_owned(), font.clone(), Color32::WHITE);
            galley.size().x <= width - 4.0
        })
}

/// Show a step parameter as switches (see [`switch_width`]). A click
/// selects a step.
pub(super) fn switches(
    ui: &mut Ui,
    control: &Control<'_>,
    action: &impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) -> Response {
    let (info, size) = (control.info, control.size);
    let step = control.value.max(0.0).round() as usize;
    let (columns, width) = switch_width(info, size);
    let font_size = step_font_size(ui, info.steps, width - 2.0);
    let height = step_font_sizes(ui)[0] + 2.0;
    cell(ui, size, &control.name, |ui| {
        let spacing = ui.spacing_mut();
        spacing.item_spacing = vec2(2.0, 1.0);
        spacing.button_padding = vec2(1.0, 0.0);
        spacing.interact_size.y = height;
        let mut all: Option<Response> = None;
        for (row, names) in info.steps.chunks(columns).enumerate() {
            ui.horizontal(|ui| {
                ui.add_space(2.0);
                for (column, step_name) in names.iter().enumerate() {
                    let n = row * columns + column;
                    let text = fit_step_text(ui, step_name, width - 2.0, font_size);
                    let response = ui
                        .add_sized([width, height], Button::selectable(n == step, text))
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
