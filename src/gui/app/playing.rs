//! Play, record and capture from the shown view.

use std::time::Instant;

use sounder_core::time::TICKS_PER_QUARTER;
use sounder_engine::Source;

use super::SounderApp;
use super::tabs_view::View;
use crate::controller::{ClipRef, Controller, Notice, NoticeKind};
use crate::gui::actions::{Action, TransportAction};
use crate::gui::{session, transport};

impl SounderApp {
    /// Give the loop range of "Loop this" (start and end in ticks): the
    /// selected slot clip in the Session view, else the time selection or
    /// the selected clips of the Arrangement view.
    ///
    /// # Errors
    ///
    /// Gives a message if nothing that can loop is selected.
    pub(super) fn loop_this(&self, controller: &Controller) -> Result<(f64, f64), String> {
        if self.shown_view() == Some(View::Session) {
            let (track, scene) = self
                .session
                .selected_slot()
                .ok_or("Loop this: select a slot with a clip first.")?;
            let slot = controller
                .project()
                .slot(track, scene)
                .ok_or("Loop this: the selected slot is empty.")?;
            return Ok(session::slot_loop(controller, &slot.clip));
        }
        self.arrangement.loop_this(controller).ok_or_else(|| {
            "Loop this: select a time range or a clip in the Arrangement first.".to_owned()
        })
    }

    /// Give what Space plays in the shown view.
    pub(super) fn view_source(&self, controller: &Controller) -> Source {
        match self.shown_view() {
            Some(View::Arrangement) => Source::Arrangement,
            Some(View::Session) => Source::Grid,
            _ => controller.source(),
        }
    }

    /// Go back to the start of the section or of the song (Shift+Space). The song
    /// plays on from there, a stopped song stays stopped. A recording keeps its place.
    pub(super) fn jump_back(&mut self, controller: &Controller, actions: &mut Vec<Action>) {
        if controller.is_arrangement_recording() || controller.count_in_beats() > 0 {
            self.add_notice(Notice {
                kind: NoticeKind::Info,
                text: "Shift+Space goes to no other place during a recording. Space stops it."
                    .into(),
            });
            return;
        }
        let position = controller.settings().position;
        let plays = controller.settings().playing && controller.source() == Source::Arrangement;
        let place = if plays {
            position
        } else {
            (self.notes).stopped_place(self.arrangement.start_marker(), position)
        };
        actions.push(TransportAction::Locate(controller.jump_back(place, plays)).into());
    }

    /// Give the action of a play from stop (Space and "▶ Play") in the shown
    /// view: the Arrangement view plays the arrangement, the Session view the
    /// grid, and the other views what played last. `go_on` continues from the
    /// stop position (Shift).
    pub(super) fn play_action(&self, controller: &mut Controller, go_on: bool) -> Action {
        if self.view_source(controller) == Source::Grid {
            return Action::Transport(TransportAction::PlayGrid);
        }
        if !go_on {
            self.go_to_start_marker(controller);
        }
        Action::Transport(TransportAction::Play)
    }

    /// Give what "●" of the transport bar and Ctrl+R do in the shown view.
    pub(in crate::gui) fn record_press(&self, controller: &Controller) -> session::RecordPress {
        let session = self.shown_view() == Some(View::Session);
        session::record_press(controller, &self.session, session)
    }

    /// Go to the start marker before a play or a recording from stop. The Session view
    /// does not show the marker: there the song goes on from the song position.
    pub(super) fn go_to_start_marker(&self, controller: &mut Controller) {
        let stopped = !controller.wants_play() && controller.count_in_beats() == 0;
        let start = self.arrangement.start_marker();
        let shown = self.shown_view() != Some(View::Session);
        if stopped && shown && start != controller.settings().position {
            controller.locate(start);
        }
    }
}

/// Give the times of the transport bar and the state of the Play button.
pub(super) fn play_state(controller: &Controller) -> transport::PlayState {
    let timeline = controller.tempo_timeline_48k();
    let seconds = |ticks: f64| timeline.ticks_to_samples(ticks) / 48_000.0;
    let settings = controller.settings();
    let (ticks, tempo) = (controller.play_position(), controller.play_tempo());
    let position = if controller.is_grid_playing() {
        // The grid has one tempo and no place on the timeline.
        ticks / f64::from(TICKS_PER_QUARTER) * 60.0 / tempo
    } else {
        seconds(ticks)
    };
    transport::PlayState {
        position,
        ticks,
        tempo,
        signature: controller.play_signature(),
        length: seconds(controller.project().arrangement_end(settings.tempo)),
        waits: controller.play_waits(Instant::now()),
    }
}

/// Give a hint for a play start that has nothing to play: no arrangement
/// clips, session clips that do not play. A person pressed Space and heard
/// only the metronome.
pub(super) fn silent_play_hint(controller: &Controller) -> Option<String> {
    let project = controller.project();
    let tracks = project.tracks();
    let arrangement = tracks.iter().any(|t| !t.clips.is_empty());
    let slots = tracks.iter().any(|t| t.slots.iter().any(Option::is_some));
    let session = tracks.iter().any(|t| {
        controller
            .lane_status(t.id)
            .is_some_and(|lane| lane.playing.is_some())
    });
    (!arrangement && slots && !session).then(|| {
        "The arrangement has no clips. Click ▶ of a scene or a slot to play the session clips."
            .to_owned()
    })
}

/// Give the message of a capture: "Clip 'Capture 3' in slot 5 of Lead" or
/// "Clip 'Capture 3' on Lead at bar 9". More clips add "and N more".
pub(super) fn capture_text(controller: &Controller, clip: ClipRef, count: usize) -> String {
    let project = controller.project();
    let name = controller.clip_name(clip).unwrap_or("Capture");
    let track_name = |track| project.track(track).map_or("?", |t| t.name.as_str());
    let place = match clip {
        ClipRef::Slot(track, scene) => format!("in slot {} of {}", scene + 1, track_name(track)),
        ClipRef::Timeline(id) => project.clip(id).map_or_else(String::new, |(track, c)| {
            let bar = sounder_core::time::MusicalPosition::from_ticks(
                c.start(),
                controller.settings().time_signature,
            )
            .bar;
            format!("on {} at bar {bar}", track_name(track))
        }),
    };
    let more = if count > 1 {
        format!(" and {} more", count - 1)
    } else {
        String::new()
    };
    format!("Clip '{name}' {place}{more}")
}
