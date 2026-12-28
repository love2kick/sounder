//! The widgets of the notes: the clicks, the drags and the menu of each note.

use eframe::egui::{
    Align2, CursorIcon, FontId, Id, Pos2, Rect, Response, Sense, StrokeKind, Ui, Vec2,
};
use sounder_core::time::{MusicalPosition, TimeSignature};
use sounder_dsp::param::note_name;
use sounder_model::{FULL_CHANCE, Note};

use super::ClipEditorUi;
use super::note_area::NoteSheet;
use super::note_commands::{remove_note, replace_notes};
use super::note_drag::{NoteDrag, NoteDragKind, drag_change, finish_drag, moved_notes};
use super::note_menu::note_menu;
use super::note_paint::draw_note;
use super::open_clip::OpenClip;
use crate::gui::actions::Action;
use crate::gui::edge_scroll::shown_part;
use crate::gui::info::Hint;
use crate::gui::theme::Palette;

/// The width of the length zone at the right end of a note in points.
const EDGE: f32 = 5.0;

/// A note of the clip that shows, with its widget.
struct NoteWidget<'a> {
    note: &'a Note,
    /// Tells if the note was in the selection at the start of its frame.
    selected: bool,
    /// The part of the note that takes the pointer.
    hit: Rect,
    response: Response,
}

impl NoteWidget<'_> {
    /// Tell if `at` is in the length zone at the right end. It wins on short notes.
    fn at_end(&self, at: Pos2) -> bool {
        self.hit.right() - at.x < EDGE
    }

    /// Tell if `at` is in the start zone at the left end. The zone needs room for the move
    /// zone between the ends.
    fn at_start(&self, at: Pos2) -> bool {
        self.hit.width() > EDGE * 3.0 && at.x - self.hit.left() < EDGE
    }

    /// The work of a drag that starts at `origin`.
    fn drag_kind(&self, origin: Pos2, alt: bool) -> NoteDragKind {
        if alt {
            NoteDragKind::Velocity
        } else if self.at_end(origin) {
            NoteDragKind::Length
        } else if self.at_start(origin) {
            NoteDragKind::Start
        } else {
            NoteDragKind::Move
        }
    }
}

/// Draw the notes of the clip and handle the clicks and drags on them. `pressed` gets the
/// pitch that a press plays.
pub(super) fn note_widgets(
    ui: &Ui,
    sheet: &NoteSheet<'_>,
    state: &mut ClipEditorUi,
    pressed: &mut Option<u8>,
    actions: &mut Vec<Action>,
) {
    let (grid, clip) = (sheet.grid, sheet.clip);
    let moved =
        (state.drags.notes).map(|drag| moved_notes(&state.selection, drag, clip.midi.length()));
    let copying = state.drags.notes.is_some_and(|drag| drag.copy);
    for (index, note) in clip.midi.notes().iter().enumerate() {
        let selected = state.selection.contains(note);
        let shown = match (&moved, selected && !copying) {
            (Some(moved), true) => {
                let position = state.selection.iter().position(|n| n == note).unwrap_or(0);
                moved.get(position).copied().unwrap_or(*note)
            }
            _ => *note,
        };
        let (Some(note_rect), Some(hit)) = (grid.note_rect(&shown), grid.note_rect(note)) else {
            continue;
        };
        // A dragged note keeps its widget: the widget tells the release. After an edit during
        // the drag, the widget can belong to another note.
        let dragged = state.drags.notes.is_some()
            && (selected || state.drags.note_widget == Some(note_id(index)));
        if !dragged && !note_rect.intersects(grid.rect) {
            continue;
        }
        draw_note(ui, &sheet.painter, note_rect, &shown, selected, state);
        let hit = shown_part(hit, grid.rect);
        let widget = NoteWidget {
            note,
            selected,
            hit,
            response: note_response(ui, hit, index, note, clip.signature),
        };
        point_at_note(ui, &widget, clip, state, pressed, actions);
        click_note(ui, &widget, clip, state, actions);
        start_drag(ui, &widget, sheet, state);
        follow_drag(ui, &widget, sheet, state, pressed);
        end_drag(&widget, clip, state, actions);
    }
    if copying && let Some(moved) = &moved {
        draw_copies(ui, sheet, moved);
    }
}

/// The widget of the note `index` of the clip.
fn note_id(index: usize) -> Id {
    Id::unique(("note", index))
}

/// The response of a note with its hint.
fn note_response(
    ui: &Ui,
    hit: Rect,
    index: usize,
    note: &Note,
    signature: TimeSignature,
) -> Response {
    let chance = if note.chance < FULL_CHANCE {
        format!(", chance {} %", note.chance)
    } else {
        String::new()
    };
    ui.interact(hit, note_id(index), Sense::click_and_drag())
        .hint_with(|| {
            format!(
                "{} ({}), velocity {}{chance}, at {}. Drag: move (Shift: one axis, Ctrl: copy). \
             Ends: start and length. Alt+drag: velocity. Right-click: menu.",
                note_name(note.pitch),
                note.pitch,
                note.velocity,
                MusicalPosition::from_ticks(note.start, signature)
            )
        })
}

/// Set the pointer shape, play a pressed note and show the menu.
fn point_at_note(
    ui: &Ui,
    widget: &NoteWidget<'_>,
    clip: OpenClip<'_>,
    state: &mut ClipEditorUi,
    pressed: &mut Option<u8>,
    actions: &mut Vec<Action>,
) {
    let response = &widget.response;
    if response.hovered() {
        let edge = response
            .hover_pos()
            .is_some_and(|p| widget.at_end(p) || widget.at_start(p));
        ui.ctx().set_cursor_icon(if edge {
            CursorIcon::ResizeHorizontal
        } else {
            CursorIcon::Grab
        });
    }
    if response.is_pointer_button_down_on() {
        *pressed = Some(widget.note.pitch);
    }
    if response.secondary_clicked() && !widget.selected {
        state.selection = vec![*widget.note];
    }
    response.context_menu(|ui| note_menu(ui, state, clip, actions));
}

/// A click selects the note (Shift adds it or takes it away), Alt and a click mute it. A click
/// in the draw mode and a double-click remove it.
fn click_note(
    ui: &Ui,
    widget: &NoteWidget<'_>,
    clip: OpenClip<'_>,
    state: &mut ClipEditorUi,
    actions: &mut Vec<Action>,
) {
    let (note, response) = (widget.note, &widget.response);
    if state.draw && response.clicked() {
        remove_note(state, clip, note, actions);
    } else if response.clicked() && ui.input(|i| i.modifiers.alt) {
        mute_note(widget, clip, state, actions);
    } else if response.clicked() {
        state.insert = note.start;
        if !ui.input(|i| i.modifiers.shift) {
            state.selection = vec![*note];
        } else if widget.selected {
            state.selection.retain(|n| n != note);
        } else {
            state.selection.push(*note);
        }
    }
    if response.double_clicked() {
        remove_note(state, clip, note, actions);
    }
}

/// Mute the note or make it sound again, with the selection if the note is in it.
fn mute_note(
    widget: &NoteWidget<'_>,
    clip: OpenClip<'_>,
    state: &mut ClipEditorUi,
    actions: &mut Vec<Action>,
) {
    let note = widget.note;
    let group = if widget.selected {
        state.selection.clone()
    } else {
        vec![*note]
    };
    let changed: Vec<Note> = group
        .iter()
        .map(|n| Note {
            muted: !note.muted,
            ..*n
        })
        .collect();
    let notes = replace_notes(clip.midi.notes(), &group, &changed);
    if widget.selected {
        state.selection = changed;
    }
    let label = if note.muted {
        "Unmute notes"
    } else {
        "Mute notes"
    };
    actions.push(clip.set_notes(notes, label));
}

/// Start a drag of the note with the selection. A note out of the selection becomes the
/// selection; with Shift, it comes to the selection.
fn start_drag(ui: &Ui, widget: &NoteWidget<'_>, sheet: &NoteSheet<'_>, state: &mut ClipEditorUi) {
    let press = ui.input(|i| i.pointer.press_origin());
    if widget.response.drag_started()
        && let Some(origin) = press.or_else(|| widget.response.interact_pointer_pos())
    {
        let modifiers = ui.input(|i| i.modifiers);
        if !widget.selected {
            if modifiers.shift {
                state.selection.push(*widget.note);
            } else {
                state.selection = vec![*widget.note];
            }
        }
        let kind = widget.drag_kind(origin, modifiers.alt);
        state.drags.note_widget = Some(widget.response.id);
        state.drags.notes = Some(NoteDrag {
            kind,
            origin: sheet.grid.place_at(origin),
            ticks: 0.0,
            pitch: 0,
            velocity: 0,
            copy: modifiers.command && kind == NoteDragKind::Move,
        });
    }
}

/// Move the drag to the pointer. A drag of the velocity shows its value.
fn follow_drag(
    ui: &Ui,
    widget: &NoteWidget<'_>,
    sheet: &NoteSheet<'_>,
    state: &mut ClipEditorUi,
    pressed: &mut Option<u8>,
) {
    if widget.response.dragged()
        && let (Some(drag), Some(pointer)) =
            (state.drags.notes, widget.response.interact_pointer_pos())
    {
        let note = widget.note;
        let step = state.snap_step(sheet.clip.signature);
        let lock = ui.input(|i| i.modifiers.shift);
        let next = drag_change(drag, pointer, sheet.grid, step, lock);
        state.drags.notes = Some(next);
        if drag.kind == NoteDragKind::Velocity {
            let value = (i32::from(note.velocity) + next.velocity).clamp(1, 127);
            sheet.painter.text(
                widget.hit.right_top() + Vec2::new(4.0, -2.0),
                Align2::LEFT_BOTTOM,
                format!("vel {value}"),
                FontId::proportional(11.0),
                Palette::of_ui(ui).strong,
            );
        }
        if drag.kind == NoteDragKind::Move {
            *pressed = Some((i32::from(note.pitch) + next.pitch).clamp(0, 127) as u8);
        }
    }
}

/// Apply the drag at its release if it changed something. Without a selection the notes of the
/// drag are gone.
fn end_drag(
    widget: &NoteWidget<'_>,
    clip: OpenClip<'_>,
    state: &mut ClipEditorUi,
    actions: &mut Vec<Action>,
) {
    if widget.response.drag_stopped()
        && let Some(drag) = state.drags.notes.take()
        && (drag.ticks != 0.0 || drag.pitch != 0 || drag.velocity != 0)
        && !state.selection.is_empty()
    {
        finish_drag(state, clip, drag, actions);
    }
}

/// Show the copies of a copy drag as outlines next to the notes.
fn draw_copies(ui: &Ui, sheet: &NoteSheet<'_>, copies: &[Note]) {
    for note in copies {
        if let Some(note_rect) = sheet.grid.note_rect(note) {
            let palette = Palette::of_ui(ui);
            sheet.painter.rect_stroke(
                note_rect,
                2.0,
                palette.stroke(1.5, palette.selected),
                StrokeKind::Inside,
            );
        }
    }
}
