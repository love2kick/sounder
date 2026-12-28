//! The draw mode: a click adds a note, a drag paints notes on the grid.

use eframe::egui::{self, Pos2, Stroke, StrokeKind, Ui};
use sounder_core::time::TimeSignature;
use sounder_model::{FULL_CHANCE, MidiClip, Note};

use super::ClipEditorUi;
use super::note_grid::Grid;
use crate::controller::ClipRef;
use crate::gui::actions::{Action, MidiClipAction};
use crate::gui::theme::Palette;

/// Draw mode: a click adds a note with the last length, a drag paints notes
/// on the grid along the row of the drag start. Shift and a drag draw one
/// note from the drag start to the pointer. Ctrl+Alt and a click add a note
/// without snap.
#[expect(
    clippy::too_many_arguments,
    reason = "the view state and the clip context"
)]
pub(super) fn paint_notes(
    ui: &Ui,
    background: &egui::Response,
    painter: &egui::Painter,
    grid: &Grid,
    midi: &MidiClip,
    signature: TimeSignature,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    actions: &mut Vec<Action>,
) {
    let length = state.new_length(signature);
    let (shift, free) = ui.input(|i| (i.modifiers.shift, i.modifiers.command && i.modifiers.alt));
    let note_at = |state: &ClipEditorUi, pointer: Pos2, pitch: u8| {
        let tick = grid.axis.tick_of(pointer.x);
        let start = if free {
            tick.round()
        } else {
            state.cell_start(tick, signature)
        };
        Note {
            start: start.clamp(0.0, midi.length() - 1.0),
            length,
            pitch,
            velocity: state.new_velocity,
            chance: FULL_CHANCE,
            ..Default::default()
        }
    };
    if (background.clicked() || background.drag_started())
        && let Some(pointer) = ui
            .input(|i| i.pointer.press_origin())
            .or_else(|| background.interact_pointer_pos())
    {
        state.painted = vec![note_at(state, pointer, grid.pitch_at(pointer.y))];
        state.stretch = background.drag_started() && shift;
    }
    if background.dragged()
        && let (Some(pointer), Some(first)) = (
            background.interact_pointer_pos(),
            state.painted.first().copied(),
        )
    {
        if state.stretch {
            // One note from the drag start to the pointer, at least one step long.
            let step = state.snap_step(signature).unwrap_or(1.0);
            let end = (grid.drag_tick(pointer) / step).ceil() * step;
            let length = (end - first.start)
                .max(step)
                .min(midi.length() - first.start);
            state.painted = vec![Note { length, ..first }];
        } else {
            let snap = state.snap_step(signature).filter(|_| !free);
            let step = snap.unwrap_or_else(|| state.move_step(signature));
            paint_to(&mut state.painted, midi, step, grid.drag_tick(pointer));
        }
    }
    for note in &state.painted {
        if let Some(rect) = grid.note_rect(note) {
            let note = Palette::of_ui(ui).note;
            painter.rect_stroke(rect, 2.0, Stroke::new(1.5, note), StrokeKind::Inside);
        }
    }
    if (background.clicked() || background.drag_stopped()) && !state.painted.is_empty() {
        let painted = std::mem::take(&mut state.painted);
        if std::mem::take(&mut state.stretch) {
            state.new_note_length = Some(painted[0].length);
        }
        let mut notes = midi.notes().to_vec();
        notes.extend(painted.iter().copied());
        state.selection = painted;
        actions.push(MidiClipAction::SetNotes(clip, notes, "Draw notes".into()).into());
    }
}

/// Paint notes at each step of `step` ticks from the painted notes to `tick`:
/// a fast pointer leaves no hole. The steps count from the first painted note.
/// More than one note have at most the length of a step. A step where a note
/// of the clip `midi` sounds gets no note.
fn paint_to(painted: &mut Vec<Note>, midi: &MidiClip, step: f64, tick: f64) {
    let Some(first) = painted.first().copied() else {
        return;
    };
    let index_of = |tick: f64| ((tick - first.start) / step + 1e-6).floor() as i64;
    let to = index_of(tick.clamp(0.0, midi.length() - 1.0));
    if to == 0 && painted.len() == 1 {
        return;
    }
    let first = Note {
        length: first.length.min(step),
        ..first
    };
    painted[0] = first;
    let low = painted.iter().map(|n| index_of(n.start)).min();
    let high = painted.iter().map(|n| index_of(n.start)).max();
    for index in low.unwrap_or(0).min(to)..=high.unwrap_or(0).max(to) {
        let start = first.start + index as f64 * step;
        let taken = midi.notes().iter().chain(painted.iter()).any(|n| {
            n.pitch == first.pitch && n.start < start + 1.0 && n.start + n.length > start + 1.0
        });
        if start >= 0.0 && !taken {
            painted.push(Note { start, ..first });
        }
    }
}

#[cfg(test)]
mod tests;
