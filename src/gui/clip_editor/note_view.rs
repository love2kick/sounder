//! The part of the clip that shows: the zoom, the scroll, the wheel and "Follow".

use std::collections::VecDeque;

use eframe::egui::{Id, Rect, Response, Ui, Vec2, Vec2b};
use sounder_core::time::TICKS_PER_QUARTER;
use sounder_model::MidiClip;

use super::{ClipEditorUi, KEY_WIDTH, pitch_view};
use crate::controller::ClipRef;
use crate::gui::edge_scroll;
use crate::gui::envelope::TimeAxis;

/// The default height of one pitch row in points, and the limits of the vertical zoom.
pub(super) const DEFAULT_ROW: f32 = 12.0;
const MIN_ROW: f32 = 6.0;
pub(super) const MAX_ROW: f32 = 24.0;

/// The largest number of clips whose zoom and scroll the editor keeps.
const MAX_VIEWS: usize = 64;

/// The default and the limits of the zoom, in points for one quarter note.
const DEFAULT_ZOOM: f32 = 80.0;
const MIN_ZOOM: f32 = 8.0;
const MAX_ZOOM: f32 = 800.0;

/// The zoom and the scroll of the piano roll for one clip.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ViewPlace {
    zoom: f32,
    scroll: f64,
    pitch_scroll: f32,
    row: f32,
}

/// The time and the pitches that the piano roll shows.
pub(super) struct NoteView {
    /// The clip of the last frame, to center the view on a new clip.
    pub(super) shown: Option<ClipRef>,
    /// The zoom in points for one quarter note.
    pub(super) zoom: f32,
    /// The tick at the left edge of the notes.
    pub(super) scroll: f64,
    /// The vertical scroll in points: 0 shows pitch 127 at the top.
    pub(super) pitch_scroll: f32,
    /// The height of one pitch row in points.
    pub(super) row: f32,
    /// The width of the key column at the left of the notes in points, and of
    /// the scroll bar at the right.
    pub(super) margins: [f32; 2],
    /// Tells if "Follow" waits after a drag until the play position is in the view again.
    pub(super) follow_waits: bool,
    /// The zoom and the scroll of the last clips, the newest last.
    kept: VecDeque<(ClipRef, ViewPlace)>,
}

impl Default for NoteView {
    fn default() -> Self {
        Self {
            shown: None,
            zoom: DEFAULT_ZOOM,
            scroll: 0.0,
            pitch_scroll: 0.0,
            row: DEFAULT_ROW,
            margins: [KEY_WIDTH, 0.0],
            follow_waits: false,
            kept: VecDeque::new(),
        }
    }
}

impl NoteView {
    /// The time axis of an area with its left edge at `left`.
    pub(super) fn axis(&self, left: f32) -> TimeAxis {
        TimeAxis::new(left, self.scroll, self.zoom)
    }

    /// The zoom in points for one tick.
    pub(super) fn points_per_tick(&self) -> f64 {
        self.axis(0.0).points_per_tick
    }

    /// Keep the zoom and the scroll of `clip` for a later visit.
    pub(super) fn remember(&mut self, clip: ClipRef) {
        self.kept.retain(|(c, _)| *c != clip);
        if self.kept.len() >= MAX_VIEWS {
            self.kept.pop_front();
        }
        let place = ViewPlace {
            zoom: self.zoom,
            scroll: self.scroll,
            pitch_scroll: self.pitch_scroll,
            row: self.row,
        };
        self.kept.push_back((clip, place));
    }

    /// Use the kept zoom and scroll of `clip`. Give `false` if the editor did not keep them.
    pub(super) fn restore(&mut self, clip: ClipRef) -> bool {
        let Some((_, place)) = self.kept.iter().find(|(c, _)| *c == clip) else {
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
        let max = pitch_view::max_scroll(self, rows, visible);
        self.pitch_scroll = (place * row - anchor).clamp(0.0, max);
    }

    /// Show the full clip from its start if it fits in `width` points at a usable zoom.
    pub(super) fn fit_time(&mut self, midi: &MidiClip, width: f32) {
        self.scroll = 0.0;
        let quarters = (midi.length() / f64::from(TICKS_PER_QUARTER)).max(1.0) as f32;
        self.zoom = (width / quarters).clamp(MIN_ZOOM, DEFAULT_ZOOM * 2.0);
    }

    /// Tell if the play position is in the part of the view that "Follow" keeps. A clip of
    /// `length` ticks that is in view to its end needs no new page.
    fn shows_play(&self, play: f64, length: f64, width: f32) -> bool {
        let visible = self.axis(0.0).ticks_in(width);
        let end_shows = self.scroll + visible >= length - 1.0;
        play >= self.scroll && (play <= self.scroll + visible * 0.95 || end_shows)
    }

    /// Scroll the time by one page when the play position leaves the visible notes.
    pub(super) fn follow_play(&mut self, play: f64, length: f64, width: f32) {
        if !self.shows_play(play, length, width) {
            let visible = self.axis(0.0).ticks_in(width);
            self.scroll = (play - visible * 0.05).max(0.0);
        }
    }

    /// Hold "Follow" back while a drag scrolls the time (`drags`), and after it until `play`
    /// is in the view: the drop stays in the view, as in the Arrangement.
    pub(super) fn hold_follow(&mut self, drags: bool, play: Option<f64>, length: f64, width: f32) {
        self.follow_waits = (self.follow_waits || drags)
            && play.is_some_and(|play| !self.shows_play(play, length, width));
    }

    /// The mouse wheel: scroll the pitches, Shift scrolls the time, Ctrl zooms
    /// the time, Ctrl+Shift changes the row height. `rows` is the number of rows.
    pub(super) fn take_wheel(&mut self, ui: &Ui, response: &Response, rect: Rect, rows: usize) {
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
        let axis = self.axis(rect.left());
        if (zoom - 1.0).abs() > f32::EPSILON {
            if shift {
                let anchor = pointer.map_or(rect.height() / 2.0, |p| p.y - rect.top());
                self.set_row(self.row * zoom, anchor, rows, rect.height());
                return;
            }
            let x = pointer.map_or(rect.left(), |p| p.x.max(rect.left()));
            let anchor = axis.tick_of(x);
            self.zoom = (self.zoom * zoom).clamp(MIN_ZOOM, MAX_ZOOM);
            self.scroll = self.axis(rect.left()).scroll_for(anchor, x);
            return;
        }
        if delta == Vec2::ZERO {
            return;
        }
        if shift {
            self.scroll = (self.scroll - axis.ticks_in(delta.y + delta.x)).max(0.0);
        } else {
            let max = pitch_view::max_scroll(self, rows, rect.height());
            self.pitch_scroll = (self.pitch_scroll - delta.y).clamp(0.0, max);
            if delta.x != 0.0 {
                self.scroll = (self.scroll - axis.ticks_in(delta.x)).max(0.0);
            }
        }
    }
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
    let view = &mut state.view;
    let axis = view.axis(rect.left());
    // The loop brace can make the clip longer.
    let last = if state.drags.length.is_some() {
        f64::INFINITY
    } else {
        length - axis.ticks_in(rect.width())
    };
    let max = pitch_view::max_scroll(view, rows, rect.height());
    edge_scroll::scroll_time(
        ui.ctx(),
        Id::unique("piano roll"),
        axes,
        rect,
        axis.points_per_tick,
        (&mut view.scroll, last),
        (&mut view.pitch_scroll, max),
    );
}

#[cfg(test)]
mod tests;
