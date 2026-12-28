//! What a selected sound does: the actions and the texts of the goal of the window.

use sounder_engine::TrackId;
use sounder_plugin::Owner;

use super::sounds::Choice;
use crate::controller::{Controller, NewTrack, Place, TryRequest, TryView};
use crate::gui::actions::{Action, SoundAction, TrackAction, WindowAction};

/// What the chosen sound does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundGoal {
    /// It gets a new track next to a track, or at the end.
    Add(Option<TrackId>),
    /// It becomes the instrument of a MIDI track.
    Replace(TrackId),
}

impl SoundGoal {
    /// Give the action of `choice`.
    pub(super) fn action(self, choice: Choice) -> Action {
        let after = match self {
            Self::Add(after) => after,
            Self::Replace(track) => Some(track),
        };
        match choice {
            Choice::Default => Action::Track(TrackAction::AddDefaultMidi(after)),
            Choice::FactoryDefault => Action::Window(WindowAction::DefaultMidiTrack(None)),
            Choice::NoInstrument => Action::Track(TrackAction::Add(NewTrack::Midi(None), after)),
            Choice::Item(item) => {
                let place = match self {
                    Self::Add(None) => Place::NewTrack,
                    Self::Add(Some(track)) => Place::After(track),
                    Self::Replace(track) => Place::Replace(Owner::Instrument(track)),
                };
                Action::Sound(SoundAction::Use(item, place))
            }
        }
    }

    /// Give the request to hear `choice`, or `None` for a row without a sound.
    pub(super) fn try_request(
        self,
        choice: &Choice,
        name: &str,
        tags: &[String],
    ) -> Option<TryRequest> {
        let sound = choice.sound()?;
        let place = match self {
            Self::Add(None) => Place::NewTrack,
            Self::Add(Some(track)) => Place::After(track),
            Self::Replace(track) => Place::Replace(Owner::Instrument(track)),
        };
        Some(TryRequest {
            sound,
            name: name.to_owned(),
            place,
            view: TryView::Window,
            chord: tags.iter().any(|tag| tag == "pad"),
        })
    }

    /// Give the title of the window: what it does and where.
    pub(super) fn title(self, controller: &Controller) -> String {
        let project = controller.project();
        let name = |id: TrackId| {
            let track = project.track(id);
            track.map_or_else(|| id.to_string(), |t| format!("{id} {}", t.name))
        };
        match self {
            Self::Replace(id) => {
                let track = project.track(id);
                let verb = match track.is_some_and(|t| t.instrument.is_some()) {
                    true => "Replace",
                    false => "Set",
                };
                format!("{verb} instrument · {}", name(id))
            }
            Self::Add(None) => "Add instrument · at the end".to_owned(),
            Self::Add(Some(id)) => {
                let place = controller.place_next_to(Some(id)).ok();
                let group = place.and_then(|p| p.group);
                let mut title = "Add instrument".to_owned();
                if group != Some(id) {
                    title.push_str(&format!(" · after {}", name(id)));
                }
                if let Some(group) = group.and_then(|g| project.track(g)) {
                    title.push_str(&format!(" · in {}", group.name));
                }
                title
            }
        }
    }

    /// Give the notes: why the person does not hear the new track.
    pub(super) fn notes(self, controller: &Controller) -> Vec<String> {
        let mut notes = Vec::new();
        let pinned = controller.keys_track().filter(|_| controller.keys_pinned());
        if let Some(track) = pinned.and_then(|id| controller.project().track(id))
            && self != Self::Replace(track.id)
        {
            notes.push(format!(
                "The keys are pinned to {} {}.",
                track.id, track.name
            ));
        }
        if controller.try_is_silent() {
            notes.push("This sound has no samples: it is silent.".to_owned());
        }
        let Self::Add(after) = self else {
            return notes;
        };
        let project = controller.project();
        let soloed = |id: TrackId| project.track(id).is_some_and(|t| t.channel.solo);
        let place = controller.place_next_to(after).ok();
        // A solo of a group around the new track plays it too.
        let mut groups =
            std::iter::successors(place.and_then(|p| p.group), |g| project.group_of(*g));
        if project.tracks().iter().any(|t| t.channel.solo) && !groups.any(soloed) {
            notes.push("A solo is on: you do not hear the new track.".to_owned());
        }
        notes
    }
}
