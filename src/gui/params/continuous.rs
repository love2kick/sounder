//! The knob of a continuous parameter, its text field and the wheel.

use std::time::Duration;

use eframe::egui::{self, Key, Response, TextEdit, Ui};
use sounder_ui::knob::{self, KNOB_CELL, KnobText};
use sounder_ui::{snap, wheel};

use super::cell::cell;
use super::control::Control;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::{knob_routes, mod_card};

/// The time in seconds after a click before the text field opens. A second
/// click in this time is a double click (reset) instead.
const TYPE_DELAY: f64 = 0.3;

/// Show the knob of a continuous parameter, or its text field while the user types.
pub(super) fn continuous(
    ui: &mut Ui,
    control: &Control<'_>,
    action: &impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) -> Response {
    let Control {
        info, value, look, ..
    } = control;
    if let Some(text) = ui.data(|d| d.get_temp::<String>(control.id.with("text"))) {
        return text_field(ui, control, text, action, actions);
    }
    let position = info.to_normalized(*value);
    // A drag with Shift shows its fine steps.
    let is_fine = control.id.with("fine");
    let fine = ui.data(|d| d.get_temp(is_fine)).unwrap_or(false);
    let response = knob::knob_scaled(
        ui,
        look.scale,
        position,
        &KnobText {
            name: &control.name,
            value: &info.short_text(*value, fine),
            mark: &control.mark,
        },
        info.min < 0.0 && (info.min + info.max).abs() < f32::EPSILON,
        &look.style,
    );
    knob::ticks(ui, response.rect, position, info, &look.style);
    let now = response.dragged() && ui.input(|i| i.modifiers.shift);
    if now != fine {
        ui.data_mut(|d| d.insert_temp(is_fine, now));
    }
    pointer(ui, control, &response, action, actions);
    open_text_field(ui, control);
    response.hint_with(|| {
        format!(
            "{}: {}\n{}Drag up or down{}, Shift for fine steps, \
             Ctrl to go from mark to mark. Click to type a value. \
             Double-click: default value. Right-click: more.",
            info.name,
            info.format(*value),
            knob_routes::tooltip(&control.routes, position, &|at| info
                .format(info.from_normalized(at))),
            wheel_hint(ui.ctx())
        )
    })
}

/// Show the field in which the user types a value. Enter sets the value.
fn text_field(
    ui: &mut Ui,
    control: &Control<'_>,
    mut text: String,
    action: &impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) -> Response {
    let id = control.id;
    let size = KNOB_CELL * control.look.scale;
    cell(ui, size, &control.name, |ui| {
        let response = ui.add(
            TextEdit::singleline(&mut text)
                .id(id.with("edit"))
                .desired_width(size.x - 4.0),
        );
        if !response.has_focus() && !response.lost_focus() {
            response.request_focus();
        }
        if response.lost_focus() {
            ui.data_mut(|d| d.remove::<String>(id.with("text")));
            // The text has rounded digits: Enter without an edit keeps the exact value.
            if ui.input(|i| i.key_pressed(Key::Enter))
                && text != control.info.format(control.value)
                && let Some(typed) = control.info.parse(&text)
            {
                actions.push(action(typed));
            }
        } else {
            ui.data_mut(|d| d.insert_temp(id.with("text"), text));
        }
        response
    })
}

/// Do the wheel, the double click, the drag and the click on a knob.
fn pointer(
    ui: &Ui,
    control: &Control<'_>,
    response: &Response,
    action: &impl Fn(f32) -> Action,
    actions: &mut Vec<Action>,
) {
    let Control {
        id, info, value, ..
    } = *control;
    let pending = id.with("pending click");
    let depth = mod_card::takes_drag(ui, id, &control.routes);
    // The depth of a modulation takes the mouse: the value stays.
    let turned = (!depth).then(|| snap::turned(ui, response, id, info, value));
    let turned = turned.flatten();
    if depth || turned.is_some() {
        ui.data_mut(|d| d.remove::<f64>(pending));
        actions.extend(turned.map(action));
    } else if response.double_clicked() {
        ui.data_mut(|d| d.remove::<f64>(pending));
        actions.push(action(info.default));
    } else if response.dragged() {
        actions.extend(snap::dragged(ui, response, id, info, value).map(action));
    } else if response.clicked() {
        let now = ui.input(|i| i.time);
        ui.data_mut(|d| d.insert_temp(pending, now));
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(TYPE_DELAY));
    }
}

/// Open the text field after a single click without a second click.
fn open_text_field(ui: &Ui, control: &Control<'_>) {
    let pending = control.id.with("pending click");
    let Some(time) = ui.data(|d| d.get_temp::<f64>(pending)) else {
        return;
    };
    if ui.input(|i| i.time) - time >= TYPE_DELAY {
        let text = control.info.format(control.value);
        ui.data_mut(|d| {
            d.remove::<f64>(pending);
            d.insert_temp(control.id.with("text"), text);
        });
    } else {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(TYPE_DELAY));
    }
}

/// Give the words about the wheel for the hint of a knob, or an empty text while the
/// wheel does not turn knobs.
pub fn wheel_hint(ctx: &egui::Context) -> &'static str {
    if wheel::is_on(ctx) {
        " or turn the wheel"
    } else {
        ""
    }
}
