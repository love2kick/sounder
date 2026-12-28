//! One cell of the step grid: its picture, its clicks and its menu.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Key, PointerButton, Rect, Response, Sense, Slider,
    Stroke, StrokeKind, Ui, Vec2,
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
    let size = Vec2::new(view.width, ROW_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let place = CellPlace { view, pad, index };
    let cell = StepCell {
        place,
        step,
        response: &response,
    };
    let start = ui.data(|d| d.get_temp::<(u8, f32)>(place.drag_id()));
    let dragged = cell.dragged_velocity(ui, start);
    let copy = index >= row;
    let playing = view.playing.is_some_and(|step| step % row.max(1) == index);
    cell.paint(ui, rect, (playing, copy), dragged);
    if copy {
        // A copy of an earlier step of a shorter row: it changes with that step.
        return None;
    }
    let clicked = cell.click(ui, actions);
    let set = cell.start_paint(ui).or(clicked);
    if let Some(step) = step {
        cell.drag_velocity(ui, step, start.is_some(), dragged, actions);
        response
            .hint_with(|| hover_text(&step))
            .context_menu(|ui| place.menu(ui, step, actions));
    }
    set
}

/// The place of one step in the grid.
#[derive(Clone, Copy)]
struct CellPlace<'a> {
    view: &'a CellView<'a>,
    pad: usize,
    /// The number of the step in the pattern, from 0.
    index: usize,
}

impl CellPlace<'_> {
    /// The MIDI note of the row.
    fn pitch(self) -> u8 {
        self.view.pattern.pitches[self.pad]
    }

    /// The place of the Alt+drag of the velocity in the egui memory: the first
    /// velocity and the height of the press.
    fn drag_id(self) -> Id {
        let track = self.view.pattern.track.0;
        Id::unique(("drum-step-drag", track, self.pitch(), self.index))
    }

    /// Make the action that writes `new` in this cell.
    fn write(self, new: Option<Step>, label: &'static str) -> Action {
        let pattern = self.view.pattern;
        let notes = pattern.settings.write(
            pattern.midi.notes(),
            self.pitch(),
            self.index,
            new,
            pattern.length,
        );
        pattern.set(notes, label)
    }

    /// Show the settings of `step`: the velocity, the nudge, the chance and the ratchet.
    fn menu(self, ui: &mut Ui, step: Step, actions: &mut Vec<Action>) {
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
            actions.push(self.write(Some(changed), "Step settings"));
        }
    }
}

/// One cell of the grid in one frame.
struct StepCell<'a> {
    place: CellPlace<'a>,
    /// The step, or `None` for an empty cell.
    step: Option<Step>,
    response: &'a Response,
}

impl StepCell<'_> {
    /// Give the new velocity of the step while an Alt+drag from `start` runs.
    fn dragged_velocity(&self, ui: &Ui, start: Option<(u8, f32)>) -> Option<u8> {
        let (start, y) = start?;
        let pointer = ui.input(|i| i.pointer.interact_pos())?;
        let velocity = f32::from(start) - (pointer.y - y);
        Some(velocity.round().clamp(1.0, 127.0) as u8)
    }

    /// Paint the cell. `playing` tells that the step plays now, `copy` that it repeats an
    /// earlier step of a shorter row. `dragged` is the velocity of a drag.
    fn paint(&self, ui: &Ui, rect: Rect, (playing, copy): (bool, bool), dragged: Option<u8>) {
        let palette = Palette::of_ui(ui);
        let background = match (playing, self.place.index.is_multiple_of(4)) {
            (true, _) => palette.step[2],
            (false, true) => palette.step[0],
            (false, false) => palette.step[1],
        };
        let painter = ui.painter();
        let inner = rect.shrink(1.5);
        painter.rect_filled(inner, CornerRadius::same(2), background);
        if let Some(step) = &self.step {
            self.paint_step(ui, inner, step, copy, dragged);
        }
        if playing {
            painter.rect_stroke(
                rect.shrink(0.5),
                2.0,
                Stroke::new(1.5, palette.play),
                StrokeKind::Inside,
            );
        }
    }

    /// Paint a step that is set: its velocity as the opacity, the accent, the marks.
    fn paint_step(&self, ui: &Ui, inner: Rect, step: &Step, copy: bool, dragged: Option<u8>) {
        let (painter, palette) = (ui.painter(), Palette::of_ui(ui));
        let silent = self.place.view.silent[self.place.pad];
        let velocity = dragged.unwrap_or(step.velocity);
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
        let marks = dragged.map_or_else(|| marks(step), |v| v.to_string());
        if !marks.is_empty() {
            painter.text(
                inner.center(),
                Align2::CENTER_CENTER,
                marks,
                crate::gui::label_font(ui.style()),
                ink,
            );
        }
        offset_marks(painter, inner, step, ink);
    }

    /// Set or clear the step after a click, or change its accent with Shift. Give the
    /// velocity of a new step.
    fn click(&self, ui: &Ui, actions: &mut Vec<Action>) -> Option<u8> {
        // egui also calls a short drag that leaves its cell a click.
        if !self.response.clicked() || self.place.view.paint.is_some() {
            return None;
        }
        let new = self.place.view.velocity;
        let shift = ui.input(|i| i.modifiers.shift);
        actions.push(match (self.step, shift) {
            (Some(step), true) => {
                let velocity = if step.velocity >= 120 {
                    new.min(119)
                } else {
                    127
                };
                self.place.write(Some(Step { velocity, ..step }), "Accent")
            }
            (Some(_), false) => self.place.write(None, "Clear step"),
            (None, _) => {
                let step = Step {
                    velocity: new,
                    ..Step::default()
                };
                self.place.write(Some(step), "Set step")
            }
        });
        self.step.is_none().then_some(new)
    }

    /// Start a drag over the cells of the row without a modifier key. Give the velocity
    /// of the new steps if the drag sets steps.
    fn start_paint(&self, ui: &Ui) -> Option<u8> {
        if !self.response.drag_started_by(PointerButton::Primary) {
            return None;
        }
        let origin = ui.input(|i| i.pointer.press_origin().filter(|_| !i.modifiers.any()))?;
        let paint = StepPaint {
            clip: self.place.view.pattern.clip,
            pad: self.place.pad,
            set: self.step.is_none(),
            origin: origin.x,
            first: self.place.index,
            last: self.place.index,
            pass: ui.ctx().cumulative_pass_nr(),
        };
        ui.data_mut(|d| d.insert_temp(StepPaint::id(), paint));
        ui.ctx().request_repaint();
        paint.set.then_some(self.place.view.velocity)
    }

    /// Follow the Alt+drag that changes the velocity of `step`: `runs` tells that the
    /// drag started before this frame. The release changes the clip.
    fn drag_velocity(
        &self,
        ui: &Ui,
        step: Step,
        runs: bool,
        dragged: Option<u8>,
        actions: &mut Vec<Action>,
    ) {
        if self.response.drag_started()
            && let Some(origin) = ui.input(|i| i.pointer.press_origin().filter(|_| i.modifiers.alt))
        {
            ui.data_mut(|d| d.insert_temp(self.place.drag_id(), (step.velocity, origin.y)));
        }
        if self.response.drag_stopped() && runs {
            ui.data_mut(|d| d.remove::<(u8, f32)>(self.place.drag_id()));
            // egui ends a drag at Escape too: then the velocity stays.
            let escape = ui.input(|i| i.key_pressed(Key::Escape));
            if let Some(velocity) = dragged.filter(|v| *v != step.velocity && !escape) {
                actions.push(
                    self.place
                        .write(Some(Step { velocity, ..step }), "Step velocity"),
                );
            }
        }
    }
}

/// Give the text on a step: its ratchet, and "?" for a chance below 100 %.
fn marks(step: &Step) -> String {
    match (step.ratchet > 1, step.chance < sounder_model::FULL_CHANCE) {
        (true, true) => format!("{}×?", step.ratchet),
        (true, false) => format!("{}×", step.ratchet),
        (false, true) => "?".to_owned(),
        (false, false) => String::new(),
    }
}

/// Give the hover text of a step: its values and what the mouse does.
fn hover_text(step: &Step) -> String {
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
}
