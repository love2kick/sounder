//! The editor of a performer lane of the kit: the steps and the settings.

use eframe::egui::{DragValue, Id, Rect, Response, Sense, Stroke, Ui, pos2, vec2};
use sounder_modkit::Source;
use sounder_modkit::performer::{LaneDef, MAX_STEPS, Step};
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
    let grid = settings(ui, view, n, actions);
    let (rect, response) = ui.allocate_exact_size(
        vec2(EDITOR_SIZE[0], EDITOR_SIZE[1]),
        Sense::click_and_drag(),
    );
    let response = response
        .hint("Click or drag to set the steps. Right-click on a step: a glide to the next step.");
    editor_frame(ui, rect, grid, true);
    paint_steps(ui, rect, lane, n);
    edit_step(&response, view, n, (rect, grid), actions);
}

/// Give the number of steps that `lane` plays.
fn length(lane: &LaneDef) -> usize {
    usize::from(lane.settings.length).max(1)
}

/// Show the settings of lane `n`: the grid, the steps, the sync or the rate
/// and the start. Give the grid.
fn settings(ui: &mut Ui, view: &KitView<'_>, n: usize, actions: &mut Vec<Action>) -> u32 {
    let lane = &view.mods().lanes[n];
    let id = Id::unique(("kit lane editor", view.owner, n));
    let row = ui.horizontal(|ui| {
        let grid = grid_menu(ui, id.with("grid"));
        ui.label("Steps");
        let mut steps = length(lane);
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
        grid
    });
    row.inner
}

/// Paint the steps of `lane` (lane `n`) as bars in `rect`, and the glides as lines.
fn paint_steps(ui: &Ui, rect: Rect, lane: &LaneDef, n: usize) {
    let length = length(lane);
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
}

/// Set the value of the step of the bars in `rect` under the pointer with a
/// click or a drag, on `grid`. A right-click switches its glide.
fn edit_step(
    response: &Response,
    view: &KitView<'_>,
    n: usize,
    (rect, grid): (Rect, u32),
    actions: &mut Vec<Action>,
) {
    let Some(at) = response.interact_pointer_pos() else {
        return;
    };
    let length = length(&view.mods().lanes[n]);
    let width = rect.width() / length as f32;
    let i = (((at.x - rect.left()) / width) as usize).min(length - 1);
    let mut edit = |change: &dyn Fn(&mut Step)| {
        view.edit(actions, |m| {
            let lane = &mut m.lanes[n];
            if lane.steps.len() <= i {
                lane.steps.resize(i + 1, Default::default());
            }
            change(&mut lane.steps[i]);
        });
    };
    if response.secondary_clicked() {
        edit(&|step| step.glide ^= true);
    } else if response.dragged() || response.clicked() {
        let (_, value) = from_screen(rect, at, grid);
        edit(&|step| step.value = value);
    }
}
