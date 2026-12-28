//! The velocity and the chance lane under the notes.

use eframe::egui::{Align2, FontId, Id, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};
use sounder_model::{FULL_CHANCE, Note};

use super::ClipEditorUi;
use super::note_commands::replace_notes;
use super::note_paint::play_line;
use super::open_clip::OpenClip;
use crate::gui::actions::Action;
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

/// The velocity or the chance lane of a clip.
pub(super) struct ValueLane<'a> {
    pub(super) rect: Rect,
    pub(super) axis: &'a TimeAxis,
    pub(super) clip: OpenClip<'a>,
    pub(super) field: NoteValue,
}

/// The notes that a line changes, and the same notes with their new values.
type Changes = (Vec<Note>, Vec<Note>);

impl ValueLane<'_> {
    /// The value at the height `y`.
    fn value_at(&self, y: f32) -> u8 {
        let max = f32::from(self.field.max());
        (((self.rect.bottom() - y) / self.rect.height()) * max)
            .round()
            .clamp(1.0, max) as u8
    }

    /// The height of `value`.
    fn height_of(&self, value: f32) -> f32 {
        self.rect.bottom() - self.rect.height() * value / f32::from(self.field.max())
    }

    /// The point of the start of a line drag.
    fn start_of(&self, (tick, y): (f64, f32)) -> Pos2 {
        Pos2::new(self.axis.x_of(tick), y)
    }

    /// The note with its start next to `x`.
    fn note_at(&self, x: f32) -> Option<Note> {
        (self.clip.midi.notes().iter())
            .map(|n| (n, (self.axis.x_of(n.start) - x).abs()))
            .filter(|(_, distance)| *distance < 8.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(n, _)| *n)
    }

    /// The changes of a line drag, or `None` for the other drags.
    fn line_changes(&self, drag: Option<ValueDrag>, selection: &[Note]) -> Option<Changes> {
        let Some(ValueDrag::Line { from, to, selected }) = drag else {
            return None;
        };
        Some(line_notes(
            self.clip.midi.notes(),
            selection,
            selected,
            self.axis,
            (self.start_of(from), to),
            self.rect,
            self.field,
        ))
    }
}

/// Draw the velocity or the chance lane. A drag on a bar sets the value of
/// the note (and of the other selected notes). A drag on an empty place
/// draws a line: the notes under the line get its value (Shift: only the
/// selected notes).
pub(super) fn value_lane(
    ui: &mut Ui,
    lane: &ValueLane<'_>,
    state: &mut ClipEditorUi,
    actions: &mut Vec<Action>,
) {
    let painter = ui.painter_at(lane.rect);
    painter.rect_filled(lane.rect, 0.0, ui.visuals().faint_bg_color);
    let drag = state.drags.value;
    let line = lane.line_changes(drag, &state.selection);
    draw_bars(ui, &painter, lane, (drag, line.as_ref()), &state.selection);
    if let Some(ValueDrag::Line { from, to, .. }) = drag {
        draw_line(ui, &painter, lane, lane.start_of(from), to);
    }
    play_line(ui, lane.rect, lane.axis, state.play);

    let response = ui.interact(lane.rect, Id::unique("value lane"), Sense::click_and_drag());
    follow_drag(ui, &response, lane, &mut state.drags.value);
    if response.drag_stopped()
        && let Some(drag) = state.drags.value.take()
    {
        finish_drag(lane, state, drag, line, actions);
    }
    response.hint_with(|| {
        format!(
            "{}: drag a bar to set the value of the note and of the selected notes. \
         Drag on an empty place to draw a line (Shift: only the selected notes).",
            lane.field.name()
        )
    });
}

/// Draw a bar for each note that is in view, with the values of the drag.
fn draw_bars(
    ui: &Ui,
    painter: &Painter,
    lane: &ValueLane<'_>,
    (drag, line): (Option<ValueDrag>, Option<&Changes>),
    selection: &[Note],
) {
    let palette = Palette::of_ui(ui);
    let field = lane.field;
    for note in lane.clip.midi.notes() {
        let selected = selection.contains(note);
        let x = lane.axis.x_of(note.start);
        if !lane.rect.x_range().contains(x) {
            continue;
        }
        let value = match (drag, line) {
            (Some(ValueDrag::Bar(anchor, value)), _)
                if anchor == *note || (selected && selection.contains(&anchor)) =>
            {
                value
            }
            (_, Some((targets, changed))) => targets
                .iter()
                .position(|n| n == note)
                .map_or(field.get(note), |i| field.get(&changed[i])),
            _ => field.get(note),
        };
        let top = lane.height_of(f32::from(value));
        let color = if selected {
            palette.selected
        } else {
            palette.note
        };
        painter.line_segment(
            [Pos2::new(x, lane.rect.bottom()), Pos2::new(x, top)],
            Stroke::new(2.0, color),
        );
        painter.circle_filled(Pos2::new(x, top), 3.0, color);
        if field == NoteValue::Velocity && note.velocity_range != 0 {
            // The velocity range: a thin bar to the other end of the range.
            let other = (i32::from(value) + i32::from(note.velocity_range)).clamp(1, 127);
            painter.line_segment(
                [
                    Pos2::new(x + 3.0, top),
                    Pos2::new(x + 3.0, lane.height_of(other as f32)),
                ],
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
}

/// Draw the line of a line drag with the value at the pointer.
fn draw_line(ui: &Ui, painter: &Painter, lane: &ValueLane<'_>, from: Pos2, to: Pos2) {
    let strong = Palette::of_ui(ui).strong;
    painter.line_segment([from, to], Stroke::new(1.0, strong));
    painter.text(
        to + Vec2::new(6.0, 0.0),
        Align2::LEFT_CENTER,
        lane.field.text(lane.value_at(to.y)),
        FontId::proportional(11.0),
        strong,
    );
}

/// Start a drag on a bar or on a free place, and move it to the pointer.
fn follow_drag(ui: &Ui, response: &Response, lane: &ValueLane<'_>, drag: &mut Option<ValueDrag>) {
    let pointer = response.interact_pointer_pos();
    if response.drag_started()
        && let Some(origin) = ui.input(|i| i.pointer.press_origin()).or(pointer)
    {
        *drag = Some(match lane.note_at(origin.x) {
            Some(note) => ValueDrag::Bar(note, lane.value_at(origin.y)),
            None => ValueDrag::Line {
                from: (lane.axis.tick_of(origin.x), origin.y),
                to: origin,
                selected: ui.input(|i| i.modifiers.shift),
            },
        });
    }
    if response.dragged()
        && let (Some(drag), Some(pointer)) = (drag, pointer)
    {
        match drag {
            ValueDrag::Bar(_, value) => *value = lane.value_at(pointer.y),
            ValueDrag::Line { to, .. } => *to = pointer.clamp(lane.rect.min, lane.rect.max),
        }
    }
}

/// Store the values of a finished drag. `line` has the changes of a line drag.
fn finish_drag(
    lane: &ValueLane<'_>,
    state: &mut ClipEditorUi,
    drag: ValueDrag,
    line: Option<Changes>,
    actions: &mut Vec<Action>,
) {
    let field = lane.field;
    let (targets, changed) = match drag {
        ValueDrag::Bar(anchor, value) => {
            let targets = if state.selection.contains(&anchor) {
                state.selection.clone()
            } else {
                vec![anchor]
            };
            if field == NoteValue::Velocity {
                state.new_note.velocity = value;
            }
            let changed = targets.iter().map(|n| field.set(*n, value)).collect();
            (targets, changed)
        }
        ValueDrag::Line { .. } => line.unwrap_or_default(),
    };
    if targets != changed {
        let notes = replace_notes(lane.clip.midi.notes(), &targets, &changed);
        for (old, new) in targets.iter().zip(&changed) {
            if let Some(place) = state.selection.iter_mut().find(|n| *n == old) {
                *place = *new;
            }
        }
        actions.push(lane.clip.set_notes(notes, field.name()));
    }
}

#[cfg(test)]
mod tests;
