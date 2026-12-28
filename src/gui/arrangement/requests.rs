//! What the window, the menus and the project file ask of the view.

use eframe::egui::{Pos2, Rect};
use sounder_core::time::TimeSignature;
use sounder_engine::{ChannelTarget, TrackId};
use sounder_model::{AutomationOwner, AutomationTarget, ClipId, Section};

use super::ArrangementUi;
use super::selection::clips_span;
use crate::controller::Controller;

/// The zoom and the scroll.
impl ArrangementUi {
    /// Tell if the views scroll with the play position ("Follow").
    pub fn follow(&self) -> bool {
        self.view.follow
    }

    /// Turn "Follow" on or off. The clip editor uses the same setting.
    pub fn set_follow(&mut self, follow: bool) {
        self.view.follow = follow;
    }

    /// Zoom in on the timeline by one step.
    pub fn zoom_in(&mut self) {
        self.view.zoom_in();
    }

    /// Zoom out on the timeline by one step.
    pub fn zoom_out(&mut self) {
        self.view.zoom_out();
    }

    /// Zoom so that the full arrangement fills the view.
    pub fn zoom_to_fit(&mut self, controller: &Controller) {
        self.view.zoom_to_fit(controller);
    }

    /// Zoom so that the time selection or the selected clips fill the view.
    /// Without a selection, zoom to fit.
    pub fn zoom_to_selection(&mut self, controller: &Controller) {
        match self.selected_span(controller) {
            Some((start, end)) => self.view.zoom_to(start, end),
            None => self.view.zoom_to_fit(controller),
        }
    }

    /// Zoom to the range from `start` to `end` (ticks) in the next frame that
    /// shows the view. "Follow" keeps its state.
    pub fn show_range_soon(&mut self, start: f64, end: f64) {
        self.view.show_range_soon(start, end);
    }

    /// Zoom to the full song in the next frame that shows the view. "Follow"
    /// keeps its state. A project with no clips keeps the zoom.
    pub fn fit_song_soon(&mut self) {
        self.view.fit_song_soon();
    }

    /// The zoom, the left edge in ticks and the vertical scroll in points.
    pub fn view_place(&self) -> (f32, f64, f32) {
        self.view.place()
    }

    /// Put a saved [`Self::view_place`] back. Values that are not numbers or
    /// out of the limits get the nearest correct value.
    pub fn set_view_place(&mut self, place: (f32, f64, f32)) {
        self.view.set_place(place);
    }

    /// Scroll the time to `tick` if it is not in the view.
    pub fn reveal_tick(&mut self, tick: f64) {
        self.view.reveal_tick(tick);
    }

    /// Scroll to `track` in the next frame.
    pub fn reveal_track(&mut self, track: TrackId) {
        self.reveal.track = Some(track);
    }

    /// Show the lane of `target` in the next frame: scroll to it and mark it.
    /// The rows of the return tracks and the master show for one of their lanes.
    pub fn reveal_lane(&mut self, owner: AutomationOwner, target: AutomationTarget) {
        self.reveal.lane = Some((owner, target));
        if owner.track().is_none() {
            self.channel_lanes = Some(true);
        }
    }
}

/// The places on the screen.
impl ArrangementUi {
    /// Tell if the view had no frame with tracks yet.
    pub fn rows_are_empty(&self) -> bool {
        self.rows.tracks.is_empty()
    }

    /// Give the track header of a channel in the last frame: the place for the
    /// window "Add automation". `None` if the header is not in the view.
    pub fn header_rect(&self, channel: ChannelTarget) -> Option<Rect> {
        let row = self.rows.of_channel(channel)?;
        let timeline = self.view.timeline;
        let column = Rect::from_x_y_ranges(
            timeline.left() - self.rows.header_width..=timeline.left(),
            timeline.y_range(),
        );
        let header = row.intersect(column);
        header.is_positive().then_some(header)
    }

    /// Give the track and the snapped position for a file drop at `position`, or `None`.
    pub fn drop_target(&self, position: Pos2, signature: TimeSignature) -> Option<(TrackId, f64)> {
        if !self.view.timeline.contains(position) {
            return None;
        }
        let mut rows = self.rows.tracks.iter();
        let (track, _) = rows.find(|(_, rect)| rect.contains(position))?;
        let tick = self.view.tick_of(position.x);
        Some((*track, self.grid.snapped(tick, signature)))
    }
}

/// The start marker.
impl ArrangementUi {
    /// The start marker in ticks: Space and Play start here.
    pub fn start_marker(&self) -> f64 {
        self.marker.tick
    }

    /// Put the start marker at `tick`.
    pub fn set_start_marker(&mut self, tick: f64) {
        self.marker.tick = tick.max(0.0);
    }

    /// Follow the song in each frame. With `pauses` the start marker goes to the
    /// place of a stop.
    pub fn follow_song(&mut self, controller: &Controller, pauses: bool) {
        self.marker.follow_song(controller, pauses);
    }
}

/// The selection.
impl ArrangementUi {
    /// Forget the selection and the markers of the project before.
    pub fn new_project(&mut self) {
        self.selection = super::Selection::default();
        self.marker.new_project();
    }

    /// Clear the clip selection, the time selection and the section selection.
    pub fn clear_selection(&mut self) {
        self.selection.clear();
    }

    /// The selected clip on the timeline, or `None`.
    pub fn selected_clip(&self) -> Option<ClipId> {
        self.selection.clip
    }

    /// The selected clips: the main selection and the clips that Ctrl+click added.
    pub(in crate::gui) fn selection(&self) -> Vec<ClipId> {
        self.selection.clips()
    }

    /// Select the clip `id` alone, as a click on it does.
    pub fn select_clip(&mut self, id: ClipId) {
        self.selection.select(&[id]);
    }

    /// Select pasted clips (track, clip, start and end), put the insert
    /// position at their end (the next paste goes after them), and scroll to
    /// them if they are out of view.
    pub fn select_pasted(&mut self, clips: &[(TrackId, ClipId, f64, f64)]) {
        let Some(&(track, ..)) = clips.first() else {
            return;
        };
        let start = clips.iter().map(|c| c.2).fold(f64::INFINITY, f64::min);
        let end = clips.iter().map(|c| c.3).fold(0.0, f64::max);
        let ids: Vec<ClipId> = clips.iter().map(|c| c.1).collect();
        self.selection.select(&ids);
        self.selection.track = Some(track);
        self.selection.insert = Some(end);
        self.marker.tick = start;
        self.view.reveal_range(start, end, 1.0);
    }

    /// Select the copies `ids` of a Ctrl+drag. The next paste goes after them.
    /// The view stays: the copies are under the pointer.
    pub fn select_copies(&mut self, controller: &Controller, ids: &[ClipId]) {
        let Some((start, end)) = clips_span(controller, ids) else {
            return;
        };
        self.selection.select(ids);
        let clip = self.selection.clip;
        self.selection.track = clip
            .and_then(|id| controller.project().clip(id))
            .map(|(track, _)| track);
        self.selection.insert = Some(end);
        self.marker.tick = start;
    }

    /// Select a section: Delete removes it, and the song starts there.
    pub fn select_section(&mut self, section: &Section) {
        self.selection.clear();
        self.lanes.clear();
        self.selection.section = Some(section.clone());
        self.marker.tick = section.start;
    }

    /// Move the time selection by `ticks`, after a duplicate of it.
    pub fn move_range(&mut self, ticks: f64) {
        if let Some(range) = &mut self.selection.range {
            range.start += ticks;
            range.end += ticks;
            self.selection.insert = Some(range.end);
            self.marker.tick = range.start;
        }
    }

    /// The track and the position in ticks of the next paste.
    pub fn paste_place(&self, play: f64) -> Option<(TrackId, f64)> {
        Some((self.selection.track?, self.selection.paste_position(play)))
    }

    /// Tell if something of the view is selected that is not a track: a clip, a
    /// time range, a section, or points or a range of an automation lane. The
    /// Delete key then acts on it and not on the selected track.
    pub fn takes_delete(&self) -> bool {
        self.selection.clip.is_some()
            || self.selection.range.is_some()
            || self.selection.section.is_some()
            || self.lanes.is_active()
    }

    /// Follow the track selection of the window: a paste goes to this track.
    pub fn select_track(&mut self, track: Option<TrackId>) {
        self.selection.track = track;
    }

    /// Go to `track` from the track before it: the time selection keeps its
    /// times and moves to the track, and the view scrolls to the track.
    pub fn follow_track(&mut self, track: TrackId) {
        if let Some(range) = &mut self.selection.range {
            range.tracks = vec![track];
        }
        self.reveal_track(track);
    }

    /// Give the loop range of "Loop this" (start and end in ticks): the time
    /// selection, else the range of the selected clips, on the snap grid.
    /// Gives `None` without a selection.
    pub fn loop_this(&self, controller: &Controller) -> Option<(f64, f64)> {
        let (start, end) = self.selected_span(controller)?;
        let signature = controller.settings().time_signature;
        Some(self.grid.loop_on_grid(start, end, signature))
    }

    /// The start and the end (ticks) of the time selection, else of the selected clips.
    fn selected_span(&self, controller: &Controller) -> Option<(f64, f64)> {
        match &self.selection.range {
            Some(range) => Some((range.start, range.end)),
            None => clips_span(controller, &self.selection.clips()),
        }
    }
}
