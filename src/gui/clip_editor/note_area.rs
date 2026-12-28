//! The notes on their grid: the background with its clicks and boxes, and the insert marker.

use eframe::egui::{
    self, Align2, Color32, CursorIcon, Id, Painter, PointerButton, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, Ui,
};
use sounder_model::{FULL_CHANCE, Note};

use super::draw_mode::paint_notes;
use super::ghosts::{GHOST_COLOR, Ghost, OTHER_TRACK_COLOR};
use super::note_commands::add_note;
use super::note_grid::Grid;
use super::note_menu::empty_menu;
use super::note_paint::{draw_beats, draw_note, draw_rows, play_line};
use super::note_widgets::note_widgets;
use super::open_clip::OpenClip;
use super::{ClipEditorUi, pen};
use crate::controller::ClipRef;
use crate::gui::actions::Action;
use crate::gui::edge_scroll::in_view;
use crate::gui::theme::Palette;

/// The hint in the notes of a clip without notes.
const EMPTY_CLIP_TEXT: &str =
    "Press and drag to draw a note. Double-click adds one. Ctrl+drag selects.";

/// The notes of a clip on their grid: what each part of the note area works on.
pub(super) struct NoteSheet<'a> {
    pub(super) grid: &'a Grid,
    pub(super) clip: OpenClip<'a>,
    /// The painter of the rectangle of the grid.
    pub(super) painter: Painter,
    /// The notes of the other clips.
    ghosts: &'a [Ghost],
}

impl NoteSheet<'_> {
    /// Give the clip of the ghost note at `pointer`.
    fn ghost_at(&self, pointer: Pos2) -> Option<ClipRef> {
        self.ghosts
            .iter()
            .find(|(note, ..)| {
                self.grid
                    .note_rect(note)
                    .is_some_and(|r| r.contains(pointer))
            })
            .map(|(_, source, _)| *source)
    }
}

/// Draw the notes and handle the clicks and drags on them. Give the pitch that a press plays.
pub(super) fn note_area(
    ui: &mut Ui,
    grid: &Grid,
    clip: OpenClip<'_>,
    ghosts: &[Ghost],
    state: &mut ClipEditorUi,
    actions: &mut Vec<Action>,
) -> Option<u8> {
    let sheet = NoteSheet {
        grid,
        clip,
        painter: ui.painter_at(grid.rect),
        ghosts,
    };
    let mut pressed = None;
    draw_back(ui, &sheet, state);
    let background = ui.interact(grid.rect, Id::unique("piano roll"), Sense::click_and_drag());
    state.drags.cancel_with_escape(ui);
    start_box(ui, &background, &sheet, state);
    if !state.draw
        && (background.hover_pos())
            .and_then(|pointer| sheet.ghost_at(pointer))
            .is_some()
    {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    work_on_background(ui, &background, &sheet, state, &mut pressed, actions);
    if background.secondary_clicked()
        && let Some(pointer) = background.interact_pointer_pos()
    {
        state.insert = state
            .snapped(grid.axis.tick_of(pointer.x), clip.signature)
            .clamp(0.0, clip.midi.length() - 1.0);
    }
    background.context_menu(|ui| empty_menu(ui, state, clip, actions));
    select_box(ui, &background, &sheet, state);
    shade_after_end(&sheet, state);
    note_widgets(ui, &sheet, state, &mut pressed, actions);
    draw_pen_or_hint(ui, &sheet, state);
    if !ui.input(|i| i.pointer.any_down()) {
        state.drags.press_done = false;
    }
    insert_marker(ui, &sheet, state);
    play_line(ui, grid.rect, &grid.axis, state.play);
    pressed
}

/// Draw the rows, the beats and the notes of the other clips.
fn draw_back(ui: &Ui, sheet: &NoteSheet<'_>, state: &ClipEditorUi) {
    let (grid, clip, painter) = (sheet.grid, sheet.clip, &sheet.painter);
    painter.rect_filled(grid.rect, 0.0, ui.visuals().extreme_bg_color);
    draw_rows(painter, grid, &state.scale);
    draw_beats(
        painter,
        grid,
        &state.snap.meter,
        clip.signature,
        clip.midi.length(),
    );
    for (ghost, _, foreign) in sheet.ghosts {
        if let Some(ghost_rect) = grid.note_rect(ghost).filter(|r| r.intersects(grid.rect)) {
            let color = if *foreign {
                OTHER_TRACK_COLOR
            } else {
                GHOST_COLOR
            };
            painter.rect_filled(ghost_rect, 2.0, color.gamma_multiply(0.5));
        }
    }
}

/// Start a box: Ctrl and a drag select a box, Shift and a drag add a box to the selection.
/// In the draw mode, Shift and a drag draw a long note.
fn start_box(ui: &Ui, background: &Response, sheet: &NoteSheet<'_>, state: &mut ClipEditorUi) {
    if background.drag_started_by(PointerButton::Primary) && !state.drags.press_done {
        let (origin, keys) = ui.input(|i| (i.pointer.press_origin(), i.modifiers));
        let boxed = (keys.command && !keys.alt) || (keys.shift && !state.draw);
        state.drags.select_box = origin.filter(|_| boxed).map(|at| sheet.grid.place_at(at));
    }
}

/// Do the work of a press on a free place: the draw mode, the pen or a click.
fn work_on_background(
    ui: &Ui,
    background: &Response,
    sheet: &NoteSheet<'_>,
    state: &mut ClipEditorUi,
    pressed: &mut Option<u8>,
    actions: &mut Vec<Action>,
) {
    if state.drags.press_done || state.drags.select_box.is_some() {
        // The rest of a cancelled press, or a box selection.
    } else if state.draw {
        paint_notes(ui, background, sheet, state, actions);
    } else if !pen::draw(ui, background, sheet, state, pressed, actions) {
        // Without a note of the pen, the release is a click.
        click_background(ui, background, sheet, state, actions);
    }
}

/// A click on a free place: a double-click adds a note on the grid, Ctrl+Alt and a click add
/// one without a snap. A click on a note of another clip opens that clip. Another click moves
/// the insert marker.
fn click_background(
    ui: &Ui,
    background: &Response,
    sheet: &NoteSheet<'_>,
    state: &mut ClipEditorUi,
    actions: &mut Vec<Action>,
) {
    let Some(pointer) = background.interact_pointer_pos() else {
        return;
    };
    let clip = sheet.clip;
    let (shift, free) = ui.input(|i| (i.modifiers.shift, i.modifiers.command && i.modifiers.alt));
    let tick = sheet.grid.axis.tick_of(pointer.x);
    let note_at = |state: &ClipEditorUi, start: f64| Note {
        start: start.clamp(0.0, clip.midi.length() - 1.0),
        length: state.new_length(clip.signature),
        pitch: sheet.grid.pitch_at(pointer.y),
        velocity: state.new_note.velocity,
        chance: FULL_CHANCE,
        ..Default::default()
    };
    if background.double_clicked() && !free {
        let note = note_at(state, state.snapped(tick, clip.signature));
        add_note(state, clip, note, actions);
    } else if background.clicked() {
        if free {
            let note = note_at(state, tick.round());
            add_note(state, clip, note, actions);
        } else if let Some(source) = sheet.ghost_at(pointer).filter(|_| !shift) {
            state.open(source);
        } else {
            if !shift {
                state.selection.clear();
            }
            state.insert = state.snapped(tick, clip.signature).max(0.0);
        }
    }
}

/// Draw the selection box. Its release selects the notes in it; with Shift, it adds them.
fn select_box(ui: &Ui, background: &Response, sheet: &NoteSheet<'_>, state: &mut ClipEditorUi) {
    let grid = sheet.grid;
    if let (Some(start), Some(pointer)) =
        (state.drags.select_box, background.interact_pointer_pos())
    {
        let area = Rect::from_two_pos(grid.pos_of(start), in_view(grid.rect, pointer));
        let palette = Palette::of_ui(ui);
        sheet.painter.rect_stroke(
            area,
            0.0,
            palette.stroke(1.0, palette.selected),
            StrokeKind::Inside,
        );
        if background.drag_stopped() {
            if !ui.input(|i| i.modifiers.shift) {
                state.selection.clear();
            }
            for note in sheet.clip.midi.notes() {
                if grid.note_rect(note).is_some_and(|r| r.intersects(area))
                    && !state.selection.contains(note)
                {
                    state.selection.push(*note);
                }
            }
            state.drags.select_box = None;
        }
    }
    if !background.dragged() && !background.drag_stopped() {
        state.drags.select_box = None;
    }
}

/// Make the part after the end of the clip content darker.
fn shade_after_end(sheet: &NoteSheet<'_>, state: &ClipEditorUi) {
    let rect = sheet.grid.rect;
    let length = state.drags.length.unwrap_or(sheet.clip.midi.length());
    let end = sheet.grid.axis.x_of(length);
    if end < rect.right() {
        sheet.painter.rect_filled(
            Rect::from_min_max(Pos2::new(end, rect.top()), rect.max),
            0.0,
            Color32::from_black_alpha(90),
        );
    }
}

/// Draw the note of the pen, or the hint of a clip without notes.
fn draw_pen_or_hint(ui: &Ui, sheet: &NoteSheet<'_>, state: &ClipEditorUi) {
    if let Some(pen) = &state.drags.pen
        && let Some(note_rect) = sheet.grid.note_rect(&pen.note)
    {
        draw_note(ui, &sheet.painter, note_rect, &pen.note, true, state);
    } else if sheet.clip.midi.notes().is_empty() && !state.draw {
        sheet.painter.text(
            sheet.grid.rect.center(),
            Align2::CENTER_CENTER,
            EMPTY_CLIP_TEXT,
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        );
    }
}

/// Draw the insert position. During the step input it is a band of one step.
fn insert_marker(ui: &Ui, sheet: &NoteSheet<'_>, state: &ClipEditorUi) {
    let (rect, axis, painter) = (sheet.grid.rect, &sheet.grid.axis, &sheet.painter);
    let marker = Palette::of_ui(ui).playhead;
    let x = axis.x_of(state.insert);
    if state.steps.on {
        let end = axis.x_of(state.insert + state.new_length(sheet.clip.signature));
        let band = Rect::from_x_y_ranges(x..=end.max(x + 3.0), rect.y_range()).intersect(rect);
        if band.width() > 0.0 {
            painter.rect_filled(band, 0.0, marker.gamma_multiply(0.18));
            painter.vline(x, rect.y_range(), Stroke::new(3.0, marker));
        }
    } else if rect.x_range().contains(x) {
        painter.vline(x, rect.y_range(), Stroke::new(1.0, marker));
    }
}
