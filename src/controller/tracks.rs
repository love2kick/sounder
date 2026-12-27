//! Tracks: add, insert, duplicate, rename and color them, and change the
//! instrument of a MIDI track. Each change is one undo step.

use sounder_dsp::synth2;
use sounder_engine::{InstrumentKind, TrackId};
use sounder_model::{AutomationLane, AutomationTarget, InstrumentModel};

use super::devices::same_device;
use super::midi::default_instrument;
use super::{Controller, NewPlace};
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

/// An instrument for a MIDI track: a built-in instrument or a CLAP plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstrumentChoice {
    /// A built-in instrument with default values.
    Builtin(InstrumentKind),
    /// A CLAP instrument (plugin ID).
    Plugin(String),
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
    /// Gives a message if a plugin does not load.
    pub fn add_track_at(&mut self, new: NewTrack, place: &NewPlace) -> Result<TrackId, String> {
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
        self.checkpoint("Rename track", None);
        if let Some(track) = self.project.track_mut(id) {
            track.name = name.to_owned();
        }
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
        self.checkpoint("Track color", None);
        if let Some(track) = self.project.track_mut(id) {
            track.color = color;
        }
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
}

#[cfg(test)]
mod tests {
    use sounder_engine::{ChannelTarget, DeviceKind};
    use sounder_model::AutomationTarget;

    use super::*;
    use crate::controller::{DeviceChoice, offline_controller};

    fn synth() -> NewTrack {
        NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2)))
    }

    fn order(controller: &Controller) -> Vec<TrackId> {
        controller.project().tracks().iter().map(|t| t.id).collect()
    }

    #[test]
    fn add_track_inserts_after_a_track_and_names_by_kind() {
        let mut controller = offline_controller();
        let a = controller.add_track(NewTrack::Audio, None).unwrap();
        let b = controller.add_track(synth(), None).unwrap();
        let c = controller.add_track(NewTrack::Audio, Some(a)).unwrap();
        let d = controller.add_track(NewTrack::Midi(None), Some(c)).unwrap();
        assert_eq!(order(&controller), [a, c, d, b]);
        let name = |id| controller.project().track(id).unwrap().name.clone();
        assert_eq!((name(a), name(c)), ("Audio 1".into(), "Audio 2".into()));
        assert_eq!(name(b), "Synth 1");
        assert_eq!(name(d), "MIDI 1");
        let midi = controller.project().track(d).unwrap();
        assert!(midi.is_midi() && midi.instrument.is_none());
        // The new MIDI track has the keys, and no track is armed.
        assert_eq!(controller.keys_track(), Some(d));
        assert_eq!(controller.armed_track(), None);
        assert!(
            controller
                .add_track(NewTrack::Audio, Some(TrackId(99)))
                .is_err()
        );
    }

    #[test]
    fn each_track_change_is_one_undo_step() {
        let mut controller = offline_controller();
        let a = controller.add_track(synth(), None).unwrap();
        let copy = controller.duplicate_track(a).unwrap();
        assert_eq!(controller.project().track(copy).unwrap().name, "Synth 2");
        controller.rename_track(copy, "  Lead ").unwrap();
        controller.rename_track(copy, "Lead").unwrap();
        controller.set_track_color(copy, Some(4)).unwrap();
        controller.set_instrument(copy, None).unwrap();
        let track = controller.project().track(copy).unwrap();
        assert_eq!(track.name, "Lead");
        assert_eq!(track.color, Some(4));
        assert!(track.instrument.is_none());

        assert_eq!(controller.undo().unwrap(), "Remove instrument");
        assert!(
            controller
                .project()
                .track(copy)
                .unwrap()
                .instrument
                .is_some()
        );
        assert_eq!(controller.undo().unwrap(), "Track color");
        assert_eq!(controller.undo().unwrap(), "Rename track");
        assert_eq!(controller.project().track(copy).unwrap().name, "Synth 2");
        assert_eq!(controller.undo().unwrap(), "Duplicate track");
        assert_eq!(order(&controller), [a]);
        controller.redo().unwrap();
        assert_eq!(order(&controller), [a, copy]);
    }

    #[test]
    fn copy_instrument_gives_the_same_sound_and_new_rack_ids() {
        let mut controller = offline_controller();
        let rack = NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Rack)));
        let from = controller.add_track(rack, None).unwrap();
        let eq = controller
            .insert_chain_device(
                sounder_model::ChainRef::InstrumentRack(from, 0),
                None,
                &DeviceChoice::Builtin(DeviceKind::Eq),
            )
            .unwrap();
        controller
            .set_chain_instrument_param(from, 0, 0, 2.0)
            .unwrap();
        let to = controller.add_track(synth(), None).unwrap();
        let audio = controller.add_track(NewTrack::Audio, None).unwrap();
        assert!(controller.copy_instrument(from, audio).is_err());
        assert!(controller.copy_instrument(from, from).is_err());
        controller.copy_instrument(from, to).unwrap();
        let instrument =
            |c: &Controller, id| c.project().track(id).unwrap().instrument.clone().unwrap();
        let (a, b) = (instrument(&controller, from), instrument(&controller, to));
        assert_eq!(b.kind, InstrumentKind::Rack);
        let rack_of = |i: &sounder_model::InstrumentModel| i.rack.clone().unwrap();
        assert_eq!(
            rack_of(&b).chains[0].instrument,
            rack_of(&a).chains[0].instrument
        );
        let copied = rack_of(&b).chains[0].devices[0].id;
        assert_eq!(rack_of(&a).chains[0].devices[0].id, eq);
        assert_ne!(copied, eq);
        controller.undo().unwrap();
        assert_eq!(instrument(&controller, to).kind, InstrumentKind::Synth2);
    }

    #[test]
    fn convert_synth_keeps_the_settings_and_moves_lanes_and_mappings() {
        use sounder_dsp::synth as classic;
        let mut controller = offline_controller();
        let old = NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth)));
        let track = controller.add_track(old, None).unwrap();
        controller
            .set_instrument_param(track, classic::CUTOFF, 700.0)
            .unwrap();
        controller
            .add_automation_lane(
                sounder_model::AutomationOwner::Track(track),
                AutomationTarget::Instrument(classic::RESONANCE),
            )
            .unwrap();
        let learned = LearnTarget::Instrument(track, classic::CUTOFF);
        controller.learn.map.push(((0, 20), learned));
        controller.convert_synth(track).unwrap();

        let model = controller.project().track(track).unwrap();
        let instrument = model.instrument.as_ref().unwrap();
        assert_eq!(instrument.kind, InstrumentKind::Synth2);
        assert_eq!(instrument.params[synth2::FILTER1 + synth2::CUTOFF], 700.0);
        assert_eq!(
            model.automation[0].target,
            AutomationTarget::Instrument(synth2::FILTER1 + synth2::RESONANCE)
        );
        assert_eq!(
            controller.learned()[0].1,
            LearnTarget::Instrument(track, synth2::FILTER1 + synth2::CUTOFF)
        );
        assert!(
            controller.convert_synth(track).is_err(),
            "only a classic synth"
        );
        assert_eq!(controller.undo().unwrap(), "Convert to the new synth");
        let instrument = controller
            .project()
            .track(track)
            .unwrap()
            .instrument
            .clone();
        assert_eq!(instrument.unwrap().kind, InstrumentKind::Synth);
    }

    #[test]
    fn set_instrument_needs_midi_track_and_drops_its_automation() {
        let mut controller = offline_controller();
        let audio = controller.add_track(NewTrack::Audio, None).unwrap();
        assert!(controller.set_instrument(audio, None).is_err());
        assert!(controller.rename_track(audio, " ").is_err());
        let midi = controller.add_track(synth(), None).unwrap();
        controller
            .add_automation_lane(
                sounder_model::AutomationOwner::Track(midi),
                AutomationTarget::Instrument(0),
            )
            .unwrap();
        let cutoff = synth2::FILTER1 + synth2::CUTOFF;
        controller
            .set_instrument_param(midi, cutoff, 900.0)
            .unwrap();
        let undo = controller.undo_label().map(str::to_owned);
        // The same kind keeps the values and the automation: no change, no undo step.
        controller
            .set_instrument(
                midi,
                Some(InstrumentChoice::Builtin(InstrumentKind::Synth2)),
            )
            .unwrap();
        let track = controller.project().track(midi).unwrap();
        assert_eq!(track.instrument.as_ref().unwrap().params[cutoff], 900.0);
        assert_eq!(track.automation.len(), 1);
        assert_eq!(controller.undo_label().map(str::to_owned), undo);
        controller
            .set_instrument(
                midi,
                Some(InstrumentChoice::Builtin(InstrumentKind::Sampler)),
            )
            .unwrap();
        let track = controller.project().track(midi).unwrap();
        assert_eq!(
            track.instrument.as_ref().unwrap().kind,
            InstrumentKind::Sampler
        );
        assert!(track.automation.is_empty());
    }

    #[test]
    fn remove_track_removes_its_learn_connections() {
        let mut controller = offline_controller();
        let a = controller.add_track(synth(), None).unwrap();
        let b = controller.add_track(synth(), None).unwrap();
        let device = controller
            .insert_device(
                ChannelTarget::Track(a),
                None,
                &DeviceChoice::Builtin(DeviceKind::Eq),
            )
            .unwrap();
        controller.learn.map = vec![
            ((0, 1), LearnTarget::Volume(ChannelTarget::Track(a))),
            ((0, 2), LearnTarget::Instrument(a, 0)),
            ((0, 3), LearnTarget::Device(device, 0)),
            ((0, 4), LearnTarget::Volume(ChannelTarget::Track(b))),
        ];
        controller.remove_track(a).unwrap();
        assert_eq!(
            controller.learn.map,
            [((0, 4), LearnTarget::Volume(ChannelTarget::Track(b)))]
        );
    }
}
