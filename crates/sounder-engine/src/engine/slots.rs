//! The commands for the clip slots: presses, stops and recordings, with the transport.

use sounder_model::TrackId;

use super::Engine;

impl Engine {
    /// Press a clip slot. A clip starts the transport.
    pub(super) fn press_slot(&mut self, track: TrackId, slot: usize) {
        let counting = self.count_in.is_some();
        let waited = self.graph.waits_record();
        if self.transport.is_playing() || self.graph.has_clip(track, slot) {
            let now = counting || self.start_transport();
            self.graph.press_slot(track, slot, now);
        } else if counting {
            self.graph.cancel_waiting(Some(track));
        }
        self.drop_line_request(waited);
    }

    /// Release a clip slot.
    pub(super) fn release_slot(&mut self, track: TrackId, slot: usize) {
        let stopped = !self.transport.is_playing();
        self.graph.release_slot(track, slot, stopped);
    }

    /// Start the transport if a slot waits for it. See [`Command::StartGrid`](super::Command::StartGrid).
    pub(super) fn start_grid(&mut self) {
        if self.count_in.is_none() && self.graph.session_waits() {
            self.start_transport();
        }
    }

    /// Stop the clips of `track`, or of all tracks with `None`.
    pub(super) fn stop_clips(&mut self, track: Option<TrackId>) {
        if self.transport.is_playing() {
            self.graph.stop_clips(track);
        } else {
            self.graph.cancel_waiting(track);
        }
        if track.is_none() {
            self.scenes.clear();
        }
    }

    /// Record notes into an empty slot.
    pub(super) fn record_slot(&mut self, track: TrackId, slot: usize) {
        // During a count-in the recording starts with the play.
        let counting = self.count_in.is_some();
        self.scenes.drop_order();
        self.count_in_grid |= counting && !self.recording;
        let now = counting || self.start_transport();
        self.graph.record_slot(track, slot, now);
    }

    /// Cancel the recording of `track` and the launch of its line.
    pub(super) fn cancel_record(&mut self, track: TrackId) {
        let waited = self.graph.waits_record();
        self.graph.cancel_record(track);
        self.drop_line_request(waited);
    }

    /// Play a slot clip as if it started at `tick`. See [`Command::PlaySlotFrom`](super::Command::PlaySlotFrom).
    pub(super) fn play_slot_from(&mut self, track: TrackId, slot: usize, tick: f64) {
        // The user can stop the transport before the clip is ready.
        if self.transport.is_playing() {
            self.graph.play_slot_from(track, slot, tick);
        }
    }
}
