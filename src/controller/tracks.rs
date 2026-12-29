//! Tracks: add, insert, duplicate, rename and color them, and change the
//! instrument of a MIDI track. Each change is one undo step.

use sounder_dsp::synth2;
use sounder_engine::{InstrumentKind, TrackId};
use sounder_model::{AutomationLane, AutomationTarget, InstrumentModel};

use super::devices::same_device;
use super::midi::default_instrument;
use super::undo::Step;
use super::{Controller, InstrumentChoice, NewPlace};
use crate::controller::LearnTarget;

/// Give the automation lanes of classic synth parameters the parameter of the
/// synth version 2 with the same role, and remove the other lanes of the classic synth.
fn remap_instrument_lanes(lanes: &mut Vec<AutomationLane>) {
    lanes.retain_mut(|lane| match &mut lane.target {
        AutomationTarget::Instrument(index) => synth2::classic_param_map(*index)
            .map(|new| *index = new)
            .is_some(),
        _ => true,
    });
}

/// A new track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewTrack {
    /// An empty audio track.
    Audio,
    /// A MIDI track with an instrument, or without one (`None`).
    Midi(Option<InstrumentChoice>),
}

impl Controller {
    /// Add a track at the end, or next to the track `after` in its group (see
    /// [`Controller::place_next_to`]). Give its ID.
    ///
    /// A new MIDI track gets the keys (see [`Controller::set_keys_track`]). It is not armed.
    ///
    /// # Errors
    ///
    /// Gives a message if `after` does not exist or a plugin does not load.
    pub fn add_track(&mut self, new: NewTrack, after: Option<TrackId>) -> Result<TrackId, String> {
        let place = self.place_next_to(after)?;
        self.add_track_at(new, &place)
    }

    /// Add a track at `place`. Give its ID (see [`Controller::add_track`]).
    ///
    /// # Errors
    ///
    /// Gives a message if the group of `place` does not exist or a plugin does not load.
    pub fn add_track_at(&mut self, new: NewTrack, place: &NewPlace) -> Result<TrackId, String> {
        if let Some(group) = place.group.filter(|g| self.project.track(*g).is_none()) {
            return Err(format!("Track {group} is gone. Select another track."));
        }
        let (midi, instrument) = match &new {
            NewTrack::Audio => (false, None),
            NewTrack::Midi(choice) => (
                true,
                choice
                    .as_ref()
                    .map(|c| self.instrument_model(c))
                    .transpose()?,
            ),
        };
        let name = self.new_track_name(midi, instrument.as_ref());
        self.checkpoint(
            if midi {
                "Add MIDI track"
            } else {
                "Add audio track"
            },
            None,
        );
        let id = if midi {
            self.project.add_midi_track(name, instrument)
        } else {
            self.project.add_track(name)
        };
        self.project.move_track(id, place.index);
        self.settle_track(id, place)?;
        self.rebuild_graph();
        if midi {
            // A new MIDI track is ready to play the MIDI input.
            let _ = self.set_keys_track(id);
        }
        Ok(id)
    }

    /// Put a copy of a track with its clips, devices and automation directly
    /// after it (a group track: after its tracks). Give its ID.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist.
    pub fn duplicate_track(&mut self, id: TrackId) -> Result<TrackId, String> {
        self.project
            .track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        // The copy gets the current plugin states, not the states of the last save.
        self.store_plugin_states();
        self.checkpoint("Duplicate track", None);
        let copy = self
            .project
            .duplicate_track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        self.rebuild_graph();
        Ok(copy)
    }

    /// Give a track a new name. The same name makes no undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist or the name is empty.
    pub fn rename_track(&mut self, id: TrackId, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("A track name cannot be empty.".into());
        }
        let track = self
            .project
            .track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        if track.name == name {
            return Ok(());
        }
        self.edit(Step::quiet("Rename track"), |project| {
            if let Some(track) = project.track_mut(id) {
                track.name = name.to_owned();
            }
        });
        Ok(())
    }

    /// Set the color of a track: an index into the palette of the window, or
    /// `None` for the color of its position.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist.
    pub fn set_track_color(&mut self, id: TrackId, color: Option<u8>) -> Result<(), String> {
        self.project
            .track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        self.edit(Step::quiet("Track color"), |project| {
            if let Some(track) = project.track_mut(id) {
                track.color = color;
            }
        });
        Ok(())
    }

    /// Put a new instrument into a MIDI track, or remove its instrument (`None`).
    ///
    /// An instrument of the same kind (the same plugin) stays as it is, with its
    /// values, its samples and its plugin state. Else the automation of the old
    /// instrument and its MIDI learn connections are removed.
    ///
    /// # Errors
    ///
    /// Gives a message if the track is not a MIDI track or a plugin does not load.
    pub fn set_instrument(
        &mut self,
        track: TrackId,
        choice: Option<InstrumentChoice>,
    ) -> Result<(), String> {
        if !self.project.track(track).is_some_and(|t| t.is_midi()) {
            return Err(format!("Track {track} is not a MIDI track."));
        }
        let instrument = choice
            .as_ref()
            .map(|c| self.instrument_model(c))
            .transpose()?;
        let label = if instrument.is_some() {
            "Replace instrument"
        } else {
            "Remove instrument"
        };
        let old = self
            .project
            .track(track)
            .and_then(|t| t.instrument.as_ref());
        if let (Some(new), Some(old)) = (&instrument, old)
            && same_device(old.kind, old.plugin.as_ref(), new.kind, new.plugin.as_ref())
        {
            // The same kind keeps the values, the samples and the plugin state.
            return Ok(());
        }
        // Undo gives back the old plugin with its current state.
        self.store_plugin_states();
        self.checkpoint(label, None);
        self.project.set_instrument(track, instrument);
        self.learn
            .map
            .retain(|(_, target)| !matches!(target, LearnTarget::Instrument(t, _) if *t == track));
        self.rebuild_graph();
        Ok(())
    }

    /// Put a copy of the instrument of track `from` (with its values, samples,
    /// racks and plugin state) into the MIDI track `to`. The old instrument of
    /// `to` goes away, like with [`Controller::set_instrument`].
    ///
    /// # Errors
    ///
    /// Gives a message if `from` has no instrument, `to` is not a MIDI track,
    /// or both are the same track.
    pub fn copy_instrument(&mut self, from: TrackId, to: TrackId) -> Result<(), String> {
        if from == to {
            return Err("Choose another track.".into());
        }
        if !self.project.track(to).is_some_and(|t| t.is_midi()) {
            return Err(format!("Track {to} is not a MIDI track."));
        }
        // The copy gets the current plugin state, not the state of the last save.
        self.store_plugin_states();
        let copy = self
            .project
            .instrument_copy(from)
            .ok_or_else(|| format!("Track {from} has no instrument."))?;
        self.checkpoint("Copy instrument", None);
        self.project.set_instrument(to, Some(copy));
        self.learn
            .map
            .retain(|(_, target)| !matches!(target, LearnTarget::Instrument(t, _) if *t == to));
        self.rebuild_graph();
        Ok(())
    }

    /// Change the classic synth of a MIDI track into the synth version 2 with
    /// the same sound where the two synths allow it (see `synth2::from_classic`).
    ///
    /// The automation, the clip envelopes and the MIDI and key mappings of a
    /// classic parameter go to the new parameter with the same role. Those of
    /// the other classic parameters are removed.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no classic synth.
    pub fn convert_synth(&mut self, track: TrackId) -> Result<(), String> {
        let classic = self
            .project
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .filter(|i| i.kind == InstrumentKind::Synth && i.plugin.is_none())
            .ok_or_else(|| format!("Track {track} has no classic synth."))?;
        let params = synth2::from_classic(&classic.params);
        self.checkpoint("Convert to the new synth", None);
        let Some(model) = self.project.track_mut(track) else {
            return Err(format!("There is no track {track}."));
        };
        if let Some(instrument) = &mut model.instrument {
            instrument.kind = InstrumentKind::Synth2;
            instrument.params = params;
            // The other side of an A/B compare is a state of the classic synth.
            instrument.compare = None;
        }
        remap_instrument_lanes(&mut model.automation);
        for slot in model.slots.iter_mut().flatten() {
            remap_instrument_lanes(&mut slot.envelopes);
        }
        let remap = |target: &mut LearnTarget| match target {
            LearnTarget::Instrument(t, index) if *t == track => {
                synth2::classic_param_map(*index).map(|new| *index = new)
            }
            _ => Some(()),
        };
        self.learn
            .map
            .retain_mut(|(_, target)| remap(target).is_some());
        self.learn
            .keys
            .retain_mut(|(_, target)| remap(target).is_some());
        self.rebuild_graph();
        Ok(())
    }

    /// Make the model of a new instrument with default values.
    pub(super) fn instrument_model(
        &mut self,
        choice: &InstrumentChoice,
    ) -> Result<InstrumentModel, String> {
        match choice {
            InstrumentChoice::Builtin(kind) => Ok(default_instrument(*kind)),
            InstrumentChoice::Plugin(id) => {
                let (plugin, values) = self.plugins.describe(id).map_err(|e| e.to_string())?;
                Ok(InstrumentModel {
                    kind: InstrumentKind::Plugin,
                    params: values,
                    samples: Vec::new(),
                    plugin: Some(plugin),
                    rack: None,
                    pad_chains: Vec::new(),
                    zones: Vec::new(),
                    mods: Default::default(),
                    waves: Default::default(),
                    route: Default::default(),
                    patch: None,
                    compare: None,
                })
            }
        }
    }

    /// Give a name for a new track: the kind of track and a number, for
    /// example `Synth 2` or `Audio 1`. A plugin track gets the plugin name.
    fn new_track_name(&self, midi: bool, instrument: Option<&InstrumentModel>) -> String {
        let base = match instrument {
            Some(instrument) if instrument.plugin.is_some() => return instrument.name().to_owned(),
            Some(instrument) => instrument.name(),
            None if midi => "MIDI",
            None => "Audio",
        };
        let count = self
            .project
            .tracks()
            .iter()
            .filter(|t| {
                t.name
                    .strip_prefix(base)
                    .is_some_and(|rest| rest.starts_with(' '))
            })
            .count();
        format!("{base} {}", count + 1)
    }

    /// Remove a track.
    ///
    /// # Errors
    ///
    /// Gives a message if the track does not exist.
    pub fn remove_track(&mut self, id: TrackId) -> Result<(), String> {
        self.project
            .track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        // Undo gives back the plugins of the track with their current state.
        self.store_plugin_states();
        self.archive_before_delete();
        self.checkpoint("Remove track", None);
        let removed = self
            .project
            .remove_track(id)
            .ok_or_else(|| format!("Track {id} is gone. Select another track."))?;
        self.learn
            .map
            .retain(|(_, target)| !target.belongs_to(&removed));
        self.learn
            .keys
            .retain(|(_, target)| !target.belongs_to(&removed));
        self.rebuild_graph();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
