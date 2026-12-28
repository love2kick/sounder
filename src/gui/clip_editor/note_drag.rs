//! A drag on notes: move, copy, length, start and velocity.

use eframe::egui::{Pos2, Rect};
use sounder_model::{MidiClip, Note};

use super::ClipEditorUi;
use super::note_commands::replace_notes;
use super::note_grid::{Grid, Place};
use crate::controller::ClipRef;
use crate::gui::actions::{Action, MidiClipAction};
use crate::gui::edge_scroll::in_view;

/// What a drag on a note changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NoteDragKind {
    Move,
    Length,
    /// A drag of the left end: the start changes, the end stays.
    Start,
    /// Alt and a drag: the velocity.
    Velocity,
}

/// A drag on notes that is in progress.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct NoteDrag {
    pub(super) kind: NoteDragKind,
    /// The place of the press.
    pub(super) origin: Place,
    /// The change in ticks (snapped), in semitones and in velocity.
    pub(super) ticks: f64,
    pub(super) pitch: i32,
    pub(super) velocity: i32,
    /// Tells if the drag copies the notes (Ctrl and a drag).
    pub(super) copy: bool,
}

/// Give the drag after a pointer move to `pointer`. `step` is the snap step.
/// With `lock`, a move changes only the time or only the pitch: the axis of
/// the larger pointer move.
pub(super) fn drag_change(
    drag: NoteDrag,
    pointer: Pos2,
    grid: &Grid,
    step: Option<f64>,
    lock: bool,
) -> NoteDrag {
    let pointer = match drag.kind {
        NoteDragKind::Velocity => pointer,
        _ => in_view(grid.rect, pointer),
    };
    let origin = grid.pos_of(drag.origin);
    let delta = pointer - origin;
    let raw = f64::from(delta.x) / grid.axis.points_per_tick;
    let mut ticks = match (drag.kind, step) {
        (NoteDragKind::Velocity, _) => 0.0,
        (_, Some(step)) => (raw / step).round() * step,
        (_, None) => raw.round(),
    };
    let mut pitch = match drag.kind {
        NoteDragKind::Move => {
            i32::from(grid.pitch_at(pointer.y)) - i32::from(grid.pitch_at(origin.y))
        }
        _ => 0,
    };
    if lock && drag.kind == NoteDragKind::Move {
        if delta.x.abs() >= delta.y.abs() {
            pitch = 0;
        } else {
            ticks = 0.0;
        }
    }
    // Two points up give one velocity step more.
    let velocity = match drag.kind {
        NoteDragKind::Velocity => (-delta.y / 2.0).round() as i32,
        _ => 0,
    };
    NoteDrag {
        ticks,
        pitch,
        velocity,
        ..drag
    }
}

/// Apply a finished drag of the selected notes: move, copy, length, start or velocity.
pub(super) fn finish_drag(
    state: &mut ClipEditorUi,
    clip: ClipRef,
    midi: &MidiClip,
    drag: NoteDrag,
    actions: &mut Vec<Action>,
) {
    let moved = moved_notes(&state.selection, drag, midi.length());
    let notes = if drag.copy {
        let mut notes = midi.notes().to_vec();
        notes.extend_from_slice(&moved);
        notes
    } else {
        replace_notes(midi.notes(), &state.selection, &moved)
    };
    let label = match drag.kind {
        NoteDragKind::Move if drag.copy => "Copy notes",
        NoteDragKind::Move => "Move notes",
        NoteDragKind::Length | NoteDragKind::Start => "Change note length",
        NoteDragKind::Velocity => "Velocity",
    };
    // The next new note gets the length or the velocity that the user set.
    if let Some(first) = moved.first() {
        match drag.kind {
            NoteDragKind::Length | NoteDragKind::Start => {
                state.new_note_length = Some(first.length);
            }
            NoteDragKind::Velocity => state.new_velocity = first.velocity,
            NoteDragKind::Move => {}
        }
    }
    state.selection = moved;
    actions.push(MidiClipAction::SetNotes(clip, notes, label.into()).into());
}

/// Give the notes after a drag: moved in time and pitch, or with a new length.
pub(super) fn moved_notes(notes: &[Note], drag: NoteDrag, clip_length: f64) -> Vec<Note> {
    notes
        .iter()
        .map(|note| match drag.kind {
            NoteDragKind::Move => Note {
                start: (note.start + drag.ticks).clamp(0.0, clip_length - 1.0),
                pitch: (i32::from(note.pitch) + drag.pitch).clamp(0, 127) as u8,
                ..*note
            },
            NoteDragKind::Length => Note {
                length: (note.length + drag.ticks).max(1.0),
                ..*note
            },
            NoteDragKind::Start => {
                let end = note.start + note.length;
                let start = (note.start + drag.ticks).clamp(0.0, end - 1.0);
                Note {
                    start,
                    length: end - start,
                    ..*note
                }
            }
            NoteDragKind::Velocity => Note {
                velocity: (i32::from(note.velocity) + drag.velocity).clamp(1, 127) as u8,
                ..*note
            },
        })
        .collect()
}

impl ClipEditorUi {
    /// Tell if a move of notes in the view `rect` goes more in time than in pitch: with
    /// Shift it keeps this axis.
    pub(super) fn moves_in_time(&self, drag: NoteDrag, pointer: Pos2, rect: Rect) -> bool {
        let x = f64::from(pointer.x - rect.left())
            + (self.scroll - drag.origin.tick) * self.points_per_tick();
        let y = pointer.y - rect.top() + self.pitch_scroll - drag.origin.y;
        x.abs() >= f64::from(y.abs())
    }
}

#[cfg(test)]
mod tests;
