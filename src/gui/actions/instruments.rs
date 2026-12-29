//! The changes of the instrument of a track.

use sounder_engine::TrackId;
use sounder_model::Project;
use sounder_plugin::Owner;

use crate::controller::{Controller, InstrumentChoice};

/// A change of the instrument of a track.
#[derive(Debug, Clone, PartialEq)]
pub enum InstrumentAction {
    /// Put a new instrument into a MIDI track, or remove its instrument (`None`).
    Set(TrackId, Option<InstrumentChoice>),
    /// Change the classic synth of a MIDI track into the synth version 2.
    ConvertSynth(TrackId),
    /// Put a copy of the instrument of a track into another MIDI track (from, to).
    Copy(TrackId, TrackId),
    /// Set a parameter of the instrument of a track (track, parameter index, value).
    Param(TrackId, usize, f32),
    /// Set more than one instrument parameter in one undo step (track, index and value pairs).
    Params(TrackId, Vec<(usize, f32)>),
    /// Show the output of the instrument of a track in the synth scope, or of no instrument.
    Scope(Option<TrackId>),
    /// Put a state of a built-in instrument (values, Mod kit, tables, route) in one undo step with a label.
    ApplyState(Owner, Vec<u8>, String),
    /// Play A (`false`) or B (`true`) of the A/B compare of an instrument.
    CompareSelect(Owner, bool),
    /// Copy the state that plays to the other side of the A/B compare.
    CompareCopy(Owner),
    /// Move the continuous parameters of an instrument by random steps: the
    /// amount (0 to 1) and the seed (see `Controller::mutate`).
    Mutate(Owner, f32, u64),
    /// Measure the latency of the external instrument of a track.
    MeasureLatency(TrackId),
}

impl InstrumentAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Set(track, choice) => controller.set_instrument(track, choice)?,
            Self::ConvertSynth(track) => controller.convert_synth(track)?,
            Self::Copy(from, to) => controller.copy_instrument(from, to)?,
            Self::Param(track, index, value) => {
                controller.set_instrument_param(track, index, value)?;
            }
            // A handle that waits for the next step of its values makes no undo step.
            Self::Params(track, changes) if has_values(controller, track, &changes) => {}
            Self::Params(track, changes) => {
                controller.set_instrument_params(track, &changes)?;
            }
            Self::Scope(track) => controller.set_instrument_scope(track),
            Self::ApplyState(owner, state, label) => {
                controller.apply_state(owner, state, &label)?;
            }
            Self::CompareSelect(owner, b) => controller.compare_select(owner, b)?,
            Self::CompareCopy(owner) => controller.compare_copy(owner)?,
            Self::Mutate(owner, amount, seed) => {
                controller.mutate(owner, amount, seed)?;
            }
            Self::MeasureLatency(track) => controller.measure_latency(track)?,
        }
        Ok(())
    }

    /// Tell if a new plugin can come with this action.
    pub(super) fn adds_plugin(&self) -> bool {
        matches!(self, Self::Set(..))
    }

    /// Give the text of the "Undo" message, see [`Action::undo_text`](super::Action::undo_text).
    pub(super) fn undo_text(&self, project: &Project) -> Option<String> {
        match self {
            Self::Set(track, choice) => {
                let old = project.track(*track)?.instrument.as_ref()?.name();
                Some(match choice {
                    Some(_) => format!("{old} replaced."),
                    None => format!("{old} removed."),
                })
            }
            _ => None,
        }
    }
}

/// Tell if the instrument of `track` has all values of `changes` now.
fn has_values(controller: &Controller, track: TrackId, changes: &[(usize, f32)]) -> bool {
    let track = controller.project().track(track);
    let instrument = track.and_then(|track| track.instrument.as_ref());
    instrument.is_some_and(|instrument| {
        changes
            .iter()
            .all(|(index, value)| instrument.params.get(*index) == Some(value))
    })
}
