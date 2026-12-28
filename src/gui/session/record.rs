//! What "●" of the transport bar and Ctrl+R do: one rule for both.
//!
//! In the Session view they record into the selected cell, in all other views into the
//! arrangement. A recording that runs always ends first. When the target is not
//! clear, nothing starts and a message tells what to do.

use sounder_engine::{Queued, TrackId};
use sounder_model::TrackModel;

use super::cell_text::bars_text;
use super::{Cell, SessionUi};
use crate::controller::Controller;
use crate::gui::actions::{Action, SlotAction, TransportAction};

/// The way to record a session play, for the messages of the Session view.
const PERFORMANCE: &str =
    "To record what you play in the Session, click \"● Record to the arrangement\" over the grid.";

/// What a click on "●" does now.
pub struct RecordPress {
    /// Tells if a recording runs that the click ends.
    pub on: bool,
    /// The action of the click, or `None`: the click shows `hint` as a message.
    pub action: Option<Action>,
    /// What the click does, with the name of its target.
    pub hint: String,
}

impl RecordPress {
    fn start(action: Action, hint: String) -> Self {
        Self {
            on: false,
            action: Some(action),
            hint,
        }
    }

    fn end(action: Action, hint: String) -> Self {
        Self {
            on: true,
            action: Some(action),
            hint,
        }
    }

    fn nothing(hint: String) -> Self {
        Self {
            on: false,
            action: None,
            hint,
        }
    }
}

/// Give what "●" does now. `session` tells if the window shows the Session view.
pub fn record_press(controller: &Controller, state: &SessionUi, session: bool) -> RecordPress {
    if controller.is_arrangement_recording() {
        return RecordPress::end(
            Action::Transport(TransportAction::ArrangementRecord(false)),
            "End the recording to the arrangement (Ctrl+R).".to_owned(),
        );
    }
    if !session {
        return RecordPress::start(
            Action::Transport(TransportAction::ArrangementRecord(true)),
            "Record to the arrangement (Ctrl+R): the armed tracks record into the timeline, and \
             the session clips that play go to the timeline. With no armed track, the notes of \
             the keys track record. In the Session view, ● records into the selected cell."
                .to_owned(),
        );
    }
    let selected = state.selected_slot();
    running(controller, selected).unwrap_or_else(|| record_into(controller, selected))
}

/// Give the click that records into the selected cell, or tells why it does not.
fn record_into(controller: &Controller, selected: Option<Cell>) -> RecordPress {
    let target = selected.and_then(|(id, row)| Some((controller.project().track(id)?, row)));
    let Some((track, row)) = target else {
        return RecordPress::nothing(format!(
            "● records into the selected cell (Ctrl+R). Click an empty cell of a MIDI track \
             first. {PERFORMANCE}"
        ));
    };
    if track.routing.group {
        return RecordPress::nothing(format!(
            "A group has no clips to record. Click a cell of a MIDI track first. {PERFORMANCE}"
        ));
    }
    if !track.is_midi() {
        return RecordPress::nothing(format!(
            "{} is an audio track: its cells do not record. To record audio, arm the track and \
             click ● in the Arrangement view. {PERFORMANCE}",
            track_text(track)
        ));
    }
    let place = place_text(track, row);
    match controller.project().slot(track.id, row) {
        Some(slot) => RecordPress::start(
            Action::Slot(SlotAction::Overdub(track.id, row)),
            format!(
                "Overdub into \"{}\", {place} (Ctrl+R): the clip plays, and the notes that you \
                 play go into it.",
                slot.name
            ),
        ),
        None => RecordPress::start(
            Action::Slot(SlotAction::Record(track.id, row)),
            format!(
                "Record into {place} ({}) (Ctrl+R): the other clips of the line play, and the \
                 recording ends by itself. Play the notes with the computer keyboard or a MIDI \
                 device.",
                bars_text(f64::from(controller.line_bars(row)), 4)
            ),
        ),
    }
}

/// Give the click that ends the recording of a cell: of the selected cell, else of
/// the first one that records or waits for it. `None` if no cell records.
fn running(controller: &Controller, selected: Option<Cell>) -> Option<RecordPress> {
    let project = controller.project();
    let records = |id: TrackId| {
        let lane = controller.lane_status(id)?;
        match (lane.recording, lane.queued) {
            (Some(row), _) => Some((id, row, true)),
            (None, Some(Queued::Record(row))) => Some((id, row, false)),
            _ => None,
        }
    };
    let tracks = project.tracks().iter().map(|track| track.id);
    let mut cells = selected.map(|cell| cell.0).into_iter().chain(tracks);
    if let Some((id, row, started)) = cells.find_map(records) {
        let place = place_text(project.track(id)?, row);
        let hint = if started {
            format!("End the recording in {place} at the next bar (Ctrl+R).")
        } else {
            format!("Cancel the recording in {place} before its start (Ctrl+R).")
        };
        return Some(RecordPress::end(
            Action::Slot(SlotAction::Press(id, row)),
            hint,
        ));
    }
    let (id, row) = controller.clip_overdub()?;
    let place = place_text(project.track(id)?, row);
    Some(RecordPress::end(
        Action::Slot(SlotAction::Overdub(id, row)),
        format!("End the overdub in {place} (Ctrl+R). The clip continues to play."),
    ))
}

/// Give a track as its header shows it: "6 Bass".
fn track_text(track: &TrackModel) -> String {
    format!("{} {}", track.id, track.name)
}

/// Give the place of a cell for people: "6 Bass, line 2".
fn place_text(track: &TrackModel, row: usize) -> String {
    format!("{}, line {}", track_text(track), row + 1)
}
