//! The recording of notes into a slot.

use super::launch::Launch;
use super::pending::{FireAt, Pending};
use super::{FULL_VELOCITY, GRID_EPSILON, Queued, SessionLane};
use crate::clip::TransportFrame;

/// A recording that ended. The UI thread makes the clip from the recorded notes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FinishedRecording {
    /// The slot (scene index).
    pub slot: usize,
    /// The transport position of the recording start in ticks.
    pub start: f64,
    /// The transport position of the recording end in ticks. Notes that are
    /// held end here.
    pub end: f64,
    /// The length of the clip in ticks. It is longer than the recording if the
    /// user stopped a recording with a length.
    pub length: f64,
}

/// The length of a recording that ends by itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RecordSpan {
    /// The length in ticks.
    pub length: f64,
    /// The ticks of one bar: a press ends the recording at the next bar.
    pub bar: f64,
}

/// A recording in progress.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Recording {
    pub(super) slot: usize,
    pub(super) start: f64,
    /// The length, or `None` for a recording until a press.
    pub(super) span: Option<RecordSpan>,
}

impl SessionLane {
    /// Give the recording that ended since the last call, or `None`. A
    /// recording waits until the heard position is at its end: the notes until
    /// then belong to it.
    pub(crate) fn take_finished(&mut self) -> Option<FinishedRecording> {
        let heard = self.position - self.read_ahead;
        let waits = |f: &FinishedRecording| {
            self.transport_playing
                && self.finished_in == self.generation
                && heard + GRID_EPSILON < f.end
        };
        if self.finished.as_ref().is_some_and(waits) {
            return None;
        }
        self.finished.take()
    }

    /// Tell if a recording waits for its start.
    pub(crate) fn waits_record(&self) -> bool {
        (self.pending).is_some_and(|p| matches!(p.action, Queued::Record(_)))
    }

    /// Tell if the lane records into a slot, also the notes of the read-ahead
    /// at the end, or waits for the start of a recording.
    pub(crate) fn takes_record(&self) -> bool {
        self.recording.is_some() || self.finished.is_some() || self.waits_record()
    }

    /// Tell if a live event at `tick` belongs to a recording that runs or that
    /// ended ahead of the heard position.
    pub(crate) fn records_at(&self, tick: f64) -> bool {
        self.recording.is_some() || self.finished.is_some_and(|f| tick < f.end)
    }

    /// Keep a finished recording for the next report.
    pub(crate) fn keep_finished(&mut self, finished: FinishedRecording) {
        self.finished = Some(finished);
    }

    /// The slot (scene index) that records now, or `None`.
    pub(crate) fn recording_slot(&self) -> Option<usize> {
        self.recording.map(|r| r.slot)
    }

    /// The UI thread used the last recording: no clip comes any more.
    pub(crate) fn recording_taken(&mut self) {
        self.awaits_clip = false;
    }

    /// Start to record into a slot at the next grid step. The UI thread checks
    /// that the slot is empty and the track is a MIDI track.
    pub(crate) fn record(&mut self, slot: usize, now: bool) {
        self.repeat = None;
        self.request(Queued::Record(slot), now);
    }

    /// Record into a slot for the length of `span`. With `pass` (the length and
    /// the start of the line that plays), the recording starts at the next pass
    /// of the line. Without it, [`SessionLane::launch_at`] of the line gives the start.
    pub(crate) fn record_span(&mut self, slot: usize, span: RecordSpan, pass: Option<(f64, f64)>) {
        self.repeat = None;
        self.pending = Some(Pending {
            span: Some(span),
            pass,
            ..Pending::new(Queued::Record(slot), FireAt::NextStep)
        });
        self.dirty = true;
    }

    /// Cancel a recording that waits for the grid or runs. The recording
    /// gives no [`FinishedRecording`].
    pub(crate) fn cancel_record(&mut self) {
        if self
            .pending
            .is_some_and(|p| matches!(p.action, Queued::Record(_)))
        {
            self.pending = None;
            self.dirty = true;
        }
        if self.recording.take().is_some() {
            self.dirty = true;
        }
    }

    /// End a recording with a length at its end tick and launch the clip that
    /// the UI thread prepared, if it is there.
    pub(super) fn update_recording(&mut self, transport: &TransportFrame) {
        let Some(Recording {
            slot,
            start,
            span: Some(span),
        }) = self.recording
        else {
            return;
        };
        let tick = start + span.length;
        if transport.position + GRID_EPSILON < tick {
            return;
        }
        self.end_recording(tick);
        if self.has_clip(slot) {
            self.looped_at = Some(tick);
            self.fire_launch(Launch {
                slot,
                tick,
                generation: transport.generation,
                grid: None,
                legato: false,
                velocity: FULL_VELOCITY,
            });
        }
    }

    /// End the recording at `tick`, if a recording runs.
    pub(super) fn end_recording(&mut self, tick: f64) {
        if let Some(recording) = self.recording.take() {
            let end = match recording.span {
                Some(span) => tick.min(recording.start + span.length),
                None => tick,
            };
            self.finished = Some(FinishedRecording {
                slot: recording.slot,
                start: recording.start,
                end,
                length: recording.span.map_or(end - recording.start, |s| s.length),
            });
            self.finished_in = self.generation;
            self.awaits_clip = true;
            self.dirty = true;
        }
    }
}
