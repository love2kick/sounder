//! The editor of a performer lane of the kit: the steps and the settings.

use eframe::egui::{DragValue, Id, Rect, Sense, Stroke, Ui, pos2, vec2};
use sounder_modkit::Source;
use sounder_modkit::performer::MAX_STEPS;
use sounder_ui::cell;

use super::editor_parts::{EDITOR_SIZE, editor_frame, from_screen, grid_menu, sync_menu};
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::mod_colors;
use crate::gui::mod_kit::KitView;

/// Show the editor of lane `n`: the steps as bars and the settings.
///
/// A click or a drag sets the values of the steps under the pointer. A
/// right-click on a step switches its glide.
pub(super) fn lane_editor(ui: &mut Ui, view: &KitView<'_>, n: usize, actions: &mut Vec<Action>) {
    let lane = &view.mods().lanes[n];
    let id = Id::unique(("kit lane editor", view.owner, n));
    let length = usize::from(lane.settings.length).max(1);
    let mut grid = 0;
    ui.horizontal(|ui| {
        grid = grid_menu(ui, id.with("grid"));
        ui.label("Steps");
        let mut steps = length;
        if cell::drag_box(ui, DragValue::new(&mut steps).range(1..=MAX_STEPS), 2).changed() {
            view.edit(actions, |m| {
                let lane = &mut m.lanes[n];
                lane.settings.length = steps as u8;
                if lane.steps.len() < steps {
                    lane.steps.resize(steps, Default::default());
                }
            });
        }
        ui.label("Step");
        sync_menu(
            ui,
            ("kit lane sync", view.owner, n),
            lane.settings.sync,
            |sync| {
                view.edit(actions, |m| m.lanes[n].settings.sync = sync);
            },
        );
        if lane.settings.sync == 0.0 {
            let mut rate = lane.settings.rate;
            let drag = DragValue::new(&mut rate)
                .range(0.01..=100.0)
                .speed(0.05)
                .fixed_decimals(2)
                .suffix(" /s");
            // `100.00 /s`.
            if cell::drag_box(ui, drag, 9).changed() {
                view.edit(actions, |m| m.lanes[n].settings.rate = rate);
            }
        }
        let mut retrigger = lane.settings.retrigger;
        if ui
            .checkbox(&mut retrigger, "Retrigger")
            .hint("Each note starts the lane at step 1. Off: the lane follows the song.")
            .changed()
        {
            view.edit(actions, |m| m.lanes[n].settings.retrigger = retrigger);
        }
    });
    let (rect, response) = ui.allocate_exact_size(
        vec2(EDITOR_SIZE[0], EDITOR_SIZE[1]),
        Sense::click_and_drag(),
    );
    let response = response
        .hint("Click or drag to set the steps. Right-click on a step: a glide to the next step.");
    editor_frame(ui, rect, grid, true);
    let width = rect.width() / length as f32;
    let painter = ui.painter_at(rect);
    let color = mod_colors::kit(ui.visuals(), Source::Lane(n as u8));
    for (i, step) in lane.steps.iter().take(length).enumerate() {
        let left = rect.left() + width * i as f32;
        let middle = rect.center().y;
        let top = middle - rect.height() * 0.5 * step.value;
        let bar = Rect::from_x_y_ranges(
            left + 1.0..=left + width - 1.0,
            top.min(middle)..=top.max(middle),
        );
        painter.rect_filled(bar, 1.0, color.gamma_multiply(0.7));
        if step.glide {
            let next = lane.steps.get((i + 1) % length).map_or(0.0, |s| s.value);
            painter.line_segment(
                [
                    pos2(left + width * 0.5, top),
                    pos2(left + width * 1.5, middle - rect.height() * 0.5 * next),
                ],
                Stroke::new(1.5, color),
            );
        }
    }
    if let Some(at) = response.interact_pointer_pos() {
        let i = (((at.x - rect.left()) / width) as usize).min(length - 1);
        if response.secondary_clicked() {
            view.edit(actions, |m| {
                let lane = &mut m.lanes[n];
                if lane.steps.len() <= i {
                    lane.steps.resize(i + 1, Default::default());
                }
                lane.steps[i].glide ^= true;
            });
        } else if response.dragged() || response.clicked() {
            let (_, value) = from_screen(rect, at, grid);
            view.edit(actions, |m| {
                let lane = &mut m.lanes[n];
                if lane.steps.len() <= i {
                    lane.steps.resize(i + 1, Default::default());
                }
                lane.steps[i].value = value;
            });
        }
    }
}
