//! The presses, the releases and the other requests of the user for a lane.

use sounder_model::LaunchMode;

use super::pending::{FireAt, Pending};
use super::recording::Recording;
use super::{FULL_VELOCITY, GRID_EPSILON, Queued, SessionLane};

impl SessionLane {
    /// Forget the action that waits.
    pub(crate) fn cancel_waiting(&mut self) {
        self.repeat = None;
        if self.pending.take().is_some() {
            self.dirty = true;
        }
    }

    /// Change the launch mode of a slot. Give `false` if the slot is empty.
    pub(crate) fn set_mode(&mut self, slot: usize, mode: LaunchMode) -> bool {
        match self.slots.get_mut(slot).and_then(Option::as_mut) {
            Some(node) => {
                node.mode = mode;
                true
            }
            None => false,
        }
    }

    /// Handle a press on a slot. `now` fires the action at the next frame.
    ///
    /// A press on the slot that records ends the recording. A press on a slot
    /// that waits to record cancels the recording. A recording with a length ends
    /// at its next bar. In toggle mode, a press also cancels the start or the
    /// stop that waits.
    pub(crate) fn press(&mut self, slot: usize, now: bool) {
        let position = self.position;
        match &mut self.recording {
            Some(Recording {
                slot: records,
                start,
                span: Some(span),
            }) if *records == slot => {
                let bars = ((position - *start - GRID_EPSILON) / span.bar)
                    .ceil()
                    .max(1.0);
                span.length = span.length.min(bars * span.bar);
                self.dirty = true;
                return;
            }
            Some(recording) if recording.slot == slot => {
                self.request(Queued::EndRecord, now);
                return;
            }
            _ => {}
        }
        if self.pending.map(|p| p.action) == Some(Queued::Record(slot)) {
            self.pending = None;
            self.dirty = true;
            return;
        }
        let Some((mode, quantization)) = self
            .slots
            .get(slot)
            .and_then(Option::as_ref)
            .map(|n| (n.mode, n.launch.quantization))
        else {
            self.request(Queued::Stop, now);
            return;
        };
        let launch = |lane: &mut Self| lane.request_with(Queued::Launch(slot), now, quantization);
        match mode {
            LaunchMode::Trigger | LaunchMode::Gate => launch(self),
            LaunchMode::Toggle => {
                let queued = self.pending.map(|p| p.action) == Some(Queued::Launch(slot));
                let plays = self.playing == Some(slot);
                if queued || plays && self.pending.is_some() {
                    self.pending = None;
                    self.dirty = true;
                } else if plays {
                    self.request(Queued::Stop, now);
                } else {
                    launch(self);
                }
            }
            LaunchMode::Repeat => {
                self.repeat = Some(slot);
                launch(self);
            }
        }
    }

    /// Handle the release of a slot. `stopped` tells that the transport does
    /// not play: then a launch that waits for the play does not start.
    pub(crate) fn release(&mut self, slot: usize, stopped: bool) {
        let Some(mode) = self
            .slots
            .get(slot)
            .and_then(Option::as_ref)
            .map(|n| n.mode)
        else {
            return;
        };
        let active = self.playing == Some(slot)
            || self.pending.map(|p| p.action) == Some(Queued::Launch(slot));
        let ends = match mode {
            LaunchMode::Gate => active,
            LaunchMode::Repeat => self.repeat == Some(slot),
            LaunchMode::Trigger | LaunchMode::Toggle => false,
        };
        if ends && stopped {
            self.cancel_waiting();
        } else if ends {
            self.repeat = None;
            self.request(Queued::Stop, false);
        }
    }

    /// Launch a slot with trigger behavior at `tick` (a scene launch), or with
    /// the next frame that plays (`None`). An empty slot stops the track. The
    /// tick is valid for the transport generation `generation`. A jump moves
    /// the launch to the next grid step.
    pub(crate) fn launch_at(
        &mut self,
        slot: usize,
        tick: Option<f64>,
        generation: u64,
        velocity: u8,
    ) {
        self.repeat = None;
        if let Some(pending) = &mut self.pending
            && pending.action == Queued::Record(slot)
        {
            // The recording of this cell starts with its line.
            pending.at = tick.map_or(FireAt::Now, |tick| FireAt::Tick(tick, generation));
            pending.pass = None;
            pending.all = true;
            self.dirty = true;
            return;
        }
        let action = if self.has_clip(slot) {
            Queued::Launch(slot)
        } else {
            Queued::Stop
        };
        let at = tick.map_or(FireAt::Now, |tick| FireAt::Tick(tick, generation));
        self.pending = Some(Pending {
            velocity,
            all: true,
            ..Pending::new(action, at)
        });
        self.dirty = true;
    }

    /// The line `slot` starts its next pass at `tick`: a clip that does not
    /// loop into it starts again. A clip of another line and an action of the
    /// user that waits do not change.
    pub(crate) fn repeat_at(&mut self, slot: usize, tick: f64, generation: u64) {
        let node = self.slots.get(slot).and_then(Option::as_ref);
        if node.is_some_and(|n| n.restarts)
            && self.playing.is_none_or(|playing| playing == slot)
            && self.pending.is_none()
            && self.recording.is_none()
        {
            self.launch_at(slot, Some(tick), generation, FULL_VELOCITY);
        }
    }

    /// The scene launch that [`SessionLane::launch_at`] queued fires at `tick`:
    /// a lane that still waits for it fires now. A lane that fired already
    /// (it reads ahead by the latency), or whose launch the user cancelled or
    /// replaced, changes nothing.
    pub(crate) fn confirm_launch(&mut self, slot: usize, tick: f64, generation: u64, velocity: u8) {
        if self.pending.is_some_and(|p| p.all) {
            self.launch_at(slot, Some(tick), generation, velocity);
        }
    }

    /// Stop the session clip (or the recording) at the next grid step. `all`
    /// tells that all tracks stop.
    pub(crate) fn stop(&mut self, all: bool) {
        self.repeat = None;
        self.pending = Some(Pending {
            all,
            ..Pending::new(Queued::Stop, FireAt::NextStep)
        });
        self.dirty = true;
    }

    /// Stop the session clip (or the recording) at `tick` of the transport generation `generation`.
    pub(crate) fn stop_at(&mut self, tick: f64, generation: u64) {
        self.repeat = None;
        self.pending = Some(Pending {
            all: true,
            ..Pending::new(Queued::Stop, FireAt::Tick(tick, generation))
        });
        self.dirty = true;
    }

    /// Queue the launch of a slot for the next start of the transport.
    pub(crate) fn prepare(&mut self, slot: usize) {
        if self.has_clip(slot) {
            self.request(Queued::Launch(slot), true);
        }
    }
}
