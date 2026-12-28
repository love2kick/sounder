//! The piano roll: the places of its parts and the steps of its frame.

use eframe::egui::{Pos2, Rect, Response, Sense, Ui};

use super::keys::{KeyColumn, Press, keys, pad_names, update_preview};
use super::note_area::note_area;
use super::note_commands::select_pitch;
use super::note_grid::{Grid, Rows};
use super::note_lane::{Lane, MAX_LANE_HEIGHT, MIN_LANE_HEIGHT, lane_buttons, lane_edge};
use super::note_paint::play_line;
use super::note_view::scroll_at_edges;
use super::open_clip::OpenClip;
use super::ruler::{RULER, ruler};
use super::shortcuts::shortcuts;
use super::snap::snap_tick;
use super::value_lane::{NoteValue, ValueLane, value_lane};
use super::{ClipEditorUi, EditorSettings, KEY_WIDTH, PAD_KEY_WIDTH, drags, pitch_view};
use crate::controller::Controller;
use crate::gui::actions::Action;
use crate::gui::control_lane::ControlLane;
use crate::gui::drums;

/// The gap between the notes and the lane in points: the handle of the lane height.
const LANE_GAP: f32 = 5.0;

/// The places of the parts of the piano roll.
struct Layout {
    /// All parts together.
    area: Rect,
    ruler: Rect,
    notes: Rect,
    /// The scroll bar at the right of the notes.
    bar: Rect,
    /// The lane under the notes.
    lane: Rect,
}

impl Layout {
    /// Divide `area`. `margins` has the widths of the key column and of the scroll bar. The
    /// lane takes `lane_height` points, but at most half of the room under the ruler.
    fn new(area: Rect, [keys, bar]: [f32; 2], lane_height: f32) -> Self {
        let ruler = Rect::from_min_max(
            Pos2::new(area.left() + keys, area.top()),
            Pos2::new(area.right() - bar, area.top() + RULER),
        );
        let room = area.bottom() - ruler.bottom();
        let height = lane_height
            .clamp(MIN_LANE_HEIGHT, MAX_LANE_HEIGHT)
            .min(room / 2.0);
        let notes = Rect::from_min_max(
            Pos2::new(ruler.left(), ruler.bottom()),
            Pos2::new(ruler.right(), area.bottom() - height - LANE_GAP),
        );
        let lane = Rect::from_min_max(
            Pos2::new(notes.left(), notes.bottom() + LANE_GAP),
            Pos2::new(notes.right(), area.bottom()),
        );
        let bar = Rect::from_min_max(notes.right_top(), Pos2::new(area.right(), notes.bottom()));
        Self {
            area,
            ruler,
            notes,
            bar,
            lane,
        }
    }
}

/// Show the piano roll of `clip` in `area`: the ruler, the keys, the notes and the lane.
pub(super) fn piano_roll(
    ui: &mut Ui,
    controller: &Controller,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    area: Rect,
    settings: &mut EditorSettings<'_>,
    actions: &mut Vec<Action>,
) {
    let pads = pad_names(controller, clip.track);
    let keys_width = if pads.is_empty() {
        KEY_WIDTH
    } else {
        PAD_KEY_WIDTH
    };
    state.view.margins = [keys_width, pitch_view::BAR_WIDTH];
    let lane_height = state.drags.lane_height.unwrap_or(*settings.lane_height);
    let layout = Layout::new(area, state.view.margins, lane_height);
    #[cfg(test)]
    {
        state.notes_rect = Some(layout.notes);
    }
    let rows = state.scale.rows(clip.midi);
    choose_view(state, clip, &pads, &rows, layout.notes);
    state.selection.retain(|n| clip.midi.notes().contains(n));
    let response = ui.allocate_rect(layout.area, Sense::hover());
    scroll_view(ui, &response, state, clip, &layout, rows.pitches.len());
    follow_play(ui, state, clip, layout.notes, *settings.follow);
    let grid = Grid {
        rect: layout.notes,
        axis: state.view.axis(layout.notes.left()),
        pitch_scroll: state.view.pitch_scroll,
        rows,
        row: state.view.row,
    };
    ruler(ui, layout.ruler, &grid.axis, clip, state, actions);
    let ghosts = state.ghosts.notes(controller, clip);
    lane_edge(ui, layout.notes, layout.lane, state, settings.lane_height);
    let edited_pitch = note_area(ui, &grid, clip, &ghosts, state, actions);
    let lit = drums::lights(ui, controller, clip.track);
    let column = keys(ui, &grid, (&pads, lit), state);
    use_keys(ui, state, clip, &column, &grid);
    lane(ui, layout.lane, &grid, clip, state, actions);
    let pressed = (column.pressed.map(Press::Key)).or(edited_pitch.map(Press::Note));
    update_preview(state, clip.track, pressed, actions);
    let edited = clip.edited(actions);
    let clip = clip.or(edited.as_ref());
    shortcuts(ui, state, clip, actions);
}

/// Set the view for a new clip: the view of the last visit, or all notes. A new fold shows
/// the notes again.
fn choose_view(
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    pads: &[(u8, String)],
    rows: &Rows,
    notes: Rect,
) {
    let center = |state: &mut ClipEditorUi| {
        let keys_pitch = state.keyboard.pitch;
        pitch_view::center(
            &mut state.view,
            (clip.midi, keys_pitch),
            pads,
            rows,
            notes.height(),
        );
    };
    if state.view.shown != Some(clip.id) {
        if let Some(old) = state.view.shown {
            state.view.remember(old);
        }
        if !state.view.restore(clip.id) {
            center(state);
            state.view.fit_time(clip.midi, notes.width());
        }
        state.scale.shown_fold = state.scale.fold;
        state.view.shown = Some(clip.id);
        state.drags.leave_clip();
        state.view.follow_waits = false;
    }
    if std::mem::replace(&mut state.scale.shown_fold, state.scale.fold) != state.scale.fold {
        center(state);
    }
}

/// Scroll and zoom with the wheel, with a drag at an edge and with the scroll bar.
fn scroll_view(
    ui: &Ui,
    response: &Response,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    layout: &Layout,
    rows: usize,
) {
    let notes = layout.notes;
    let length = clip.midi.length();
    state.view.take_wheel(ui, response, notes, rows);
    pitch_view::clamp(&mut state.view, rows, notes.height());
    let axes = drags::drag_axes(ui, state, notes);
    scroll_at_edges(ui, state, axes, notes, (length, rows));
    state
        .view
        .hold_follow(axes.x, state.play, length, notes.width());
    pitch_view::bar(ui, layout.bar, state, rows);
}

/// Turn the page to the play position with "Follow" on. A page does not turn under a press:
/// a note that the user draws would get longer.
fn follow_play(ui: &Ui, state: &mut ClipEditorUi, clip: OpenClip<'_>, notes: Rect, follow: bool) {
    if follow
        && !state.view.follow_waits
        && !ui.input(|i| i.pointer.any_down() || i.pointer.any_released())
        && let Some(play) = state.play
    {
        state
            .view
            .follow_play(play, clip.midi.length(), notes.width());
    }
}

/// Do what the user asked on the key column: select the notes of a key, or change the row height.
fn use_keys(
    ui: &Ui,
    state: &mut ClipEditorUi,
    clip: OpenClip<'_>,
    column: &KeyColumn,
    grid: &Grid,
) {
    if let Some(pitch) = column.select {
        select_pitch(state, clip.midi, pitch, ui.input(|i| i.modifiers.shift));
    }
    if column.zoom != 0.0 {
        let anchor = column.anchor - grid.rect.top();
        let row = state.view.row + column.zoom * 0.1;
        state
            .view
            .set_row(row, anchor, grid.rows.pitches.len(), grid.rect.height());
    }
}

/// Show the lane under the notes and its buttons.
fn lane(
    ui: &mut Ui,
    rect: Rect,
    grid: &Grid,
    clip: OpenClip<'_>,
    state: &mut ClipEditorUi,
    actions: &mut Vec<Action>,
) {
    lane_buttons(ui, rect, &mut state.lane, clip.midi);
    let field = match state.lane.shown {
        Lane::Velocity => NoteValue::Velocity,
        Lane::Chance => NoteValue::Chance,
        Lane::Control(kind) => {
            let step = state.snap_step(clip.signature);
            let control = ControlLane {
                rect,
                axis: &grid.axis,
                clip: clip.id,
                midi: clip.midi,
                kind,
                snap: &move |tick| snap_tick(tick, step),
                step,
            };
            control.show(ui, &mut state.drags.control, actions);
            play_line(ui, rect, &grid.axis, state.play);
            return;
        }
    };
    let lane = ValueLane {
        rect,
        axis: &grid.axis,
        clip,
        field,
    };
    value_lane(ui, &lane, state, actions);
}
