//! The draw mode: a click adds a note, a drag paints notes on the grid.

use eframe::egui::{self, Pos2, Stroke, StrokeKind, Ui};
use sounder_model::{FULL_CHANCE, MidiClip, Note};

use super::ClipEditorUi;
use super::note_area::NoteSheet;
use crate::gui::actions::Action;
use crate::gui::theme::Palette;

/// Draw mode: a click adds a note with the last length, a drag paints notes
/// on the grid along the row of the drag start. Shift and a drag draw one
/// note from the drag start to the pointer. Ctrl+Alt and a click add a note
/// without snap.
pub(super) fn paint_notes(
    ui: &Ui,
    background: &egui::Response,
    sheet: &NoteSheet<'_>,
    state: &mut ClipEditorUi,
    actions: &mut Vec<Action>,
) {
    let (grid, clip) = (sheet.grid, sheet.clip);
    let length = state.new_length(clip.signature);
    let (shift, free) = ui.input(|i| (i.modifiers.shift, i.modifiers.command && i.modifiers.alt));
    let note_at = |state: &ClipEditorUi, pointer: Pos2, pitch: u8| {
        let tick = grid.axis.tick_of(pointer.x);
        let start = if free {
            tick.round()
        } else {
            state.cell_start(tick, clip.signature)
        };
        Note {
            start: start.clamp(0.0, clip.midi.length() - 1.0),
            length,
            pitch,
            velocity: state.new_note.velocity,
            chance: FULL_CHANCE,
            ..Default::default()
        }
    };
    if (background.clicked() || background.drag_started())
        && let Some(pointer) = ui
            .input(|i| i.pointer.press_origin())
            .or_else(|| background.interact_pointer_pos())
    {
        state.drags.painted = vec![note_at(state, pointer, grid.pitch_at(pointer.y))];
        state.drags.long_note = background.drag_started() && shift;
    }
    extend_painted(background, sheet, state, free);
    for note in &state.drags.painted {
        if let Some(rect) = grid.note_rect(note) {
            let note = Palette::of_ui(ui).note;
            sheet
                .painter
                .rect_stroke(rect, 2.0, Stroke::new(1.5, note), StrokeKind::Inside);
        }
    }
    if (background.clicked() || background.drag_stopped()) && !state.drags.painted.is_empty() {
        let painted = std::mem::take(&mut state.drags.painted);
        if std::mem::take(&mut state.drags.long_note) {
            state.new_note.length = Some(painted[0].length);
        }
        let mut notes = clip.midi.notes().to_vec();
        notes.extend(painted.iter().copied());
        state.selection = painted;
        actions.push(clip.set_notes(notes, "Draw notes"));
    }
}

/// Paint to the pointer of a drag, or make the long note longer. `free` paints without a snap.
fn extend_painted(
    background: &egui::Response,
    sheet: &NoteSheet<'_>,
    state: &mut ClipEditorUi,
    free: bool,
) {
    let (grid, clip) = (sheet.grid, sheet.clip);
    if background.dragged()
        && let (Some(pointer), Some(first)) = (
            background.interact_pointer_pos(),
            state.drags.painted.first().copied(),
        )
    {
        if state.drags.long_note {
            // One note from the drag start to the pointer, at least one step long.
            let step = state.snap_step(clip.signature).unwrap_or(1.0);
            let end = (grid.drag_tick(pointer) / step).ceil() * step;
            let length = (end - first.start)
                .max(step)
                .min(clip.midi.length() - first.start);
            state.drags.painted = vec![Note { length, ..first }];
        } else {
            let snap = state.snap_step(clip.signature).filter(|_| !free);
            let step = snap.unwrap_or_else(|| state.move_step(clip.signature));
            paint_to(
                &mut state.drags.painted,
                clip.midi,
                step,
                grid.drag_tick(pointer),
            );
        }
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
