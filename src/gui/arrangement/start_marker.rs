//! The start marker "▶": the place where Space and Play start.

use sounder_engine::Source;

use crate::controller::Controller;

/// The start marker of the ruler.
pub(super) struct StartMarker {
    /// The place in ticks. It follows the last click, the time selection, the
    /// selected clips, each jump of the play position and, with the pause, each stop.
    pub(super) tick: f64,
    /// Tells if the ruler shows the marker (see [`Self::follow_song`]).
    pub(super) shows: bool,
    /// The marker of the last stop: while `tick` is the same, the user
    /// chose no other place.
    stopped_at: Option<f64>,
    /// The song in the last frame.
    song: SongState,
}

impl Default for StartMarker {
    fn default() -> Self {
        Self {
            tick: 0.0,
            shows: true,
            stopped_at: None,
            song: SongState::default(),
        }
    }
}

/// What the song did in a frame (see [`StartMarker::follow_song`]).
#[derive(Debug, Clone, Copy, Default)]
struct SongState {
    /// The transport runs.
    runs: bool,
    /// The transport runs and the tracks play the arrangement.
    arrangement: bool,
    /// An arrangement recording runs.
    recording: bool,
}

impl StartMarker {
    /// Follow the song in each frame. With `pauses` the start marker goes to the
    /// place of a stop, so that Space continues there, and it hides while the
    /// arrangement plays. A stop that ends a recording puts it at the start of
    /// the recording: Space plays the take.
    pub(super) fn follow_song(&mut self, controller: &Controller, pauses: bool) {
        let settings = controller.settings();
        let now = SongState {
            runs: settings.playing,
            arrangement: settings.playing && controller.source() == Source::Arrangement,
            recording: controller.is_arrangement_recording(),
        };
        let before = std::mem::replace(&mut self.song, now);
        self.shows = !(pauses && now.arrangement);
        if !pauses {
            self.stopped_at = None;
        } else if before.recording && before.runs && !now.runs {
            self.tick = controller.record_start();
            self.stopped_at = None;
        } else if !now.arrangement && (before.arrangement || self.stopped_at == Some(self.tick)) {
            self.tick = settings.position;
            self.stopped_at = Some(self.tick);
        }
    }

    /// Go to the start for a new project.
    pub(super) fn new_project(&mut self) {
        self.tick = 0.0;
        self.stopped_at = None;
        self.song = SongState::default();
    }
}
