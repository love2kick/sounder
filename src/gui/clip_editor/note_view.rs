//! The part of the clip that shows: the zoom, the scroll, the wheel and "Follow".

use eframe::egui::{self, Id, Rect, Ui, Vec2, Vec2b};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_model::MidiClip;

use super::note_drag::NoteDragKind;
use super::value_lane::ValueDrag;
use super::{ClipEditorUi, pitch_view};
use crate::controller::ClipRef;
use crate::gui::edge_scroll::{self, in_view};

/// The default height of one pitch row in points, and the limits of the vertical zoom.
pub(super) const DEFAULT_ROW: f32 = 12.0;

const MIN_ROW: f32 = 6.0;

pub(super) const MAX_ROW: f32 = 24.0;

/// The largest number of clips whose zoom and scroll the editor keeps.
const MAX_VIEWS: usize = 64;

/// The default and the limits of the zoom, in points for one quarter note.
pub(super) const DEFAULT_ZOOM: f32 = 80.0;

const MIN_ZOOM: f32 = 8.0;

const MAX_ZOOM: f32 = 800.0;

/// The zoom and the scroll of the piano roll for one clip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ViewPlace {
    zoom: f32,
    scroll: f64,
    pitch_scroll: f32,
    row: f32,
}

/// Give the axes on which the drag of this frame scrolls the notes in `rect` at its edges.
/// A drag of a velocity, a chance or a curve has no axis.
pub(super) fn drag_axes(ui: &Ui, state: &ClipEditorUi, rect: Rect) -> Vec2b {
    let time = Vec2b::new(true, false);
    if let Some(drag) = state.drag {
        return match drag.kind {
            NoteDragKind::Velocity => Vec2b::FALSE,
            NoteDragKind::Length | NoteDragKind::Start => time,
            // Shift keeps one axis.
            NoteDragKind::Move if ui.input(|i| i.modifiers.shift) => {
                let pointer = ui.ctx().pointer_latest_pos().unwrap_or(rect.center());
                let along = state.moves_in_time(drag, in_view(rect, pointer), rect);
                Vec2b::new(along, !along)
            }
            NoteDragKind::Move => Vec2b::TRUE,
        };
    }
    if state.area_select.is_some() {
        return Vec2b::TRUE;
    }
    let drags = state.pen.is_some_and(|pen| pen.sized)
        || !state.painted.is_empty()
        || matches!(state.value_drag, Some(ValueDrag::Line { .. }))
        || state.control_drag.is_some()
        || state.length_drag.is_some()
        || state.loop_start_drag.is_some()
        || state.lanes.drags_time();
    time.and(drags)
}

/// Scroll the notes in `rect` on `axes` while a drag is at an edge, to the end of a clip of
/// `length` ticks and to the last of the `rows`.
pub(super) fn scroll_at_edges(
    ui: &Ui,
    state: &mut ClipEditorUi,
    axes: Vec2b,
    rect: Rect,
    (length, rows): (f64, usize),
) {
    let points_per_tick = state.points_per_tick();
    // The loop brace can make the clip longer.
    let last = if state.length_drag.is_some() {
        f64::INFINITY
    } else {
        length - f64::from(rect.width()) / points_per_tick
    };
    let max = pitch_view::max_scroll(state, rows, rect.height());
    edge_scroll::scroll_time(
        ui.ctx(),
        Id::unique("piano roll"),
        axes,
        rect,
        points_per_tick,
        (&mut state.scroll, last),
        (&mut state.pitch_scroll, max),
    );
}

/// Tell if the play position is in the part of the view that "Follow" keeps. A clip of
/// `length` ticks that is in view to its end needs no new page.
pub(super) fn shows_play(state: &ClipEditorUi, play: f64, length: f64, width: f32) -> bool {
    let visible = f64::from(width) / state.points_per_tick();
    let end_shows = state.scroll + visible >= length - 1.0;
    play >= state.scroll && (play <= state.scroll + visible * 0.95 || end_shows)
}

/// Scroll the time by one page when the play position leaves the visible notes.
pub(super) fn follow_play(state: &mut ClipEditorUi, play: f64, length: f64, width: f32) {
    if !shows_play(state, play, length, width) {
        let visible = f64::from(width) / state.points_per_tick();
        state.scroll = (play - visible * 0.05).max(0.0);
    }
}

/// Show the full clip from its start if it fits in `width` points at a usable zoom.
pub(super) fn fit_time(state: &mut ClipEditorUi, midi: &MidiClip, width: f32) {
    state.scroll = 0.0;
    let quarters = (midi.length() / f64::from(TICKS_PER_QUARTER)).max(1.0) as f32;
    state.zoom = (width / quarters).clamp(MIN_ZOOM, DEFAULT_ZOOM * 2.0);
}

/// The mouse wheel: scroll the pitches, Shift scrolls the time, Ctrl zooms
/// the time, Ctrl+Shift changes the row height. `rows` is the number of rows.
pub(super) fn handle_wheel(
    ui: &Ui,
    response: &egui::Response,
    state: &mut ClipEditorUi,
    rect: Rect,
    rows: usize,
) {
    // The notes, the keys and the lane are widgets over `response`. egui gives
    // the hover only to them, so `hovered` is false here.
    if !response.contains_pointer() {
        return;
    }
    // egui gives Ctrl and the wheel as a zoom factor, not as a scroll.
    let (delta, zoom, shift, pointer) = ui.input(|i| {
        (
            i.smooth_scroll_delta,
            i.zoom_delta(),
            i.modifiers.shift,
            i.pointer.hover_pos(),
        )
    });
    if (zoom - 1.0).abs() > f32::EPSILON {
        if shift {
            let anchor = pointer.map_or(rect.height() / 2.0, |p| p.y - rect.top());
            state.set_row(state.row * zoom, anchor, rows, rect.height());
            return;
        }
        let anchor_x = pointer.map_or(rect.left(), |p| p.x.max(rect.left()));
        let anchor = state.scroll + f64::from(anchor_x - rect.left()) / state.points_per_tick();
        state.zoom = (state.zoom * zoom).clamp(MIN_ZOOM, MAX_ZOOM);
        state.scroll =
            (anchor - f64::from(anchor_x - rect.left()) / state.points_per_tick()).max(0.0);
        return;
    }
    if delta == Vec2::ZERO {
        return;
    }
    if shift {
        let ticks = f64::from(delta.y + delta.x) / state.points_per_tick();
        state.scroll = (state.scroll - ticks).max(0.0);
    } else {
        let max = (rows as f32 * state.row - rect.height()).max(0.0);
        state.pitch_scroll = (state.pitch_scroll - delta.y).clamp(0.0, max);
        if delta.x != 0.0 {
            let ticks = f64::from(delta.x) / state.points_per_tick();
            state.scroll = (state.scroll - ticks).max(0.0);
        }
    }
}

impl ClipEditorUi {
    /// The zoom in points for one tick.
    pub(super) fn points_per_tick(&self) -> f64 {
        f64::from(self.zoom) / f64::from(TICKS_PER_QUARTER)
    }

    /// Keep the zoom and the scroll of `clip` for a later visit.
    pub(super) fn remember_view(&mut self, clip: ClipRef) {
        self.views.retain(|(c, _)| *c != clip);
        if self.views.len() >= MAX_VIEWS {
            self.views.pop_front();
        }
        let place = ViewPlace {
            zoom: self.zoom,
            scroll: self.scroll,
            pitch_scroll: self.pitch_scroll,
            row: self.row,
        };
        self.views.push_back((clip, place));
    }

    /// Use the kept zoom and scroll of `clip`. Give `false` if the editor did not keep them.
    pub(super) fn restore_view(&mut self, clip: ClipRef) -> bool {
        let Some((_, place)) = self.views.iter().find(|(c, _)| *c == clip) else {
            return false;
        };
        self.zoom = place.zoom;
        self.scroll = place.scroll;
        self.pitch_scroll = place.pitch_scroll;
        self.row = place.row;
        true
    }

    /// Change the row height to `row` points. The pitch at `anchor` (a
    /// distance from the top of the notes in points) stays in place.
    pub(super) fn set_row(&mut self, row: f32, anchor: f32, rows: usize, visible: f32) {
        let row = row.clamp(MIN_ROW, MAX_ROW);
        let place = (anchor + self.pitch_scroll) / self.row;
        self.row = row;
        let max = (rows as f32 * row - visible).max(0.0);
        self.pitch_scroll = (place * row - anchor).clamp(0.0, max);
    }
}

#[cfg(test)]
mod tests;
