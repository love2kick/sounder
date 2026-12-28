//! The knob of a continuous parameter, its text field and the wheel.

use std::time::Duration;

use eframe::egui::{self, Id, Key, Response, TextEdit, Ui};
use sounder_dsp::{ParamInfo, Unit};
use sounder_ui::knob::{self, KNOB_CELL, KnobText};
use sounder_ui::wheel;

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
    let response = knob::knob_scaled(
        ui,
        look.scale,
        position,
        &KnobText {
            name: &control.name,
            value: &info.format(*value),
            mark: &control.mark,
        },
        info.min < 0.0 && (info.min + info.max).abs() < f32::EPSILON,
        &look.style,
    );
    pointer(ui, control, &response, action, actions);
    open_text_field(ui, control);
    response.hint_with(|| {
        format!(
            "{}: {}\n{}Drag up or down{}, Shift for fine steps. Click to type a value. \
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
            if ui.input(|i| i.key_pressed(Key::Enter))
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
    let turned = (!depth).then(|| turned(ui, response, id, info, value));
    let turned = turned.flatten();
    if depth || turned.is_some() {
        ui.data_mut(|d| d.remove::<f64>(pending));
        actions.extend(turned.map(action));
    } else if response.double_clicked() {
        ui.data_mut(|d| d.remove::<f64>(pending));
        actions.push(action(info.default));
    } else if response.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let delta = knob::drag_delta(response, fine);
        if delta != 0.0 {
            let position = info.to_normalized(value);
            actions.push(action(info.from_normalized(position + delta)));
        }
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

/// Give the new value of a parameter after a turn of the wheel on its control, or
/// `None`. A parameter with whole values moves by at least 1 for each step.
pub fn turned(ui: &Ui, response: &Response, id: Id, info: &ParamInfo, value: f32) -> Option<f32> {
    let whole = matches!(info.unit, Unit::Integer | Unit::Semitones | Unit::Note);
    let new = if whole || !info.steps.is_empty() {
        let step = ((info.max - info.min) * wheel::STEP).round().max(1.0);
        match wheel::turn_steps(ui, response, id) {
            0 => return None,
            steps => info.clamp(value.round() + steps as f32 * step),
        }
    } else {
        match wheel::turn(ui, response, id) {
            0.0 => return None,
            turned => info.from_normalized((info.to_normalized(value) + turned).clamp(0.0, 1.0)),
        }
    };
    (new != value).then_some(new)
}
