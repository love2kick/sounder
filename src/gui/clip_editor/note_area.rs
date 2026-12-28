//! The notes: clicks and drags on them and on an empty place.

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Id, Key, Modifiers, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, Ui, Vec2,
};
use sounder_core::time::{MusicalPosition, TimeSignature};
use sounder_dsp::param::note_name;
use sounder_model::{FULL_CHANCE, MidiClip, Note};

use super::draw_mode::paint_notes;
use super::ghosts::{GHOST_COLOR, Ghost, OTHER_TRACK_COLOR};
use super::note_commands::{add_note, remove_note, replace_notes};
use super::note_drag::{NoteDrag, NoteDragKind, drag_change, finish_drag, moved_notes};
use super::note_grid::Grid;
use super::note_menu::{empty_menu, note_menu};
use super::note_paint::{draw_beats, draw_note, draw_rows, play_line};
use super::{ClipEditorUi, pen};
use crate::controller::ClipRef;
use crate::gui::actions::{Action, MidiClipAction};
use crate::gui::edge_scroll::{in_view, shown_part};
use crate::gui::info::Hint;
use crate::gui::theme::Palette;

/// The width of the length zone at the right end of a note in points.
const EDGE: f32 = 5.0;

/// The hint in the notes of a clip without notes.
const EMPTY_CLIP_TEXT: &str =
    "Press and drag to draw a note. Double-click adds one. Ctrl+drag selects.";

/// Draw the notes and handle the clicks and drags on them.
#[expect(
    clippy::too_many_arguments,
    reason = "the view state and the clip context"
)]
pub(super) fn note_area(
    ui: &mut Ui,
    grid: &Grid,
    midi: &MidiClip,
    ghosts: &[Ghost],
    signature: TimeSignature,
    state: &mut ClipEditorUi,
    clip: ClipRef,
    pressed: &mut Option<u8>,
    actions: &mut Vec<Action>,
) {
    let rect = grid.rect;
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    draw_rows(&painter, grid, state);
    draw_beats(&painter, grid, &state.meter, signature, midi.length());
    for (ghost, _, foreign) in ghosts {
        if let Some(ghost_rect) = grid.note_rect(ghost).filter(|r| r.intersects(rect)) {
            let color = if *foreign {
                OTHER_TRACK_COLOR
            } else {
                GHOST_COLOR
            };
            painter.rect_filled(ghost_rect, 2.0, color.gamma_multiply(0.5));
        }
    }

    // The background: clicks, double-clicks, box selection and its menu.
    let background = ui.interact(rect, Id::unique("piano roll"), Sense::click_and_drag());
    let (shift, free) = ui.input(|i| (i.modifiers.shift, i.modifiers.command && i.modifiers.alt));
    let ghost_at = |pointer: Pos2| {
        ghosts
            .iter()
            .find(|(note, ..)| grid.note_rect(note).is_some_and(|r| r.contains(pointer)))
            .map(|(_, source, _)| *source)
    };
    let working = state.pen.is_some()
        || state.area_select.is_some()
        || state.drag.is_some()
        || !state.painted.is_empty();
    if working && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        state.pen = None;
        state.area_select = None;
        state.drag = None;
        state.painted.clear();
        state.press_done = true;
    }
    // Ctrl and a drag select a box, Shift and a drag add a box to the
    // selection. In the draw mode, Shift and a drag draw a long note.
    if background.drag_started_by(egui::PointerButton::Primary) && !state.press_done {
        let (origin, keys) = ui.input(|i| (i.pointer.press_origin(), i.modifiers));
        let boxed = (keys.command && !keys.alt) || (keys.shift && !state.draw);
        state.area_select = origin.filter(|_| boxed).map(|at| grid.place_at(at));
    }
    if !state.draw && background.hover_pos().and_then(ghost_at).is_some() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if state.press_done || state.area_select.is_some() {
        // The rest of a cancelled press, or a box selection.
    } else if state.draw {
        paint_notes(
            ui,
            &background,
            &painter,
            grid,
            midi,
            signature,
            state,
            clip,
            actions,
        );
    } else if pen::draw(
        ui,
        &background,
        grid,
        midi,
        signature,
        state,
        clip,
        pressed,
        actions,
    ) {
        // The press draws a note: its release is not a click.
    } else if background.double_clicked()
        && !free
        && let Some(pointer) = background.interact_pointer_pos()
    {
        let note = Note {
            start: state
                .snapped(grid.axis.tick_of(pointer.x), signature)
                .clamp(0.0, midi.length() - 1.0),
            length: state.new_length(signature),
            pitch: grid.pitch_at(pointer.y),
            velocity: state.new_velocity,
            chance: FULL_CHANCE,
            ..Default::default()
        };
        add_note(state, clip, midi, note, actions);
    } else if background.clicked()
        && let Some(pointer) = background.interact_pointer_pos()
    {
        if free {
            let note = Note {
                start: grid
                    .axis
                    .tick_of(pointer.x)
                    .round()
                    .clamp(0.0, midi.length() - 1.0),
                length: state.new_length(signature),
                pitch: grid.pitch_at(pointer.y),
                velocity: state.new_velocity,
                chance: FULL_CHANCE,
                ..Default::default()
            };
            add_note(state, clip, midi, note, actions);
        } else if let Some(source) = ghost_at(pointer).filter(|_| !shift) {
            // A click on a note of another clip opens that clip.
            state.open(source);
        } else {
            if !shift {
                state.selection.clear();
            }
            state.insert = state
                .snapped(grid.axis.tick_of(pointer.x), signature)
                .max(0.0);
        }
    }
    if background.secondary_clicked()
        && let Some(pointer) = background.interact_pointer_pos()
    {
        state.insert = state
            .snapped(grid.axis.tick_of(pointer.x), signature)
            .clamp(0.0, midi.length() - 1.0);
    }
    background.context_menu(|ui| empty_menu(ui, state, clip, midi, signature, actions));
    if let (Some(start), Some(pointer)) = (state.area_select, background.interact_pointer_pos()) {
        let area = Rect::from_two_pos(grid.pos_of(start), in_view(rect, pointer));
        let palette = Palette::of_ui(ui);
        painter.rect_stroke(
            area,
            0.0,
            palette.stroke(1.0, palette.selected),
            StrokeKind::Inside,
        );
        if background.drag_stopped() {
            if !shift {
                state.selection.clear();
            }
            for note in midi.notes() {
                if grid.note_rect(note).is_some_and(|r| r.intersects(area))
                    && !state.selection.contains(note)
                {
                    state.selection.push(*note);
                }
            }
            state.area_select = None;
        }
    }
    if !background.dragged() && !background.drag_stopped() {
        state.area_select = None;
    }

    // The end of the clip content.
    let end = grid.axis.x_of(state.length_drag.unwrap_or(midi.length()));
    if end < rect.right() {
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(end, rect.top()), rect.max),
            0.0,
            Color32::from_black_alpha(90),
        );
    }

    let moved = state
        .drag
        .map(|drag| moved_notes(&state.selection, drag, midi.length()));
    let copying = state.drag.is_some_and(|drag| drag.copy);
    for (index, note) in midi.notes().iter().enumerate() {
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
        // A dragged note keeps its widget: the widget tells the release.
        let dragged = selected && state.drag.is_some();
        if !dragged && !note_rect.intersects(rect) {
            continue;
        }
        draw_note(ui, &painter, note_rect, &shown, selected, state);

        let hit = shown_part(hit, rect);
        let response = note_response(ui, hit, index, note, signature);
        // The length zone at the right end wins on short notes. The start
        // zone at the left end needs room for the move zone between them.
        let at_end = |p: Pos2| hit.right() - p.x < EDGE;
        let at_start = |p: Pos2| hit.width() > EDGE * 3.0 && p.x - hit.left() < EDGE;
        if response.hovered() {
            let edge = response
                .hover_pos()
                .is_some_and(|p| at_end(p) || at_start(p));
            ui.ctx().set_cursor_icon(if edge {
                CursorIcon::ResizeHorizontal
            } else {
                CursorIcon::Grab
            });
        }
        if response.is_pointer_button_down_on() {
            *pressed = Some(note.pitch);
        }
        if response.secondary_clicked() && !selected {
            state.selection = vec![*note];
        }
        response.context_menu(|ui| note_menu(ui, state, clip, midi, signature, actions));
        if state.draw && response.clicked() {
            remove_note(state, clip, midi, note, actions);
        } else if response.clicked() && ui.input(|i| i.modifiers.alt) {
            // Alt+click mutes the note, or the selection if the note is in it.
            let group = if selected {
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
            let notes = replace_notes(midi.notes(), &group, &changed);
            if selected {
                state.selection = changed;
            }
            let label = if note.muted {
                "Unmute notes"
            } else {
                "Mute notes"
            };
            actions.push(MidiClipAction::SetNotes(clip, notes, label.into()).into());
        } else if response.clicked() {
            state.insert = note.start;
            if shift {
                if selected {
                    state.selection.retain(|n| n != note);
                } else {
                    state.selection.push(*note);
                }
            } else {
                state.selection = vec![*note];
            }
        }
        if response.double_clicked() {
            remove_note(state, clip, midi, note, actions);
        }
        let press = ui.input(|i| i.pointer.press_origin());
        if response.drag_started()
            && let Some(origin) = press.or_else(|| response.interact_pointer_pos())
        {
            if !selected {
                if shift {
                    state.selection.push(*note);
                } else {
                    state.selection = vec![*note];
                }
            }
            let (alt, command) = ui.input(|i| (i.modifiers.alt, i.modifiers.command));
            let kind = if alt {
                NoteDragKind::Velocity
            } else if at_end(origin) {
                NoteDragKind::Length
            } else if at_start(origin) {
                NoteDragKind::Start
            } else {
                NoteDragKind::Move
            };
            state.drag = Some(NoteDrag {
                kind,
                origin: grid.place_at(origin),
                ticks: 0.0,
                pitch: 0,
                velocity: 0,
                copy: command && kind == NoteDragKind::Move,
            });
        }
        if response.dragged()
            && let (Some(drag), Some(pointer)) = (state.drag, response.interact_pointer_pos())
        {
            let next = drag_change(drag, pointer, grid, state.snap_step(signature), shift);
            state.drag = Some(next);
            if drag.kind == NoteDragKind::Velocity {
                let value = (i32::from(note.velocity) + next.velocity).clamp(1, 127);
                painter.text(
                    hit.right_top() + Vec2::new(4.0, -2.0),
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
        if response.drag_stopped()
            && let Some(drag) = state.drag.take()
            && (drag.ticks != 0.0 || drag.pitch != 0 || drag.velocity != 0)
        {
            finish_drag(state, clip, midi, drag, actions);
        }
    }
    // A copy drag shows the copies as outlines next to the notes.
    if copying && let Some(moved) = &moved {
        for note in moved {
            if let Some(note_rect) = grid.note_rect(note) {
                let palette = Palette::of_ui(ui);
                painter.rect_stroke(
                    note_rect,
                    2.0,
                    palette.stroke(1.5, palette.selected),
                    StrokeKind::Inside,
                );
            }
        }
    }

    if let Some(pen) = &state.pen
        && let Some(note_rect) = grid.note_rect(&pen.note)
    {
        draw_note(ui, &painter, note_rect, &pen.note, true, state);
    } else if midi.notes().is_empty() && !state.draw {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            EMPTY_CLIP_TEXT,
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        );
    }
    if !ui.input(|i| i.pointer.any_down()) {
        state.press_done = false;
    }

    // The insert position. During the step input it is a band of one step.
    let marker = Palette::of_ui(ui).playhead;
    let x = grid.axis.x_of(state.insert);
    if state.step_input {
        let end = grid.axis.x_of(state.insert + state.new_length(signature));
        let band = Rect::from_x_y_ranges(x..=end.max(x + 3.0), rect.y_range()).intersect(rect);
        if band.width() > 0.0 {
            painter.rect_filled(band, 0.0, marker.gamma_multiply(0.18));
            painter.vline(x, rect.y_range(), Stroke::new(3.0, marker));
        }
    } else if rect.x_range().contains(x) {
        painter.vline(x, rect.y_range(), Stroke::new(1.0, marker));
    }
    play_line(ui, rect, &grid.axis, state.play);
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
    ui.interact(hit, Id::unique(("note", index)), Sense::click_and_drag())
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
