//! The steps that the sequencers of the synths play now.

use sounder_model::TrackId;
use sounder_plugin::Owner;

use super::Controller;

impl Controller {
    /// Give the step (from 0) that the sequencer of the synth of `track` plays
    /// now, or `None` while it rests or no audio output runs.
    pub fn live_step(&self, track: TrackId) -> Option<usize> {
        #[cfg(test)]
        if let Some((_, step)) = self.reported_step.filter(|(on, _)| *on == track) {
            return step;
        }
        // Without an output nothing changes the last step of the synth.
        if !self.output.is_running() {
            return None;
        }
        self.plugins.live_step(Owner::Instrument(track))
    }
}

#[cfg(test)]
impl Controller {
    /// Let `track` play `step` without an audio output, for the window tests.
    pub(crate) fn report_live_step(&mut self, track: TrackId, step: Option<usize>) {
        self.reported_step = Some((track, step));
    }
}

#[cfg(test)]
mod tests {
    use super::super::offline_controller;
    use super::*;

    #[test]
    fn no_step_plays_without_an_output() {
        let mut c = offline_controller();
        let track = TrackId(1);
        assert_eq!(c.live_step(track), None);
        c.report_live_step(track, Some(3));
        assert_eq!(c.live_step(track), Some(3));
        assert_eq!(c.live_step(TrackId(2)), None);
    }
}
