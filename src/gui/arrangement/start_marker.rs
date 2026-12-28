//! The start marker "▶": the place where Space and Play start.

use sounder_engine::Source;

use super::ArrangementUi;
use crate::controller::Controller;

/// What the song did in a frame (see [`ArrangementUi::follow_song`]).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct SongState {
    /// The transport runs.
    runs: bool,
    /// The transport runs and the tracks play the arrangement.
    arrangement: bool,
    /// An arrangement recording runs.
    recording: bool,
}

impl ArrangementUi {
    /// The start marker in ticks: Space and Play start here.
    pub fn start_marker(&self) -> f64 {
        self.start
    }

    /// Put the start marker at `tick`.
    pub fn set_start_marker(&mut self, tick: f64) {
        self.start = tick.max(0.0);
    }

    /// Follow the song in each frame. With `pauses` the start marker goes to the
    /// place of a stop, so that Space continues there, and it hides while the
    /// arrangement plays. A stop that ends a recording puts it at the start of
    /// the recording: Space plays the take.
    pub fn follow_song(&mut self, controller: &Controller, pauses: bool) {
        let settings = controller.settings();
        let now = SongState {
            runs: settings.playing,
            arrangement: settings.playing && controller.source() == Source::Arrangement,
            recording: controller.is_arrangement_recording(),
        };
        let before = std::mem::replace(&mut self.song, now);
        self.show_start = !(pauses && now.arrangement);
        if !pauses {
            self.stopped_at = None;
        } else if before.recording && before.runs && !now.runs {
            self.start = controller.record_start();
            self.stopped_at = None;
        } else if !now.arrangement && (before.arrangement || self.stopped_at == Some(self.start)) {
            self.start = settings.position;
            self.stopped_at = Some(self.start);
        }
    }
}
