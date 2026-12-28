//! One cell of the step grid: its picture, its clicks and its menu.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Key, PointerButton, Rect, Sense, Slider, Stroke,
    StrokeKind, Ui, Vec2,
};
use sounder_core::midi::OffsetKind;
use sounder_model::{MAX_NUDGE, Step};
use sounder_ui::cell;

use super::STEP_COLOR;
use super::step_grid::{CellView, ROW_HEIGHT};
use super::step_paint::StepPaint;
use crate::gui::actions::Action;
use crate::gui::info::Hint;
use crate::gui::theme::Palette;

/// The part of its opacity that a step of a silent row keeps.
const SILENT_STEP: f32 = 0.35;

/// Give the color of a step with the opacity `alpha`: the steps of a silent
/// pad are dim.
pub(super) fn step_color(alpha: u8, silent: bool) -> Color32 {
    let part = if silent { SILENT_STEP } else { 1.0 };
    let [r, g, b, _] = STEP_COLOR.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, (f32::from(alpha) * part) as u8)
}

/// Paint a mark at the bottom of a step for each value that its note changes:
/// the pitch at the left, the pan in the middle, the decay at the right.
fn offset_marks(painter: &egui::Painter, cell: Rect, step: &Step, ink: Color32) {
    let width = cell.width() / 3.0;
    for (column, kind) in OffsetKind::ALL.into_iter().enumerate() {
        if step.offsets.get(kind) != 0 {
            let left = cell.left() + column as f32 * width;
            let mark = Rect::from_x_y_ranges(
                left + 0.75..=left + width - 0.75,
                cell.bottom() - 3.5..=cell.bottom() - 1.0,
            );
            painter.rect_filled(mark, 0.0, ink);
        }
    }
}

/// Show the step `index` of the row of `pad`, or an empty cell. `row` is the row
/// length in steps. Give the velocity of a step that a click set, else `None`.
pub(super) fn step_cell(
    ui: &mut Ui,
    view: &CellView<'_>,
    (pad, index, row): (usize, usize, usize),
    step: Option<Step>,
    actions: &mut Vec<Action>,
) -> Option<u8> {
    let pattern = view.pattern;
    let (settings, length) = (&pattern.settings, pattern.length);
    let (pitch, silent) = (pattern.pitches[pad], view.silent[pad]);
    let notes = pattern.midi.notes();
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(view.width, ROW_HEIGHT), Sense::click_and_drag());
    let copy = index >= row;
    let playing = view.playing.is_some_and(|step| step % row.max(1) == index);
    // Alt+drag: the new velocity of the step while the drag runs.
    let drag_id = Id::unique(("drum-step-drag", pattern.track.0, pitch, index));
    let start = ui.data(|d| d.get_temp::<(u8, f32)>(drag_id));
    let dragged_velocity = start.and_then(|(start, y)| {
        let pointer = ui.input(|i| i.pointer.interact_pos())?;
        Some(
            (f32::from(start) - (pointer.y - y))
                .round()
                .clamp(1.0, 127.0) as u8,
        )
    });
    let beat = index.is_multiple_of(4);
    let palette = Palette::of_ui(ui);
    let background = match (playing, beat) {
        (true, _) => palette.step[2],
        (false, true) => palette.step[0],
        (false, false) => palette.step[1],
    };
    let painter = ui.painter();
    let inner = rect.shrink(1.5);
    painter.rect_filled(inner, CornerRadius::same(2), background);
    if let Some(step) = step {
        let velocity = dragged_velocity.unwrap_or(step.velocity);
        let alpha = (80.0 + 175.0 * f32::from(velocity) / 127.0) as u8;
        let alpha = if copy { alpha / 3 } else { alpha };
        painter.rect_filled(inner, CornerRadius::same(2), step_color(alpha, silent));
        // The text on a dim step has the color of the text on the panel.
        let (ink, accent) = if silent {
            (palette.text, palette.selected.gamma_multiply(SILENT_STEP))
        } else {
            (Color32::BLACK, palette.selected)
        };
        if velocity >= 120 {
            painter.rect_stroke(inner, 2.0, palette.stroke(1.5, accent), StrokeKind::Inside);
        }
        let marks = match (step.ratchet > 1, step.chance < sounder_model::FULL_CHANCE) {
            (true, true) => format!("{}×?", step.ratchet),
            (true, false) => format!("{}×", step.ratchet),
            (false, true) => "?".to_owned(),
            (false, false) => String::new(),
        };
        let marks = dragged_velocity.map_or(marks, |v| v.to_string());
        if !marks.is_empty() {
            painter.text(
                inner.center(),
                Align2::CENTER_CENTER,
                marks,
                crate::gui::label_font(ui.style()),
                ink,
            );
        }
        offset_marks(painter, inner, &step, ink);
    }
    if playing {
        painter.rect_stroke(
            rect.shrink(0.5),
            2.0,
            Stroke::new(1.5, palette.play),
            StrokeKind::Inside,
        );
    }
    if copy {
        // A copy of an earlier step of a shorter row: it changes with that step.
        return None;
    }
    let write = |new: Option<Step>, label: &'static str| {
        let notes = settings.write(notes, pitch, index, new, length);
        pattern.set(notes, label)
    };
    let mut set = None;
    // egui also calls a short drag that leaves its cell a click.
    if response.clicked() && view.paint.is_none() {
        let shift = ui.input(|i| i.modifiers.shift);
        if step.is_none() {
            set = Some(view.velocity);
        }
        actions.push(match (step, shift) {
            (Some(step), true) => {
                let velocity = if step.velocity >= 120 {
                    view.velocity.min(119)
                } else {
                    127
                };
                write(Some(Step { velocity, ..step }), "Accent")
            }
            (Some(_), false) => write(None, "Clear step"),
            (None, _) => write(
                Some(Step {
                    velocity: view.velocity,
                    ..Step::default()
                }),
                "Set step",
            ),
        });
    }
    if response.drag_started_by(PointerButton::Primary)
        && let Some(origin) = ui.input(|i| i.pointer.press_origin().filter(|_| !i.modifiers.any()))
    {
        let paint = StepPaint {
            clip: pattern.clip,
            pad,
            set: step.is_none(),
            origin: origin.x,
            first: index,
            last: index,
            pass: ui.ctx().cumulative_pass_nr(),
        };
        ui.data_mut(|d| d.insert_temp(StepPaint::id(), paint));
        ui.ctx().request_repaint();
        if paint.set {
            set = Some(view.velocity);
        }
    }
    let Some(step) = step else {
        return set;
    };
    if response.drag_started()
        && let Some(origin) = ui.input(|i| i.pointer.press_origin().filter(|_| i.modifiers.alt))
    {
        ui.data_mut(|d| d.insert_temp(drag_id, (step.velocity, origin.y)));
    }
    if response.drag_stopped() && start.is_some() {
        ui.data_mut(|d| d.remove::<(u8, f32)>(drag_id));
        // egui ends a drag at Escape too: then the velocity stays.
        let escape = ui.input(|i| i.key_pressed(Key::Escape));
        if let Some(velocity) = dragged_velocity.filter(|v| *v != step.velocity && !escape) {
            actions.push(write(Some(Step { velocity, ..step }), "Step velocity"));
        }
    }
    response
        .hint_with(|| {
            let offsets: String = OffsetKind::ALL
                .into_iter()
                .filter(|kind| step.offsets.get(*kind) != 0)
                .map(|kind| {
                    let text = kind.text(step.offsets.get(kind));
                    format!(", {} {text}", kind.name().to_lowercase())
                })
                .collect();
            format!(
                "Velocity {}, chance {} %, ratchet {}{offsets}. Drag: clear \
                 steps, or set steps from an empty step. Shift+click: accent. Alt+drag: velocity. \
                 Right-click: settings.",
                step.velocity, step.chance, step.ratchet
            )
        })
        .context_menu(|ui| {
            let mut changed = step;
            let velocity = Slider::new(&mut changed.velocity, 1..=127).text("Velocity");
            cell::slider_box(ui, velocity, 3);
            let nudge = Slider::new(&mut changed.nudge, 0.0..=MAX_NUDGE)
                .text("Nudge")
                .custom_formatter(|v, _| format!("{:.0} %", v * 100.0));
            cell::slider_box(ui, nudge, 4);
            ui.horizontal(|ui| {
                ui.label("Chance");
                for chance in [25, 50, 75, 100] {
                    if ui
                        .selectable_label(step.chance == chance, format!("{chance} %"))
                        .clicked()
                    {
                        changed.chance = chance;
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label("Ratchet");
                for ratchet in 1..=sounder_model::MAX_RATCHET {
                    if ui
                        .selectable_label(step.ratchet == ratchet, ratchet.to_string())
                        .clicked()
                    {
                        changed.ratchet = ratchet;
                    }
                }
            });
            if changed != step {
                actions.push(write(Some(changed), "Step settings"));
            }
        });
    set
}
