//! The time and the tracks that show: zoom, scroll, "Follow" and the scroll at the edges.

use eframe::egui::{self, Id, Pos2, Rect, Ui, Vec2b};
use sounder_core::time::TICKS_PER_QUARTER;

use crate::controller::Controller;
use crate::gui::edge_scroll;
use crate::gui::time_axis::{TimeAxis, zoom_for};

/// The default zoom in points for one quarter note.
const DEFAULT_ZOOM: f32 = 24.0;

/// The smallest zoom.
const MIN_ZOOM: f32 = 2.0;

/// The largest zoom.
const MAX_ZOOM: f32 = 400.0;

/// The part of the timeline that shows.
pub(in crate::gui) struct TimeView {
    /// The zoom in points for one quarter note.
    pub(in crate::gui) zoom: f32,
    /// The position at the left edge of the timeline, in ticks.
    pub(in crate::gui) scroll: f64,
    /// The vertical scroll of the tracks in points.
    pub(in crate::gui) track_scroll: f32,
    /// The timeline area of the last frame.
    pub(in crate::gui) timeline: Rect,
    /// The play position of the last frame: a jump of a stopped transport (a
    /// stop, "go to start") scrolls to the play head too.
    pub(in crate::gui) last_position: f64,
    /// The top of the ruler of the last frame.
    pub(super) ruler_top: f32,
    /// Tells if the view scrolls with the play head.
    pub(super) follow: bool,
    /// Tells if "Follow" waits after a drag until the play head is in the view
    /// again: the person sees the place of the drop.
    pub(super) follow_waits: bool,
    /// Tells if the next frame zooms to the full song: a project that opened
    /// with no saved view.
    fit_song: bool,
    /// The range that the next frame zooms to (see [`Self::show_range_soon`]).
    show_range: Option<(f64, f64)>,
}

impl Default for TimeView {
    fn default() -> Self {
        Self {
            zoom: DEFAULT_ZOOM,
            scroll: 0.0,
            track_scroll: 0.0,
            timeline: Rect::NOTHING,
            last_position: 0.0,
            ruler_top: 0.0,
            follow: true,
            follow_waits: false,
            fit_song: false,
            show_range: None,
        }
    }
}

impl TimeView {
    /// The time axis of the timeline.
    pub(super) fn axis(&self) -> TimeAxis {
        TimeAxis::new(self.timeline.left(), self.scroll, self.zoom)
    }

    /// The points for one tick.
    pub(super) fn points_per_tick(&self) -> f64 {
        self.axis().points_per_tick
    }

    /// The x position of a tick.
    pub(super) fn x_of(&self, tick: f64) -> f32 {
        self.axis().x_of(tick)
    }

    /// The tick at an x position.
    pub(super) fn tick_of(&self, x: f32) -> f64 {
        self.axis().tick_of(x)
    }

    /// The visible length of the timeline in ticks.
    pub(super) fn visible_ticks(&self) -> f64 {
        self.axis().ticks_in(self.timeline.width())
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
    fn shows_play_head(&self, position: f64) -> bool {
        (self.scroll..=self.scroll + self.visible_ticks() * 0.95).contains(&position)
    }

    /// Scroll the view one page when the play head leaves the visible range.
    fn follow_play_head(&mut self, position: f64) {
        if !self.shows_play_head(position) {
            self.scroll = (position - self.visible_ticks() * 0.05).max(0.0);
        }
    }

    /// Do "Follow" for the frame with the play head at `position`. `moves` tells that the
    /// play head runs, `held` that a drag scrolls the time.
    ///
    /// The play head stays in view while it plays, and after a stop or a jump of the
    /// stopped transport: a person who stops and presses Play sees the play head.
    pub(super) fn follow_song(&mut self, position: f64, moves: bool, held: bool) {
        let jumped = position != self.last_position;
        // A drag on the timeline holds the view, and the drop stays in the view.
        self.follow_waits = (self.follow_waits || held) && moves && !self.shows_play_head(position);
        if self.follow && !self.follow_waits && !held && (moves || jumped) {
            self.follow_play_head(position);
        }
        self.last_position = position;
    }

    /// Zoom in on the timeline by one step.
    pub(super) fn zoom_in(&mut self) {
        self.zoom = (self.zoom * 1.5).min(MAX_ZOOM);
    }

    /// Zoom out on the timeline by one step.
    pub(super) fn zoom_out(&mut self) {
        self.zoom = (self.zoom / 1.5).max(MIN_ZOOM);
    }

    /// Zoom and scroll so that the range from `start` to `end` (ticks) fills the view.
    pub(super) fn zoom_to(&mut self, start: f64, end: f64) {
        let width = f64::from(self.timeline.width().max(100.0)) * 0.95;
        let span = (end - start).max(f64::from(TICKS_PER_QUARTER));
        self.zoom = zoom_for(width, span).clamp(MIN_ZOOM, MAX_ZOOM);
        self.scroll = start.max(0.0);
        self.follow = false;
    }

    /// Zoom and scroll so that the range from `start` to `end` (ticks) fills
    /// the full width of the view. The zoom limits apply.
    pub(super) fn zoom_to_exact(&mut self, start: f64, end: f64) {
        let width = f64::from(self.timeline.width().max(1.0));
        let span = (end - start).max(1.0);
        self.zoom = zoom_for(width, span).clamp(MIN_ZOOM, MAX_ZOOM);
        self.scroll = start.max(0.0);
    }

    /// Zoom so that the full arrangement fills the view.
    pub(super) fn zoom_to_fit(&mut self, controller: &Controller) {
        let end = controller
            .project()
            .arrangement_end(controller.settings().tempo);
        self.zoom_to(0.0, end.max(f64::from(TICKS_PER_QUARTER) * 16.0));
    }

    /// Zoom to the range from `start` to `end` (ticks) in the next frame that
    /// shows the view. "Follow" keeps its state.
    pub(super) fn show_range_soon(&mut self, start: f64, end: f64) {
        self.show_range = Some((start, end));
    }

    /// Zoom to the full song in the next frame that shows the view. "Follow"
    /// keeps its state. A project with no clips keeps the zoom.
    pub(super) fn fit_song_soon(&mut self) {
        self.fit_song = true;
    }

    /// Do the zoom of [`Self::fit_song_soon`] or [`Self::show_range_soon`], when
    /// the size of the timeline is known.
    pub(super) fn fit_song_now(&mut self, controller: &Controller) {
        let follow = self.follow;
        if let Some((start, end)) = self.show_range.take() {
            self.zoom_to(start, end);
            self.fit_song = false;
        }
        let tempo = controller.settings().tempo;
        if std::mem::take(&mut self.fit_song) && controller.project().arrangement_end(tempo) > 0.0 {
            self.zoom_to_fit(controller);
        }
        self.follow = follow;
    }

    /// The zoom, the left edge in ticks and the vertical scroll in points.
    pub(super) fn place(&self) -> (f32, f64, f32) {
        (self.zoom, self.scroll, self.track_scroll)
    }

    /// Put a saved [`Self::place`] back. Values that are not numbers or
    /// out of the limits get the nearest correct value.
    pub(super) fn set_place(&mut self, (zoom, scroll, tracks): (f32, f64, f32)) {
        let number = |value: f64, or: f64| if value.is_finite() { value } else { or };
        self.zoom = (number(zoom.into(), DEFAULT_ZOOM.into()) as f32).clamp(MIN_ZOOM, MAX_ZOOM);
        self.scroll = number(scroll, 0.0).max(0.0);
        // The view clamps the vertical scroll to the height of the tracks.
        self.track_scroll = number(tracks.into(), 0.0).max(0.0) as f32;
        self.fit_song = false;
    }

    /// Scroll the time to `tick` if it is not in the view.
    pub(super) fn reveal_tick(&mut self, tick: f64) {
        // A tick at the right edge shows nothing of its bar.
        self.reveal_range(tick, tick, 0.9);
    }

    /// Scroll the time to `start` if the range from `start` to `end` (ticks) is not in the
    /// first `part` of the view.
    pub(super) fn reveal_range(&mut self, start: f64, end: f64, part: f64) {
        let visible = self.visible_ticks();
        if visible > 0.0 && (start < self.scroll || end > self.scroll + visible * part) {
            self.scroll = (start - visible / 8.0).max(0.0);
        }
    }

    /// Scroll so that the lane in `span` (its track, its top and its bottom, in
    /// points from the top of the rows) is in the view, with its track if both fit.
    pub(super) fn scroll_to_rows(&mut self, [track, top, bottom]: [f32; 3]) {
        let view = self.timeline.height();
        let first = if bottom - track <= view { track } else { top };
        if bottom > self.track_scroll + view {
            self.track_scroll = bottom - view;
        }
        self.track_scroll = self.track_scroll.min(first);
    }

    /// Scroll and zoom with the mouse wheel over `response`. Give the factor for all track
    /// heights of Alt and the wheel, or `None`.
    pub(super) fn take_wheel(&mut self, ui: &Ui, response: &egui::Response) -> Option<f32> {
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
            let left = self.timeline.left();
            let anchor_x = pointer.map_or(left, |p| p.x.max(left));
            let anchor = self.tick_of(anchor_x);
            self.zoom = (self.zoom * zoom).clamp(MIN_ZOOM, MAX_ZOOM);
            self.scroll = self.axis().scroll_for(anchor, anchor_x);
            return None;
        }
        let horizontal = if shift { scroll.y + scroll.x } else { scroll.x };
        if horizontal != 0.0 {
            self.scroll = (self.scroll - self.axis().ticks_in(horizontal)).max(0.0);
        }
        if !shift && scroll.y != 0.0 {
            self.track_scroll -= scroll.y;
        }
        None
    }

    /// Scroll the time and the tracks on `axes` while a drag is at an edge of the
    /// timeline. `max_scroll` is the end of the tracks.
    pub(super) fn scroll_at_edges(&mut self, ui: &Ui, axes: Vec2b, max_scroll: f32) {
        let points_per_tick = self.points_per_tick();
        edge_scroll::scroll_time(
            ui.ctx(),
            Id::unique("arrangement"),
            axes,
            self.timeline,
            points_per_tick,
            // The time has no end at the right, as with the wheel.
            (&mut self.scroll, f64::INFINITY),
            (&mut self.track_scroll, max_scroll),
        );
    }
}

#[cfg(test)]
mod tests;
