//! The velocity and the chance lane under the notes.

use eframe::egui::{Align2, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use sounder_model::{FULL_CHANCE, MidiClip, Note};

use super::ClipEditorUi;
use super::note_commands::replace_notes;
use super::note_grid::Grid;
use super::note_paint::play_line;
use crate::controller::ClipRef;
use crate::gui::actions::{Action, MidiClipAction};
use crate::gui::envelope::TimeAxis;
use crate::gui::info::Hint;
use crate::gui::theme::Palette;

/// A drag in the note value lane (velocity or chance).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum ValueDrag {
    /// The bar of one note: the note and the new value.
    Bar(Note, u8),
    /// A line from the tick and the height of the drag start to the pointer. With
    /// `selected`, only the selected notes change.
    Line {
        from: (f64, f32),
        to: Pos2,
        selected: bool,
    },
}

/// The note value that a lane shows: the velocity or the chance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NoteValue {
    Velocity,
    Chance,
}

impl NoteValue {
    /// The largest value.
    pub(super) fn max(self) -> u8 {
        match self {
            Self::Velocity => 127,
            Self::Chance => FULL_CHANCE,
        }
    }

    /// The value of a note.
    pub(super) fn get(self, note: &Note) -> u8 {
        match self {
            Self::Velocity => note.velocity,
            Self::Chance => note.chance,
        }
    }

    /// Give the note with a new value.
    fn set(self, note: Note, value: u8) -> Note {
        let value = value.clamp(1, self.max());
        match self {
            Self::Velocity => Note {
                velocity: value,
                ..note
            },
            Self::Chance => Note {
                chance: value,
                ..note
            },
        }
    }

    /// The name of the lane and of its undo step.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Velocity => "Velocity",
            Self::Chance => "Chance",
        }
    }

    /// The text of a value.
    pub(super) fn text(self, value: u8) -> String {
        match self {
            Self::Velocity => value.to_string(),
            Self::Chance => format!("{value} %"),
        }
    }
}

/// Give the value of a line drag at `x`: the line from `from` to `to` in a
/// lane from `bottom` (value 0) up to `bottom - height` (value `max`).
fn line_value(from: Pos2, to: Pos2, x: f32, bottom: f32, height: f32, max: u8) -> u8 {
    let part = if (to.x - from.x).abs() < 1.0 {
        0.0
    } else {
        ((x - from.x) / (to.x - from.x)).clamp(0.0, 1.0)
    };
    let y = from.y + (to.y - from.y) * part;
    (((bottom - y) / height) * f32::from(max))
        .round()
        .clamp(1.0, f32::from(max)) as u8
}

/// Give the notes that a line drag from `from` to `to` changes, with their
/// new values. With `selected_only`, only the notes in `selection` change.
fn line_notes(
    notes: &[Note],
    selection: &[Note],
    selected_only: bool,
    axis: &TimeAxis,
    (from, to): (Pos2, Pos2),
    lane: Rect,
    field: NoteValue,
) -> (Vec<Note>, Vec<Note>) {
    let (left, right) = (from.x.min(to.x), from.x.max(to.x));
    let targets: Vec<Note> = notes
        .iter()
        .filter(|n| (left..=right).contains(&axis.x_of(n.start)))
        .filter(|n| !selected_only || selection.contains(n))
        .copied()
        .collect();
    let changed = targets
        .iter()
        .map(|n| {
            let x = axis.x_of(n.start);
            field.set(
                *n,
                line_value(from, to, x, lane.bottom(), lane.height(), field.max()),
            )
        })
        .collect();
    (targets, changed)
}

/// Draw the velocity or the chance lane. A drag on a bar sets the value of
/// the note (and of the other selected notes). A drag on an empty place
/// draws a line: the notes under the line get its value (Shift: only the
/// selected notes).
#[expect(
    clippy::too_many_arguments,
    reason = "the view state and the clip context"
)]
pub(super) fn value_lane(
    ui: &mut Ui,
    rect: Rect,
    grid: &Grid,
    midi: &MidiClip,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    field: NoteValue,
    actions: &mut Vec<Action>,
) {
    let painter = ui.painter_at(rect);
    let palette = Palette::of_ui(ui);
    painter.rect_filled(rect, 0.0, ui.visuals().faint_bg_color);
    let max = field.max();
    let value_at = |y: f32| {
        (((rect.bottom() - y) / rect.height()) * f32::from(max))
            .round()
            .clamp(1.0, f32::from(max)) as u8
    };
    let start_of = |(tick, y): (f64, f32)| Pos2::new(grid.axis.x_of(tick), y);
    let drag = state.value_drag;
    let line = match drag {
        Some(ValueDrag::Line { from, to, selected }) => Some(line_notes(
            midi.notes(),
            &state.selection,
            selected,
            &grid.axis,
            (start_of(from), to),
            rect,
            field,
        )),
        _ => None,
    };
    for note in midi.notes() {
        let selected = state.selection.contains(note);
        let x = grid.axis.x_of(note.start);
        if !rect.x_range().contains(x) {
            continue;
        }
        let value = match (drag, &line) {
            (Some(ValueDrag::Bar(anchor, value)), _)
                if anchor == *note || (selected && state.selection.contains(&anchor)) =>
            {
                value
            }
            (_, Some((targets, changed))) => targets
                .iter()
                .position(|n| n == note)
                .map_or(field.get(note), |i| field.get(&changed[i])),
            _ => field.get(note),
        };
        let top = rect.bottom() - rect.height() * f32::from(value) / f32::from(max);
        let color = if selected {
            palette.selected
        } else {
            palette.note
        };
        painter.line_segment(
            [Pos2::new(x, rect.bottom()), Pos2::new(x, top)],
            Stroke::new(2.0, color),
        );
        painter.circle_filled(Pos2::new(x, top), 3.0, color);
        if field == NoteValue::Velocity && note.velocity_range != 0 {
            // The velocity range: a thin bar to the other end of the range.
            let other = (i32::from(value) + i32::from(note.velocity_range)).clamp(1, 127);
            let other = rect.bottom() - rect.height() * other as f32 / f32::from(max);
            painter.line_segment(
                [Pos2::new(x + 3.0, top), Pos2::new(x + 3.0, other)],
                Stroke::new(1.5, color.gamma_multiply(0.6)),
            );
        }
        if matches!(drag, Some(ValueDrag::Bar(anchor, _)) if anchor == *note) {
            painter.text(
                Pos2::new(x + 5.0, top),
                Align2::LEFT_CENTER,
                field.text(value),
                FontId::proportional(11.0),
                palette.strong,
            );
        }
    }
    if let Some(ValueDrag::Line { from, to, .. }) = drag {
        painter.line_segment([start_of(from), to], Stroke::new(1.0, palette.strong));
        painter.text(
            to + Vec2::new(6.0, 0.0),
            Align2::LEFT_CENTER,
            field.text(value_at(to.y)),
            FontId::proportional(11.0),
            palette.strong,
        );
    }
    play_line(ui, rect, &grid.axis, state.play);

    let response = ui.interact(rect, Id::unique("value lane"), Sense::click_and_drag());
    let pointer = response.interact_pointer_pos();
    if response.drag_started()
        && let Some(origin) = ui.input(|i| i.pointer.press_origin()).or(pointer)
    {
        // The note with the start next to the pointer, else a line.
        let nearest = midi
            .notes()
            .iter()
            .map(|n| (n, (grid.axis.x_of(n.start) - origin.x).abs()))
            .filter(|(_, distance)| *distance < 8.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(n, _)| *n);
        let selected = ui.input(|i| i.modifiers.shift);
        state.value_drag = Some(match nearest {
            Some(note) => ValueDrag::Bar(note, value_at(origin.y)),
            None => ValueDrag::Line {
                from: (grid.axis.tick_of(origin.x), origin.y),
                to: origin,
                selected,
            },
        });
    }
    if response.dragged()
        && let (Some(drag), Some(pointer)) = (state.value_drag, pointer)
    {
        state.value_drag = Some(match drag {
            ValueDrag::Bar(note, _) => ValueDrag::Bar(note, value_at(pointer.y)),
            ValueDrag::Line { from, selected, .. } => ValueDrag::Line {
                from,
                to: pointer.clamp(rect.min, rect.max),
                selected,
            },
        });
    }
    if response.drag_stopped()
        && let Some(drag) = state.value_drag.take()
    {
        let (targets, changed) = match drag {
            ValueDrag::Bar(anchor, value) => {
                let targets = if state.selection.contains(&anchor) {
                    state.selection.clone()
                } else {
                    vec![anchor]
                };
                if field == NoteValue::Velocity {
                    state.new_velocity = value;
                }
                let changed = targets.iter().map(|n| field.set(*n, value)).collect();
                (targets, changed)
            }
            ValueDrag::Line { .. } => line.unwrap_or_default(),
        };
        if targets != changed {
            let notes = replace_notes(midi.notes(), &targets, &changed);
            for (old, new) in targets.iter().zip(&changed) {
                if let Some(place) = state.selection.iter_mut().find(|n| *n == old) {
                    *place = *new;
                }
            }
            actions.push(MidiClipAction::SetNotes(clip, notes, field.name().into()).into());
        }
    }
    response.hint_with(|| {
        format!(
            "{}: drag a bar to set the value of the note and of the selected notes. \
         Drag on an empty place to draw a line (Shift: only the selected notes).",
            field.name()
        )
    });
}

#[cfg(test)]
mod tests;
