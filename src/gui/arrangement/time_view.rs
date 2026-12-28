//! The time and the tracks that show: zoom, scroll, "Follow" and the scroll at the edges.

use eframe::egui::{self, DragAndDrop, Id, Pos2, Rect, Ui, Vec2b};
use sounder_core::time::TICKS_PER_QUARTER;

use super::ArrangementUi;
use super::clip_drag::DragKind;
use super::selection::clips_span;
use crate::controller::Controller;
use crate::gui::devices;
use crate::gui::edge_scroll;
use crate::gui::envelope::TimeAxis;
use crate::gui::mixer::TrackDrag;

/// The default and the limits of the zoom, in points for one quarter note.
pub(super) const DEFAULT_ZOOM: f32 = 24.0;

const MIN_ZOOM: f32 = 2.0;

const MAX_ZOOM: f32 = 400.0;

/// Scroll and zoom with the mouse wheel. Give the factor for all track
/// heights of Alt and the wheel, or `None`.
pub(super) fn handle_wheel(
    ui: &Ui,
    response: &egui::Response,
    state: &mut ArrangementUi,
) -> Option<f32> {
    if !response.contains_pointer() {
        return None;
    }
    let (scroll, zoom, shift, alt, pointer) = ui.input(|input| {
        (
            input.smooth_scroll_delta,
            input.zoom_delta(),
            input.modifiers.shift,
            input.modifiers.alt,
            input.pointer.hover_pos(),
        )
    });
    if alt {
        let delta = scroll.y + scroll.x;
        // 100 points of wheel make the tracks 1.5 times higher.
        return (delta != 0.0).then(|| 1.5_f32.powf(delta / 100.0));
    }
    if (zoom - 1.0).abs() > f32::EPSILON {
        // Zoom around the pointer: the tick under the pointer stays in place.
        let anchor_x = pointer.map_or(state.timeline.left(), |p| p.x.max(state.timeline.left()));
        let anchor = state.tick_of(anchor_x);
        state.zoom = (state.zoom * zoom).clamp(MIN_ZOOM, MAX_ZOOM);
        state.scroll = (anchor
            - f64::from(anchor_x - state.timeline.left()) / state.points_per_tick())
        .max(0.0);
        return None;
    }
    let horizontal = if shift { scroll.y + scroll.x } else { scroll.x };
    if horizontal != 0.0 {
        state.scroll = (state.scroll - f64::from(horizontal) / state.points_per_tick()).max(0.0);
    }
    if !shift && scroll.y != 0.0 {
        state.track_scroll -= scroll.y;
    }
    None
}

/// Scroll the view one page when the play head leaves the visible range.
pub(super) fn follow_play_head(state: &mut ArrangementUi, position: f64) {
    if !state.shows_play_head(position) {
        state.scroll = (position - state.visible_ticks() * 0.05).max(0.0);
    }
}

/// Give the axes on which the drag of this frame scrolls the view in `area` at its edges.
///
/// A drag that starts on the timeline scrolls also past an edge. A dragged item
/// scrolls only over the rows, because other views and panels take it too.
pub(super) fn drag_axes(ui: &Ui, state: &ArrangementUi, area: Rect) -> Vec2b {
    let (down, pointer, shift) = ui.input(|i| {
        (
            i.pointer.primary_down(),
            i.pointer.latest_pos(),
            i.modifiers.shift,
        )
    });
    let Some(pointer) = pointer.filter(|_| down) else {
        return Vec2b::FALSE;
    };
    if let Some(drag) = state.drag {
        // Over the view the clip is on its way to a tab.
        return Vec2b::new(true, drag.kind == DragKind::Move).and(pointer.y >= area.top());
    }
    if let Some(drag) = state.row_drag {
        return Vec2b::new(true, drag.band || shift);
    }
    if state.loop_drag.is_some()
        || state.clip_draw.is_some()
        || state.comp_drag.is_some()
        || state.tempo_drag.is_some()
        || state.locator_drag.is_some()
        || state.section_drag.is_some()
        || state.lanes.drags_time()
    {
        return Vec2b::new(true, false);
    }
    let ctx = ui.ctx();
    if !DragAndDrop::has_any_payload(ctx) {
        return Vec2b::FALSE;
    }
    // Only the headers take a track and a device.
    let headers = DragAndDrop::has_payload_of_type::<TrackDrag>(ctx)
        || DragAndDrop::has_payload_of_type::<devices::DeviceDrag>(ctx);
    let rows = area.with_min_y(state.timeline.top());
    Vec2b::new(
        !headers && ui.rect_contains_pointer(state.timeline),
        ui.rect_contains_pointer(rows),
    )
}

/// Scroll the time and the tracks on `axes` while a drag is at an edge of the
/// timeline. `max_scroll` is the end of the tracks.
pub(super) fn scroll_at_edges(ui: &Ui, state: &mut ArrangementUi, axes: Vec2b, max_scroll: f32) {
    let points_per_tick = state.points_per_tick();
    edge_scroll::scroll_time(
        ui.ctx(),
        Id::unique("arrangement"),
        axes,
        state.timeline,
        points_per_tick,
        // The time has no end at the right, as with the wheel.
        (&mut state.scroll, f64::INFINITY),
        (&mut state.track_scroll, max_scroll),
    );
}

impl ArrangementUi {
    /// The points for one tick.
    pub(super) fn points_per_tick(&self) -> f64 {
        f64::from(self.zoom) / f64::from(TICKS_PER_QUARTER)
    }

    pub(super) fn x_of(&self, tick: f64) -> f32 {
        self.timeline.left() + ((tick - self.scroll) * self.points_per_tick()) as f32
    }

    pub(super) fn tick_of(&self, x: f32) -> f64 {
        self.scroll + f64::from(x - self.timeline.left()) / self.points_per_tick()
    }

    /// Give the place in the timeline that is nearest to `pointer`.
    pub(super) fn in_view(&self, pointer: Pos2) -> Pos2 {
        edge_scroll::in_view(self.timeline, pointer)
    }

    /// The tick of a drag with the pointer at `pointer`: past an edge, the tick of the edge.
    pub(super) fn drag_tick(&self, pointer: Pos2) -> f64 {
        self.tick_of(self.in_view(pointer).x)
    }

    /// Tell if the play head at `position` is in the part of the view that "Follow" keeps.
    pub(super) fn shows_play_head(&self, position: f64) -> bool {
        (self.scroll..=self.scroll + self.visible_ticks() * 0.95).contains(&position)
    }

    /// The time axis of the timeline, for the automation lanes.
    pub(super) fn axis(&self) -> TimeAxis {
        TimeAxis {
            left: self.timeline.left(),
            scroll: self.scroll,
            points_per_tick: self.points_per_tick(),
        }
    }

    /// Tell if the views scroll with the play position ("Follow").
    pub fn follow(&self) -> bool {
        self.follow
    }

    /// Turn "Follow" on or off. The clip editor uses the same setting.
    pub fn set_follow(&mut self, follow: bool) {
        self.follow = follow;
    }

    /// Zoom in on the timeline by one step.
    pub fn zoom_in(&mut self) {
        self.zoom = (self.zoom * 1.5).min(MAX_ZOOM);
    }

    /// Zoom out on the timeline by one step.
    pub fn zoom_out(&mut self) {
        self.zoom = (self.zoom / 1.5).max(MIN_ZOOM);
    }

    /// Zoom and scroll so that the range from `start` to `end` (ticks) fills the view.
    fn zoom_to(&mut self, start: f64, end: f64) {
        let width = f64::from(self.timeline.width().max(100.0)) * 0.95;
        let span = (end - start).max(f64::from(TICKS_PER_QUARTER));
        let zoom = (width / span * f64::from(TICKS_PER_QUARTER)) as f32;
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.scroll = start.max(0.0);
        self.follow = false;
    }

    /// Zoom and scroll so that the range from `start` to `end` (ticks) fills
    /// the full width of the view. The zoom limits apply.
    pub(super) fn zoom_to_exact(&mut self, start: f64, end: f64) {
        let width = f64::from(self.timeline.width().max(1.0));
        let span = (end - start).max(1.0);
        let zoom = (width / span * f64::from(TICKS_PER_QUARTER)) as f32;
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.scroll = start.max(0.0);
    }

    /// Zoom to the range from `start` to `end` (ticks) in the next frame that
    /// shows the view. "Follow" keeps its state.
    pub fn show_range_soon(&mut self, start: f64, end: f64) {
        self.show_range = Some((start, end));
    }

    /// Zoom to the full song in the next frame that shows the view. "Follow"
    /// keeps its state. A project with no clips keeps the zoom.
    pub fn fit_song_soon(&mut self) {
        self.fit_song = true;
    }

    /// Do the zoom of [`Self::fit_song_soon`] or [`Self::show_range_soon`], when
    /// the size of the timeline is known.
    pub(super) fn fit_song_now(&mut self, controller: &Controller) {
        if let Some((start, end)) = self.show_range.take() {
            let follow = self.follow;
            self.zoom_to(start, end);
            self.follow = follow;
            self.fit_song = false;
        }
        if !std::mem::take(&mut self.fit_song) {
            return;
        }
        let project = controller.project();
        if project.arrangement_end(controller.settings().tempo) > 0.0 {
            let follow = self.follow;
            self.zoom_to_fit(controller);
            self.follow = follow;
        }
    }

    /// The zoom, the left edge in ticks and the vertical scroll in points.
    pub fn view_place(&self) -> (f32, f64, f32) {
        (self.zoom, self.scroll, self.track_scroll)
    }

    /// Put a saved [`Self::view_place`] back. Values that are not numbers or
    /// out of the limits get the nearest correct value.
    pub fn set_view_place(&mut self, (zoom, scroll, tracks): (f32, f64, f32)) {
        let number = |value: f64, or: f64| if value.is_finite() { value } else { or };
        self.zoom = (number(zoom.into(), DEFAULT_ZOOM.into()) as f32).clamp(MIN_ZOOM, MAX_ZOOM);
        self.scroll = number(scroll, 0.0).max(0.0);
        // The view clamps the vertical scroll to the height of the tracks.
        self.track_scroll = number(tracks.into(), 0.0).max(0.0) as f32;
        self.fit_song = false;
    }

    /// Scroll the time to `tick` if it is not in the view.
    pub fn reveal_tick(&mut self, tick: f64) {
        let visible = f64::from(self.timeline.width()) / self.points_per_tick();
        // A tick at the right edge shows nothing of its bar.
        if visible > 0.0 && (tick < self.scroll || tick > self.scroll + visible * 0.9) {
            self.scroll = (tick - visible / 8.0).max(0.0);
        }
    }

    /// Zoom so that the full arrangement fills the view.
    pub fn zoom_to_fit(&mut self, controller: &Controller) {
        let end = controller
            .project()
            .arrangement_end(controller.settings().tempo);
        self.zoom_to(0.0, end.max(f64::from(TICKS_PER_QUARTER) * 16.0));
    }

    /// Zoom so that the time selection or the selected clips fill the view.
    /// Without a selection, zoom to fit.
    pub fn zoom_to_selection(&mut self, controller: &Controller) {
        let range = self.range.as_ref().map(|range| (range.start, range.end));
        match range.or_else(|| clips_span(controller, &self.selection())) {
            Some((start, end)) => self.zoom_to(start, end),
            None => self.zoom_to_fit(controller),
        }
    }

    /// The visible length of the timeline in ticks.
    pub(super) fn visible_ticks(&self) -> f64 {
        f64::from(self.timeline.width()) / self.points_per_tick()
    }
}

#[cfg(test)]
mod tests;
