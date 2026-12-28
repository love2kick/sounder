//! The menu of a parameter with steps.

use eframe::egui::{AtomExt, ComboBox, Response, Ui};

use super::cell::cell;
use super::control::Control;
use super::step_text::{fit_step_text, step_font_size, step_text_width};
use crate::gui::actions::Action;
use crate::gui::info::Hint;

/// Show the menu of a stepped parameter in its knob cell. A bare look has no name.
pub(super) fn stepped(
    ui: &mut Ui,
    control: &Control<'_>,
    action: &impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) -> Response {
    let Control {
        info, value, mark, ..
    } = control;
    let mut step = *value as usize;
    let name = if control.look.bare { "" } else { &control.name };
    let label = if mark.is_empty() || name.is_empty() {
        name.to_owned()
    } else {
        format!("{name} · {mark}")
    };
    cell(ui, control.size, &label, |ui| {
        let width = control.size.x - 4.0;
        // The own area keeps the width: a cut name does not make the menu wider.
        ui.scope(|ui| {
            ui.set_max_width(width);
            let text_width = step_text_width(ui, width);
            let font_size = step_font_size(ui, info.steps, text_width);
            let text = fit_step_text(ui, &info.format(*value), text_width, font_size);
            ComboBox::from_id_salt(control.id)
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
                .hint(format!("{}: {}", info.name, info.format(*value)))
        })
        .inner
    })
}
