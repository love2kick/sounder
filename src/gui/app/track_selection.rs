//! The selected track or channel of the window, and the tracks that came new.

use sounder_engine::{ChannelTarget, TrackId};
use sounder_model::Project;

/// The selected track or channel, and what the window knows about new tracks.
#[derive(Default)]
pub(in crate::gui) struct TrackSelection {
    /// The track that a click on its header selected: the target of the Delete key.
    track: Option<TrackId>,
    /// The return track or the master that a click in the mixer selected. Then no
    /// track is selected: Delete removes nothing.
    bus: Option<ChannelTarget>,
    /// The tracks of the last frame. A track that comes new selects itself.
    known: Vec<TrackId>,
    /// The new tracks of this window with the track that was selected before.
    /// An undo selects it again.
    added: Vec<(TrackId, Option<TrackId>)>,
}

impl TrackSelection {
    /// The selected track.
    pub(in crate::gui) fn track(&self) -> Option<TrackId> {
        self.track
    }

    /// The selected return track or the master.
    pub(super) fn bus(&self) -> Option<ChannelTarget> {
        self.bus
    }

    /// The selected channel: a track, a return track or the master.
    pub(in crate::gui) fn channel(&self) -> Option<ChannelTarget> {
        self.bus.or_else(|| self.track.map(ChannelTarget::Track))
    }

    /// Select a track.
    pub(super) fn select_track(&mut self, track: TrackId) {
        self.track = Some(track);
        self.bus = None;
    }

    /// Select a return track or the master. Then no track is selected.
    pub(super) fn select_bus(&mut self, bus: ChannelTarget) {
        self.track = None;
        self.bus = Some(bus);
    }

    /// Select no return track and not the master.
    pub(super) fn leave_bus(&mut self) {
        self.bus = None;
    }

    /// Give the selected track, and select no track.
    pub(super) fn take_track(&mut self) -> Option<TrackId> {
        self.track.take()
    }

    /// Select nothing in place of a channel that is gone.
    pub(super) fn drop_lost(&mut self, project: &Project) {
        // A removed track (also by undo) is not selected.
        self.track = self.track.filter(|id| project.track(*id).is_some());
        self.bus = self.bus.filter(|target| project.channel(*target).is_some());
    }

    /// Select nothing and know no track: another project opened.
    pub(in crate::gui) fn new_project(&mut self) {
        self.track = None;
        self.bus = None;
        self.known.clear();
    }

    /// The tracks of the last frame.
    pub(super) fn known(&self) -> &[TrackId] {
        &self.known
    }

    /// Keep the tracks of this frame: they are not new in the next one.
    pub(in crate::gui) fn set_known(&mut self, tracks: Vec<TrackId>) {
        self.known = tracks;
    }

    /// Remember the new track `new`, and the track `start` from which the person added it.
    /// Without `start`, this is the selected track.
    pub(super) fn note_added(&mut self, new: TrackId, start: Option<TrackId>) {
        let start = start.or(self.track);
        // The ID of a track that an undo took away can come again.
        self.added.retain(|(id, _)| *id != new);
        self.added.push((new, start));
    }

    /// Tell if the person added `track` in this window.
    pub(super) fn is_added(&self, track: TrackId) -> bool {
        self.added.iter().any(|(id, _)| *id == track)
    }

    /// The track from which the person added `track`.
    pub(super) fn start_of(&self, track: TrackId) -> Option<TrackId> {
        let start = self.added.iter().find(|(id, _)| *id == track);
        start.and_then(|(_, start)| *start)
    }

    /// Forget which tracks the person added.
    pub(super) fn forget_added(&mut self) {
        self.added.clear();
    }

    /// Put the selected track of a test, and nothing else.
    #[cfg(test)]
    pub(in crate::gui) fn put_track(&mut self, track: Option<TrackId>) {
        self.track = track;
    }
}
