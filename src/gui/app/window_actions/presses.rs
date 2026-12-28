//! What a press of a program button with a MIDI connection or a key does in the window: the same
//! as a click on its button.

use sounder_model::{LearnTarget, ProgramButton};

use crate::controller::{Controller, Notice, NoticeKind};
use crate::gui::actions::{
    Action, HistoryAction, MidiAction, SelectAction, TransportAction, WindowAction,
};
use crate::gui::app::SounderApp;
use crate::gui::app::frame::FrameState;

/// The message when an agent changes a mapping of a program button.
const PERSON_MAPS: &str = "Agents cannot change the settings. Connect the buttons of the program \
    yourself.";

impl SounderApp {
    /// Run the presses of the program buttons in their order.
    pub(super) fn run_presses(&mut self, frame: &mut FrameState) {
        for button in frame.controller.take_program_presses() {
            if let Some(action) = self.press_action(&frame.controller, button) {
                self.run_action(frame, action);
            }
        }
    }

    /// Give the action of a press of `button`, or `None` if it does nothing now.
    fn press_action(&self, controller: &Controller, button: ProgramButton) -> Option<Action> {
        let settings = controller.settings();
        // During a count-in the engine does not play yet: a stop ends it.
        let runs = controller.wants_play() || controller.count_in_beats() > 0;
        Some(match button {
            ProgramButton::Play if runs => return None,
            ProgramButton::PlayStop if runs => TransportAction::Stop.into(),
            ProgramButton::Play | ProgramButton::PlayStop => TransportAction::PlayStart.into(),
            ProgramButton::Stop => TransportAction::Stop.into(),
            ProgramButton::Record => Action::Window(WindowAction::Record),
            ProgramButton::ToStart => TransportAction::ToStart.into(),
            ProgramButton::Loop => TransportAction::LoopEnabled(!settings.loop_enabled).into(),
            ProgramButton::Metronome => TransportAction::Metronome(!settings.metronome).into(),
            ProgramButton::TapTempo => TransportAction::TapTempo.into(),
            ProgramButton::Undo => HistoryAction::Undo.into(),
            ProgramButton::PreviousTrack => self.track_action(controller, -1)?,
            ProgramButton::NextTrack => self.track_action(controller, 1)?,
        })
    }

    /// Give the selection of the track `step` places after the selected one, or `None` at the
    /// end of the list. The tracks of a folded group do not count. Without a selected track,
    /// the list starts at its end.
    fn track_action(&self, controller: &Controller, step: isize) -> Option<Action> {
        let project = controller.project();
        let tracks = project.tracks().iter().map(|track| track.id);
        let shown: Vec<_> = tracks.filter(|id| !project.is_hidden(*id)).collect();
        let selected = self.selection.track();
        let next = match shown.iter().position(|id| Some(*id) == selected) {
            Some(at) => at.checked_add_signed(step)?,
            None if step > 0 => 0,
            None => shown.len().checked_sub(1)?,
        };
        Some(SelectAction::Track(*shown.get(next)?).into())
    }

    /// Tell if an agent works in the window and `action` changes a mapping of a program button.
    /// These mappings are settings of the person: then a message tells it.
    pub(super) fn refuses_mapping(&mut self, action: &Action) -> bool {
        let Action::Midi(
            MidiAction::Learn(target)
            | MidiAction::LearnKey(target)
            | MidiAction::ForgetLearn(target)
            | MidiAction::ForgetKey(target),
        ) = action
        else {
            return false;
        };
        let refused = self.agent_input && matches!(target, LearnTarget::Program(_));
        if refused {
            self.add_notice(Notice {
                kind: NoticeKind::Error,
                text: PERSON_MAPS.into(),
            });
        }
        refused
    }
}
