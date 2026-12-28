//! The drags that can run on the view.

use eframe::egui::{DragAndDrop, Rect, Ui, Vec2b};
use sounder_engine::TrackId;
use sounder_model::{MAX_TRACK_HEIGHT, MIN_TRACK_HEIGHT, TrackModel};

use super::clip_drag::{ClipDrag, DragKind};
use super::selection::RowDrag;
use super::{ArrangementUi, ROW_HEIGHT};
use crate::gui::devices::DeviceDrag;
use crate::gui::mixer::TrackDrag;

/// The state of each drag of the view. The overview and the automation lanes keep their own.
///
/// `egui` drags one widget at a time, but this is not one `enum`: after a slow frame the
/// release of one drag and the start of the next one come in the same frame. Then the state
/// of both is needed, because the old widget can come after the new one.
#[derive(Default)]
pub(super) struct Drags {
    /// A drag of a clip or of its edge.
    pub(super) clip: Option<ClipDrag>,
    /// A drag on an empty place of a row that selects a time range or clips.
    pub(super) row: Option<RowDrag>,
    /// The new MIDI clip that a drag in Draw mode draws: the track and the snapped start tick.
    pub(super) new_clip: Option<(TrackId, f64)>,
    /// The start of a loop drag on the ruler, in ticks.
    pub(super) loop_start: Option<f64>,
    /// The tick of the last scrub of the ruler while Shift+drag runs.
    pub(super) scrub: Option<f64>,
    /// A drag of a locator: index and tick.
    pub(super) locator: Option<(usize, f64)>,
    /// A drag of a tempo point: index, tick and tempo.
    pub(super) tempo: Option<(usize, f64, f64)>,
    /// The index of the section that a drag on the section bar moves.
    pub(super) section: Option<usize>,
    /// The tick of the press of a drag over a take lane.
    pub(super) comp: Option<f64>,
    /// A drag of the bottom edge of a track header: the track and its new
    /// clip row height (not clamped yet).
    pub(super) height: Option<(TrackId, f32)>,
}

impl Drags {
    /// End the drags that left the view: a drop into the Session view after a tab change
    /// gives no release here. A height and a scrub end only at their own widget.
    fn end_lost(&mut self) {
        *self = Self {
            height: self.height,
            scrub: self.scrub,
            ..Self::default()
        };
    }

    /// Tell if a drag runs that scrolls the time, but not the tracks.
    fn scrolls_time(&self) -> bool {
        self.loop_start.is_some()
            || self.new_clip.is_some()
            || self.comp.is_some()
            || self.tempo.is_some()
            || self.locator.is_some()
            || self.section.is_some()
    }

    /// The height of the clip row of `track`: the height of a running edge
    /// drag, the height of the track or the default height.
    pub(super) fn row_height(&self, track: &TrackModel) -> f32 {
        match self.height {
            Some((id, height)) if id == track.id => {
                height.clamp(MIN_TRACK_HEIGHT, MAX_TRACK_HEIGHT)
            }
            _ => track.height.unwrap_or(ROW_HEIGHT),
        }
    }
}

/// End the drags that left the view, if no button is down.
pub(super) fn end_lost_drags(ui: &Ui, state: &mut ArrangementUi) {
    if ui.input(|i| !i.pointer.any_down() && !i.pointer.any_released()) {
        state.drags.end_lost();
        state.lanes.end_drag();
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
    if let Some(drag) = state.drags.clip {
        // Over the view the clip is on its way to a tab.
        return Vec2b::new(true, drag.kind == DragKind::Move).and(pointer.y >= area.top());
    }
    if let Some(drag) = state.drags.row {
        return Vec2b::new(true, drag.band || shift);
    }
    if state.drags.scrolls_time() || state.lanes.drags_time() {
        return Vec2b::new(true, false);
    }
    let ctx = ui.ctx();
    if !DragAndDrop::has_any_payload(ctx) {
        return Vec2b::FALSE;
    }
    // Only the headers take a track and a device.
    let headers = DragAndDrop::has_payload_of_type::<TrackDrag>(ctx)
        || DragAndDrop::has_payload_of_type::<DeviceDrag>(ctx);
    let rows = area.with_min_y(state.view.timeline.top());
    Vec2b::new(
        !headers && ui.rect_contains_pointer(state.view.timeline),
        ui.rect_contains_pointer(rows),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_drag_ends_but_not_a_height_and_a_scrub() {
        let mut drags = Drags {
            comp: Some(1.0),
            section: Some(0),
            scrub: Some(2.0),
            height: Some((TrackId(1), 500.0)),
            ..Drags::default()
        };
        assert!(drags.scrolls_time());
        drags.end_lost();
        assert!(!drags.scrolls_time());
        assert_eq!(drags.scrub, Some(2.0));
        // The row shows the height of the drag in the limits.
        let mut project = sounder_model::Project::new();
        let track = project.add_track("a");
        let track = project.track(track).unwrap();
        assert_eq!(drags.height.map(|(id, _)| id), Some(track.id));
        assert_eq!(drags.row_height(track), MAX_TRACK_HEIGHT);
        drags.height = None;
        assert_eq!(drags.row_height(track), ROW_HEIGHT);
    }
}
