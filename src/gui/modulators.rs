//! The modulator part of a device box: the output, the map mode and the targets.
//!
//! A modulator box shows its knobs and, to the right, a bar with the output
//! of the modulator, a "Map" button and the list of its targets. Each target
//! has an amount slider from -100 % to 100 % and a remove button. "Map"
//! starts the map mode: the knobs of the channel get a frame, and a click on
//! one makes it a target. The knobs that a modulator moves show a ring in the
//! color of the modulator (see [`rings`]).

use eframe::egui::{self, Button, Color32, Rect, RichText, Slider, Ui};
use sounder_engine::DeviceId;
use sounder_model::{DeviceModel, LearnTarget};

use super::actions::Action;
use crate::controller::{Controller, is_bipolar};
use crate::gui::info::Hint;

/// The width of the modulator part in points.
const WIDTH: f32 = 230.0;

/// The colors of the modulators, by device ID.
const COLORS: [Color32; 6] = [
    Color32::from_rgb(255, 160, 60),
    Color32::from_rgb(90, 200, 255),
    Color32::from_rgb(190, 120, 255),
    Color32::from_rgb(120, 220, 120),
    Color32::from_rgb(255, 110, 150),
    Color32::from_rgb(240, 220, 90),
];

/// Give the color of a modulator.
pub fn color(device: DeviceId) -> Color32 {
    COLORS[device.0 as usize % COLORS.len()]
}

/// Show the output, the map button and the targets of a modulator.
pub fn show(ui: &mut Ui, controller: &Controller, device: &DeviceModel, actions: &mut Vec<Action>) {
    let id = device.id;
    let mapping = controller.modulation_mapping() == Some(id);
    if !device.bypass && !controller.settings().playing {
        // The output moves also while the transport stops. While it plays,
        // the window draws at the play frame rate anyway. A moving output
        // draws 15 frames a second, a still one is read 4 times a second.
        let output = controller.modulator_output(id).unwrap_or(0.0);
        let key = egui::Id::unique(("modulator-output", id));
        let moved = ui.ctx().data_mut(|data| {
            let before = data.get_temp::<f32>(key);
            data.insert_temp(key, output);
            before.is_none_or(|before| (before - output).abs() > 1e-4)
        });
        let wait = if moved { 66 } else { 250 };
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(wait));
    }
    ui.vertical(|ui| {
        ui.set_width(WIDTH);
        ui.horizontal(|ui| {
            let output = controller.modulator_output(id).unwrap_or(0.0);
            output_bar(ui, output, is_bipolar(device), color(id));
            let text = RichText::new(if mapping { "Mapping…" } else { "Map" });
            if ui
                .add(Button::new(text).selected(mapping))
                .hint(if mapping {
                    "Click a knob of this track to move it with the modulator. \
                     Click here or press Esc to stop."
                } else {
                    "Click, then click a knob of this track: the modulator moves it."
                })
                .clicked()
            {
                actions.push(Action::ModulationMap((!mapping).then_some(id)));
            }
            if mapping && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                actions.push(Action::ModulationMap(None));
            }
        });
        if device.modulation.is_empty() {
            ui.weak("No targets. Click Map, then a knob, or add a target below.");
        }
        for route in &device.modulation {
            let name = controller
                .modulation_target_name(id, route.target)
                .unwrap_or_else(|| format!("{} (gone)", route.target));
            ui.add(egui::Label::new(RichText::new(&name).small()).truncate());
            ui.horizontal(|ui| {
                let mut amount = route.amount * 100.0;
                let slider = Slider::new(&mut amount, -100.0..=100.0)
                    .suffix(" %")
                    .fixed_decimals(0);
                // `-100 %`.
                let slider = sounder_ui::cell::slider_box(ui, slider, 6)
                    .hint_with(|| format!(
                        "The amount of the modulation of {name}. Negative values move the other way. \
                         Double-click for 50 %."
                    ));
                if slider.changed() {
                    actions.push(Action::Modulation(id, route.target, Some(amount / 100.0)));
                }
                if slider.double_clicked() {
                    actions.push(Action::Modulation(id, route.target, Some(0.5)));
                }
                if ui
                    .add(Button::new("✕").frame(false))
                    .hint_with(|| format!("Remove the target {name}"))
                    .clicked()
                {
                    actions.push(Action::Modulation(id, route.target, None));
                }
            });
        }
        ui.menu_button("+ Target", |ui| {
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for info in controller.modulation_choices(id) {
                        if ui.button(&info.name).clicked() {
                            actions.push(Action::Modulation(id, info.target, Some(0.5)));
                            ui.close();
                        }
                    }
                });
        })
        .response
        .hint("Add a parameter of this channel as a target");
    });
}

/// Paint the output of a modulator as a bar: from the middle for a bipolar
/// output (-1 to 1), from the left for an output from 0 to 1.
fn output_bar(ui: &mut Ui, output: f32, bipolar: bool, color: Color32) {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(90.0, 12.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    let x = |value: f32| rect.left() + rect.width() * value.clamp(0.0, 1.0);
    let (from, to) = if bipolar {
        (0.5, 0.5 + 0.5 * output)
    } else {
        (0.0, output)
    };
    let (low, high) = if from < to { (from, to) } else { (to, from) };
    painter.rect_filled(
        Rect::from_x_y_ranges(x(low)..=x(high).max(x(low) + 1.0), rect.y_range()),
        2.0,
        color,
    );
    response.hint(if bipolar {
        "The output of the modulator, from -1 (left) to 1 (right)"
    } else {
        "The output of the modulator, from 0 (left) to 1 (right)"
    });
}

/// Paint the rings of the modulators that move the parameter of a knob, and
/// a dot at the modulated value. `rect` is the rectangle of the knob and
/// `position` the knob position (0 to 1).
pub fn rings(ui: &Ui, controller: &Controller, control: LearnTarget, rect: Rect, position: f32) {
    for (ring, view) in controller.modulations_on(control).into_iter().enumerate() {
        let color = color(view.source);
        let (from, span) = if view.bipolar {
            (position - view.amount, 2.0 * view.amount)
        } else {
            (position, view.amount)
        };
        sounder_ui::knob::modulation_ring(ui, rect, from, span, color, ring);
        let now = (position + view.amount * view.output).clamp(0.0, 1.0);
        sounder_ui::knob::modulation_dot(ui, rect, now, color, ring);
    }
}
