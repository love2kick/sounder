//! What is selected: clips, a time range or a section, and the drags that select.

use eframe::egui::{self, Pos2, Rect, StrokeKind, Ui};
use sounder_engine::TrackId;
use sounder_model::{ClipId, Section, TimelineClip, TrackModel};

use super::ArrangementUi;
use super::rows::row_timeline_rect;
use super::start_marker::SongState;
use crate::controller::Controller;

/// A time selection on one or more tracks.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct TimeRange {
    /// The tracks of the selection, in the track order.
    pub(super) tracks: Vec<TrackId>,
    /// The start in ticks.
    pub(super) start: f64,
    /// The end in ticks, after the start.
    pub(super) end: f64,
}

/// A drag on an empty place of a row.
#[derive(Debug, Clone, Copy)]
pub(super) struct RowDrag {
    /// The row of the press in the track order.
    pub(super) row: usize,
    /// The snapped tick of the press.
    tick: f64,
    /// The tick of the press, not snapped.
    at: f64,
    /// The height of the press in points from the top of the rows.
    y: f32,
    /// Tells if the drag selects the clips in a box (Ctrl) instead of a time range.
    pub(super) band: bool,
}

/// Give the range of the clips `ids` (start and end in ticks), or `None`
/// if none of them exists.
pub(super) fn clips_span(controller: &Controller, ids: &[ClipId]) -> Option<(f64, f64)> {
    let tempo = controller.settings().tempo;
    ids.iter()
        .filter_map(|id| controller.project().clip(*id).map(|(_, c)| c))
        .map(|c| (c.start(), c.end(tempo)))
        .reduce(|(a, b), (c, d)| (a.min(c), b.max(d)))
}

/// Give the clips of `track` from the clip `from` to the clip `to` (both
/// included) in time order, or `None` if one of them is not on the track.
pub(super) fn clips_between(track: &TrackModel, from: ClipId, to: ClipId) -> Option<Vec<ClipId>> {
    let start_of = |id: ClipId| track.clips.iter().find(|c| c.id == id).map(|c| c.start());
    let (a, b) = (start_of(from)?, start_of(to)?);
    let (low, high) = (a.min(b), a.max(b));
    let mut clips: Vec<&TimelineClip> = track
        .clips
        .iter()
        .filter(|c| (low..=high).contains(&c.start()))
        .collect();
    clips.sort_by(|x, y| x.start().total_cmp(&y.start()));
    Some(clips.into_iter().map(|c| c.id).collect())
}

/// A drag on an empty place of a row: it selects a time range (Shift: over
/// more tracks), or with Ctrl the clips in a box.
pub(super) fn row_select_drag(
    ui: &Ui,
    controller: &Controller,
    state: &mut ArrangementUi,
    row: &egui::Response,
    index: usize,
) {
    let signature = controller.settings().time_signature;
    let press = ui.input(|input| input.pointer.press_origin());
    if row.drag_started()
        && let Some(origin) = press.or_else(|| row.interact_pointer_pos())
    {
        state.row_drag = Some(RowDrag {
            row: index,
            tick: state.snapped(state.tick_of(origin.x), signature),
            at: state.tick_of(origin.x),
            y: origin.y - state.timeline.top() + state.track_scroll,
            band: ui.input(|input| input.modifiers.command),
        });
    }
    let Some(drag) = state.row_drag.filter(|drag| drag.row == index) else {
        return;
    };
    if row.dragged()
        && let Some(pointer) = row.interact_pointer_pos()
    {
        let pointer = state.in_view(pointer);
        if drag.band {
            let top = state.timeline.top() - state.track_scroll;
            let origin = Pos2::new(state.x_of(drag.at), top + drag.y);
            let band = Rect::from_two_pos(origin, pointer);
            let ids = clips_in_box(controller, state, band);
            state.range = None;
            state.selected = ids.first().copied();
            state.extra = ids.iter().skip(1).copied().collect();
            let stroke = ui.visuals().selection.stroke;
            ui.painter().with_clip_rect(state.timeline).rect_stroke(
                band,
                0.0,
                stroke,
                StrokeKind::Inside,
            );
        } else {
            let shift = ui.input(|input| input.modifiers.shift);
            let tick = state.snapped(state.tick_of(pointer.x), signature);
            state.range = drag_range(controller, state, drag, pointer.y, tick, shift);
            state.selected = None;
            state.extra.clear();
        }
    }
    if row.drag_stopped() {
        state.row_drag = None;
        if let Some(range) = &state.range {
            state.insert = Some(range.start);
            state.start = range.start;
            state.selected_track = range.tracks.first().copied();
        } else if drag.band {
            state.start_at_selection(controller);
        }
    }
}

/// Give the time range of a row drag from its press to `tick` at the height
/// `y`. Without `shift` the range has only the track of the press. Gives
/// `None` for an empty range.
fn drag_range(
    controller: &Controller,
    state: &ArrangementUi,
    drag: RowDrag,
    y: f32,
    tick: f64,
    shift: bool,
) -> Option<TimeRange> {
    let project = controller.project();
    let last = state.rows.len().checked_sub(1)?;
    let pointer_row = state
        .rows
        .iter()
        .position(|(_, rect)| rect.height() > 0.0 && rect.y_range().contains(y))
        .unwrap_or(if y < state.rows[0].1.top() { 0 } else { last });
    let (first, last) = if shift {
        (drag.row.min(pointer_row), drag.row.max(pointer_row))
    } else {
        (drag.row, drag.row)
    };
    let tracks: Vec<TrackId> = state.rows[first..=last.min(state.rows.len() - 1)]
        .iter()
        .map(|(id, _)| *id)
        .filter(|id| !project.is_hidden(*id))
        .collect();
    let (start, end) = (drag.tick.min(tick), drag.tick.max(tick));
    (end > start && !tracks.is_empty()).then_some(TimeRange { tracks, start, end })
}

/// Give the clips that a box on the timeline touches, in the track order.
fn clips_in_box(controller: &Controller, state: &ArrangementUi, band: Rect) -> Vec<ClipId> {
    let project = controller.project();
    let tempo = controller.settings().tempo;
    let mut ids = Vec::new();
    for (index, track) in project.tracks().iter().enumerate() {
        let row = row_timeline_rect(state, index);
        if project.is_hidden(track.id) || !row.y_range().intersects(band.y_range()) {
            continue;
        }
        for clip in &track.clips {
            let (left, right) = (state.x_of(clip.start()), state.x_of(clip.end(tempo)));
            if left <= band.right() && right >= band.left() {
                ids.push(clip.id);
            }
        }
    }
    ids
}

/// Draw the time selection: a light box on each of its tracks.
pub(super) fn draw_range(ui: &Ui, controller: &Controller, state: &ArrangementUi) {
    let Some(range) = &state.range else {
        return;
    };
    let painter = ui.painter().with_clip_rect(state.timeline);
    let selection = ui.visuals().selection;
    for (index, track) in controller.project().tracks().iter().enumerate() {
        if !range.tracks.contains(&track.id) {
            continue;
        }
        let row = row_timeline_rect(state, index);
        let rect = Rect::from_x_y_ranges(
            state.x_of(range.start)..=state.x_of(range.end),
            row.y_range(),
        );
        painter.rect_filled(rect, 0.0, selection.bg_fill.gamma_multiply(0.3));
        painter.rect_stroke(rect, 0.0, selection.stroke, StrokeKind::Inside);
    }
}

impl ArrangementUi {
    /// Select pasted clips (track, clip, start and end), put the insert
    /// position at their end (the next paste goes after them), and scroll to
    /// them if they are out of view.
    pub fn select_pasted(&mut self, clips: &[(TrackId, ClipId, f64, f64)]) {
        let Some(&(track, first, _, _)) = clips.first() else {
            return;
        };
        let start = clips.iter().map(|c| c.2).fold(f64::INFINITY, f64::min);
        let end = clips.iter().map(|c| c.3).fold(0.0, f64::max);
        self.selected = Some(first);
        self.extra = clips.iter().skip(1).map(|c| c.1).collect();
        self.range = None;
        self.selected_track = Some(track);
        self.insert = Some(end);
        self.start = start;
        let visible = f64::from(self.timeline.width()) / self.points_per_tick();
        if visible > 0.0 && (start < self.scroll || end > self.scroll + visible) {
            self.scroll = (start - visible / 8.0).max(0.0);
        }
    }

    /// Select the copies `ids` of a Ctrl+drag. The next paste goes after them.
    /// The view stays: the copies are under the pointer.
    pub fn select_copies(&mut self, controller: &Controller, ids: &[ClipId]) {
        let Some((start, end)) = clips_span(controller, ids) else {
            return;
        };
        self.selected = ids.first().copied();
        self.extra = ids.iter().skip(1).copied().collect();
        self.range = None;
        self.selected_track = self
            .selected
            .and_then(|id| controller.project().clip(id))
            .map(|(track, _)| track);
        self.insert = Some(end);
        self.start = start;
    }

    /// Put the start marker at the start of the first selected clip.
    pub(super) fn start_at_selection(&mut self, controller: &Controller) {
        if let Some((start, _)) = clips_span(controller, &self.selection()) {
            self.start = start;
        }
    }

    /// Clear the clip selection, the time selection and the section selection.
    pub fn clear_selection(&mut self) {
        self.section = None;
        self.selected = None;
        self.extra.clear();
        self.range = None;
    }

    /// Select a section: Delete removes it, and the song starts there.
    pub fn select_section(&mut self, section: &Section) {
        self.clear_selection();
        self.lanes.clear();
        self.section = Some(section.clone());
        self.start = section.start;
    }

    /// The index of the selected section in `sections`, or `None`.
    pub(super) fn selected_section(&self, sections: &[Section]) -> Option<usize> {
        let selected = self.section.as_ref()?;
        sections
            .iter()
            .position(|s| s.start == selected.start && s.name == selected.name)
    }

    /// Move the time selection by `ticks`, after a duplicate of it.
    pub fn move_range(&mut self, ticks: f64) {
        if let Some(range) = &mut self.range {
            range.start += ticks;
            range.end += ticks;
            self.insert = Some(range.end);
            self.start = range.start;
        }
    }

    /// The track and the position in ticks of the next paste.
    pub fn paste_place(&self, play: f64) -> Option<(TrackId, f64)> {
        Some((self.selected_track?, self.paste_position(play)))
    }

    /// The position of the next paste: the insert position, else `play`.
    pub(super) fn paste_position(&self, play: f64) -> f64 {
        self.insert.unwrap_or(play)
    }

    /// Tell if something of the view is selected that is not a track: a clip, a
    /// time range, a section, or points or a range of an automation lane. The
    /// Delete key then acts on it and not on the selected track.
    pub fn takes_delete(&self) -> bool {
        self.selected.is_some()
            || self.range.is_some()
            || self.section.is_some()
            || self.lanes.is_active()
    }

    /// The selected clip on the timeline, or `None`.
    pub fn selected_clip(&self) -> Option<ClipId> {
        self.selected
    }

    /// Select the clip `id` alone, as a click on it does.
    pub fn select_clip(&mut self, id: ClipId) {
        self.selected = Some(id);
        self.extra.clear();
        self.range = None;
    }

    /// Follow the track selection of the window: a paste goes to this track.
    pub fn select_track(&mut self, track: Option<TrackId>) {
        self.selected_track = track;
    }

    /// Go to `track` from the track before it: the time selection keeps its
    /// times and moves to the track, and the view scrolls to the track.
    pub fn follow_track(&mut self, track: TrackId) {
        if let Some(range) = &mut self.range {
            range.tracks = vec![track];
        }
        self.reveal_track(track);
    }

    /// Forget the selection and the markers of the project before.
    pub fn new_project(&mut self) {
        self.clear_selection();
        self.selected_track = None;
        self.insert = None;
        self.start = 0.0;
        self.stopped_at = None;
        self.song = SongState::default();
    }

    /// Give the loop range of "Loop this" (start and end in ticks): the time
    /// selection, else the range of the selected clips, on the snap grid.
    /// Gives `None` without a selection.
    pub fn loop_this(&self, controller: &Controller) -> Option<(f64, f64)> {
        let (start, end) = match &self.range {
            Some(range) => (range.start, range.end),
            None => clips_span(controller, &self.selection())?,
        };
        Some(self.loop_on_grid(start, end, controller.settings().time_signature))
    }

    /// The selected clips: the main selection and the clips that Ctrl+click added.
    pub(in crate::gui) fn selection(&self) -> Vec<ClipId> {
        self.selected
            .into_iter()
            .chain(self.extra.iter().copied())
            .collect()
    }

    pub(super) fn is_selected(&self, id: ClipId) -> bool {
        self.selected == Some(id) || self.extra.contains(&id)
    }
}

#[cfg(test)]
mod tests;
