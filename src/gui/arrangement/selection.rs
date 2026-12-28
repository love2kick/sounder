//! What is selected: clips, a time range or a section, and the drags that select.

use eframe::egui::{self, Pos2, Rect, StrokeKind, Ui};
use sounder_engine::TrackId;
use sounder_model::{ClipId, Section, TimelineClip, TrackModel};

use super::ArrangementUi;
use super::rows::row_timeline_rect;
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
        state.drags.row = Some(RowDrag {
            row: index,
            tick: state.grid.snapped(state.view.tick_of(origin.x), signature),
            at: state.view.tick_of(origin.x),
            y: origin.y - state.view.timeline.top() + state.view.track_scroll,
            band: ui.input(|input| input.modifiers.command),
        });
    }
    let Some(drag) = state.drags.row.filter(|drag| drag.row == index) else {
        return;
    };
    if row.dragged()
        && let Some(pointer) = row.interact_pointer_pos()
    {
        let pointer = state.view.in_view(pointer);
        if drag.band {
            let top = state.view.timeline.top() - state.view.track_scroll;
            let origin = Pos2::new(state.view.x_of(drag.at), top + drag.y);
            let band = Rect::from_two_pos(origin, pointer);
            let ids = clips_in_box(controller, state, band);
            state.selection.select(&ids);
            let stroke = ui.visuals().selection.stroke;
            ui.painter()
                .with_clip_rect(state.view.timeline)
                .rect_stroke(band, 0.0, stroke, StrokeKind::Inside);
        } else {
            let shift = ui.input(|input| input.modifiers.shift);
            let tick = state.grid.snapped(state.view.tick_of(pointer.x), signature);
            let range = drag_range(controller, state, drag, pointer.y, tick, shift);
            state.selection.select(&[]);
            state.selection.range = range;
        }
    }
    if row.drag_stopped() {
        state.drags.row = None;
        if let Some(range) = &state.selection.range {
            state.selection.insert = Some(range.start);
            state.marker.tick = range.start;
            state.selection.track = range.tracks.first().copied();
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
    let last = state.rows.tracks.len().checked_sub(1)?;
    let pointer_row = state
        .rows
        .tracks
        .iter()
        .position(|(_, rect)| rect.height() > 0.0 && rect.y_range().contains(y))
        .unwrap_or(if y < state.rows.tracks[0].1.top() {
            0
        } else {
            last
        });
    let (first, last) = if shift {
        (drag.row.min(pointer_row), drag.row.max(pointer_row))
    } else {
        (drag.row, drag.row)
    };
    let tracks: Vec<TrackId> = state.rows.tracks[first..=last.min(state.rows.tracks.len() - 1)]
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
            let (left, right) = (
                state.view.x_of(clip.start()),
                state.view.x_of(clip.end(tempo)),
            );
            if left <= band.right() && right >= band.left() {
                ids.push(clip.id);
            }
        }
    }
    ids
}

/// Draw the time selection: a light box on each of its tracks.
pub(super) fn draw_range(ui: &Ui, controller: &Controller, state: &ArrangementUi) {
    let Some(range) = &state.selection.range else {
        return;
    };
    let painter = ui.painter().with_clip_rect(state.view.timeline);
    let selection = ui.visuals().selection;
    for (index, track) in controller.project().tracks().iter().enumerate() {
        if !range.tracks.contains(&track.id) {
            continue;
        }
        let row = row_timeline_rect(state, index);
        let rect = Rect::from_x_y_ranges(
            state.view.x_of(range.start)..=state.view.x_of(range.end),
            row.y_range(),
        );
        painter.rect_filled(rect, 0.0, selection.bg_fill.gamma_multiply(0.3));
        painter.rect_stroke(rect, 0.0, selection.stroke, StrokeKind::Inside);
    }
}

/// The selected items of the view.
#[derive(Default)]
pub(super) struct Selection {
    /// The selected clip.
    pub(super) clip: Option<ClipId>,
    /// More selected clips: Ctrl+click adds a clip to the selection.
    pub(super) extra: Vec<ClipId>,
    /// The time selection: a drag on an empty place of a row.
    pub(super) range: Option<TimeRange>,
    /// The selected section: it is found by its name and its start again, so
    /// an edit or an undo cannot select another section.
    pub(super) section: Option<Section>,
    /// The selected track: the target of a paste.
    pub(super) track: Option<TrackId>,
    /// The insert position of a paste in ticks: the last click on an empty
    /// place of a row, or the end of the last clicked clip. `None` uses the
    /// play position.
    pub(super) insert: Option<f64>,
}

impl Selection {
    /// Clear the clip selection, the time selection and the section selection.
    pub(super) fn clear(&mut self) {
        self.section = None;
        self.select(&[]);
    }

    /// Select `clips` in place of the clips and the time range before. The first one is the
    /// main clip.
    pub(super) fn select(&mut self, clips: &[ClipId]) {
        self.clip = clips.first().copied();
        self.extra = clips.iter().skip(1).copied().collect();
        self.range = None;
    }

    /// Add the clip `id` to the selected clips, or remove it.
    pub(super) fn toggle(&mut self, id: ClipId) {
        if self.clip == Some(id) {
            self.clip = self.extra.pop();
        } else if let Some(at) = self.extra.iter().position(|extra| *extra == id) {
            self.extra.remove(at);
        } else {
            self.extra.push(id);
        }
    }

    /// Make `id` the main clip for a drag. If it is one of the selected clips, the others
    /// stay selected.
    pub(super) fn select_for_drag(&mut self, id: ClipId) {
        if !self.contains(id) {
            self.extra.clear();
        } else if let Some(old) = self.clip.filter(|old| *old != id) {
            // The dragged clip becomes the main selection; the old one stays selected.
            self.extra.retain(|extra| *extra != id);
            self.extra.push(old);
        }
        self.clip = Some(id);
    }

    /// The selected clips: the main selection and the clips that Ctrl+click added.
    pub(super) fn clips(&self) -> Vec<ClipId> {
        self.clip
            .into_iter()
            .chain(self.extra.iter().copied())
            .collect()
    }

    /// Tell if the clip `id` is selected.
    pub(super) fn contains(&self, id: ClipId) -> bool {
        self.clip == Some(id) || self.extra.contains(&id)
    }

    /// The index of the selected section in `sections`, or `None`.
    pub(super) fn section_index(&self, sections: &[Section]) -> Option<usize> {
        let selected = self.section.as_ref()?;
        sections
            .iter()
            .position(|s| s.start == selected.start && s.name == selected.name)
    }

    /// The position of the next paste: the insert position, else `play`.
    pub(super) fn paste_position(&self, play: f64) -> f64 {
        self.insert.unwrap_or(play)
    }
}

impl ArrangementUi {
    /// Put the start marker at the start of the first selected clip.
    pub(super) fn start_at_selection(&mut self, controller: &Controller) {
        if let Some((start, _)) = clips_span(controller, &self.selection.clips()) {
            self.marker.tick = start;
        }
    }

    /// Clear the section selection if something else is selected.
    pub(super) fn drop_section_selection(&mut self) {
        let selection = &mut self.selection;
        if selection.clip.is_some() || selection.range.is_some() || self.lanes.has_selection() {
            selection.section = None;
        }
    }
}

#[cfg(test)]
mod tests;
