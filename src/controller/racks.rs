//! Racks: chains, chain settings, chain devices, macro mappings and the drum pad chains.
//!
//! Each change is one undo step and makes a new render graph. The chains
//! continue their state on the graph swap (see `sounder_engine`).

use sounder_dsp::rack::MACROS;
use std::path::PathBuf;

use sounder_engine::{
    DeviceId, DeviceKind, instrument_model_params, instrument_params, model_params,
};
use sounder_model::{
    ChainInstrument, ChainRef, DeviceModel, InstrumentKind, MacroMap, MacroTarget, Project,
    RackChain, RackOwner, TrackId, Zone,
};

use super::Controller;
use super::devices::{DeviceChoice, store_device_value, store_value};
use super::midi::default_chain_instrument;
use super::tracks::InstrumentChoice;

/// A change of the settings of a rack chain.
#[derive(Debug, Clone, PartialEq)]
pub enum ChainChange {
    /// The chain name.
    Name(String),
    /// The volume in dB.
    Volume(f32),
    /// The pan from -1 to 1.
    Pan(f32),
    /// Mute on or off.
    Mute(bool),
    /// Solo on or off.
    Solo(bool),
    /// The key zone.
    Keys(Zone),
    /// The velocity zone.
    Velocities(Zone),
    /// The chain selector zone.
    Selector(Zone),
}

impl Controller {
    /// Insert a device with default values at `position` in a chain: the chain
    /// of a channel, of a rack or of a drum pad. `None` adds it at the end.
    /// Give its ID. A device in a pad chain sets the output of the pad to its chain.
    ///
    /// # Errors
    ///
    /// Gives a message if the chain does not exist, does not take the device
    /// (a MIDI effect outside a MIDI track or a MIDI rack), or a plugin does not load.
    pub fn insert_chain_device(
        &mut self,
        chain: ChainRef,
        position: Option<usize>,
        choice: &DeviceChoice,
    ) -> Result<DeviceId, String> {
        let (kind, params, plugin) = self.device_model(choice)?;
        if !self.project.chain_takes(chain, kind) {
            return Err(format!("The chain cannot take a {}.", kind.name()));
        }
        self.checkpoint("Add device", None);
        let model = DeviceModel {
            old_ranges: false,
            modulation: Vec::new(),
            modulator: None,
            sidechain: None,
            id: DeviceId(0),
            kind,
            params,
            bypass: false,
            plugin,
            rack: kind.is_rack().then(Box::default),
            impulse: None,
            patch: (kind == DeviceKind::Patch)
                .then(|| Box::new(sounder_patch::factory::init_effect())),
        };
        let id = self
            .project
            .insert_device_model(chain, position, model)
            .ok_or("The chain does not exist.")?;
        if let ChainRef::Pad(track, pad) = chain {
            self.pad_to_chain(track, pad);
        }
        self.rebuild_graph();
        Ok(id)
    }

    /// Set the output of a drum pad to its chain.
    pub(super) fn pad_to_chain(&mut self, track: TrackId, pad: usize) {
        use sounder_dsp::drums::{OUTPUT, pad_param};
        if let Some(value) = self
            .project
            .track_mut(track)
            .and_then(|t| t.instrument.as_mut())
            .and_then(|i| i.params.get_mut(pad_param(pad, OUTPUT)))
        {
            *value = 1.0;
        }
    }

    /// Put a device into a new rack at its place: an audio effect goes into an
    /// audio rack, a MIDI effect into a MIDI rack. The device keeps its ID,
    /// its automation and its MIDI learn connections. Give the ID of the rack.
    ///
    /// # Errors
    ///
    /// Gives a message if the device does not exist.
    pub fn group_into_rack(&mut self, id: DeviceId) -> Result<DeviceId, String> {
        let device = self
            .project
            .device(id)
            .ok_or_else(|| format!("Device {id} is gone. Select another device."))?;
        let kind = if device.kind.is_midi() {
            DeviceKind::MidiRack
        } else {
            DeviceKind::AudioRack
        };
        self.checkpoint("Group into a rack", None);
        let params = sounder_dsp::param::defaults(sounder_engine::device_params(kind));
        let rack = self
            .project
            .group_device(id, kind, params)
            .ok_or_else(|| format!("Device {id} is gone. Select another device."))?;
        self.rebuild_graph();
        Ok(rack)
    }

    /// Add a chain to a rack. A chain of an instrument rack gets a synth. Give its index.
    ///
    /// # Errors
    ///
    /// Gives a message if the rack does not exist or has the most chains.
    pub fn add_rack_chain(&mut self, owner: RackOwner) -> Result<usize, String> {
        let count = self
            .project
            .rack(owner)
            .ok_or("This device is not a rack. Select a rack first.")?
            .chains
            .len();
        if count >= sounder_model::rack::MAX_CHAINS {
            return Err(format!(
                "A rack has at most {} chains.",
                sounder_model::rack::MAX_CHAINS
            ));
        }
        self.checkpoint("Add chain", None);
        let mut chain = RackChain::new(format!("Chain {}", count + 1));
        if matches!(owner, RackOwner::Instrument(_)) {
            chain.instrument = Some(default_chain_instrument(InstrumentKind::Synth2));
        }
        let rack = self
            .project
            .rack_mut(owner)
            .ok_or("This device is not a rack. Select a rack first.")?;
        rack.chains.push(chain);
        self.rebuild_graph();
        Ok(count)
    }

    /// Remove a chain of a rack, with its devices and their macro mappings.
    ///
    /// # Errors
    ///
    /// Gives a message if the rack or the chain does not exist.
    pub fn remove_rack_chain(&mut self, owner: RackOwner, index: usize) -> Result<(), String> {
        let chain = self
            .project
            .rack(owner)
            .and_then(|r| r.chains.get(index))
            .ok_or("The rack chain is gone. Select another chain.")?;
        let ids: Vec<DeviceId> = chain.devices.iter().map(|d| d.id).collect();
        let gone = chain.instrument.clone();
        self.store_plugin_states();
        self.checkpoint("Remove chain", None);
        for id in ids {
            self.project.remove_device(id);
            self.forget_device_learn(id);
        }
        if let Some(rack) = self.project.rack_mut(owner) {
            rack.remove_chain(index);
        }
        self.forget_chain_instrument(owner, gone);
        self.rebuild_graph();
        Ok(())
    }

    /// Change a setting of a rack chain.
    ///
    /// # Errors
    ///
    /// Gives a message if the rack or the chain does not exist.
    pub fn change_rack_chain(
        &mut self,
        owner: RackOwner,
        index: usize,
        change: ChainChange,
    ) -> Result<(), String> {
        self.project
            .rack(owner)
            .and_then(|r| r.chains.get(index))
            .ok_or("The rack chain is gone. Select another chain.")?;
        let key = format!("chain {owner:?} {index} {}", change_key(&change));
        self.checkpoint("Chain setting", Some(&key));
        let chain = self
            .project
            .rack_mut(owner)
            .and_then(|r| r.chains.get_mut(index))
            .ok_or("The rack chain is gone. Select another chain.")?;
        let order = |zone: Zone| Zone {
            low: zone.low.min(zone.high).min(127),
            high: zone.low.max(zone.high).min(127),
        };
        match change {
            ChainChange::Name(name) => chain.name = name.trim().to_owned(),
            ChainChange::Volume(db) => chain.volume_db = db.clamp(-70.0, 6.0),
            ChainChange::Pan(pan) => chain.pan = pan.clamp(-1.0, 1.0),
            ChainChange::Mute(mute) => chain.mute = mute,
            ChainChange::Solo(solo) => chain.solo = solo,
            ChainChange::Keys(zone) => chain.keys = order(zone),
            ChainChange::Velocities(zone) => chain.velocities = order(zone),
            ChainChange::Selector(zone) => chain.selector = order(zone),
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Put an instrument into a chain of the instrument rack of a track, or
    /// remove it (`None`). Only the kinds in [`InstrumentKind::CHAIN`] can go into a chain.
    ///
    /// # Errors
    ///
    /// Gives a message if the chain does not exist or the kind cannot go into a chain.
    pub fn set_chain_instrument(
        &mut self,
        track: TrackId,
        index: usize,
        kind: Option<InstrumentKind>,
    ) -> Result<(), String> {
        if kind.is_some_and(|k| !InstrumentKind::CHAIN.contains(&k)) {
            return Err(
                "A rack chain can have a synth, a Sounder Patch, the sampler or a plugin.".into(),
            );
        }
        let mut instrument = kind.map(default_chain_instrument);
        if let Some(patch) = instrument.as_mut().filter(|i| i.is_patch()) {
            patch.id = Some(self.project.new_device_id());
        }
        self.put_chain_instrument(track, index, instrument)
    }

    /// Put the instrument plugin `plugin_id` into chain `index` of the
    /// instrument rack of track `track`.
    ///
    /// # Errors
    ///
    /// Gives a message if the chain does not exist or the plugin does not load.
    pub fn set_chain_plugin(
        &mut self,
        track: TrackId,
        index: usize,
        plugin_id: &str,
    ) -> Result<(), String> {
        let model = self.instrument_model(&InstrumentChoice::Plugin(plugin_id.to_owned()))?;
        let instrument = ChainInstrument {
            kind: InstrumentKind::Plugin,
            params: model.params,
            plugin: model.plugin,
            id: Some(self.project.new_device_id()),
            sample: None,
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            patch_samples: Vec::new(),
            compare: None,
        };
        self.put_chain_instrument(track, index, Some(instrument))
    }

    /// Put `instrument` into chain `index` of the instrument rack of track
    /// `track`, or remove the chain instrument (`None`). One undo step.
    fn put_chain_instrument(
        &mut self,
        track: TrackId,
        index: usize,
        instrument: Option<ChainInstrument>,
    ) -> Result<(), String> {
        let owner = RackOwner::Instrument(track);
        self.project
            .rack(owner)
            .and_then(|r| r.chains.get(index))
            .ok_or("The rack chain is gone. Select another chain.")?;
        // Undo gives back an old plugin with its current state.
        self.store_plugin_states();
        self.checkpoint("Chain instrument", None);
        let rack = self
            .project
            .rack_mut(owner)
            .ok_or("This device is not a rack. Select a rack first.")?;
        let gone = std::mem::replace(&mut rack.chains[index].instrument, instrument);
        rack.maps
            .retain(|map| !matches!(map.target, MacroTarget::ChainInstrument(c, _) if c == index));
        self.forget_chain_instrument(owner, gone);
        self.rebuild_graph();
        Ok(())
    }

    /// Remove what belongs to a chain instrument that left its chain: its
    /// samples, its automation and its MIDI learn connections.
    fn forget_chain_instrument(&mut self, owner: RackOwner, gone: Option<ChainInstrument>) {
        let (RackOwner::Instrument(track), Some(gone)) = (owner, gone) else {
            return;
        };
        super::chain_patch::drop_chain_samples(&mut self.project, track, &gone);
        if let Some(id) = gone.id {
            self.project.forget_lanes(&[id]);
            self.forget_device_learn(id);
        }
    }

    /// Load the audio file `path` into the sampler or the Sounder Patch of
    /// chain `index` of the instrument rack of track `track`. The sample goes
    /// into the samples of the track instrument, at the index of the sampler
    /// or of the slot of the patch.
    ///
    /// # Errors
    ///
    /// Gives a message if the chain has no sampler, its patch reads no sample or
    /// the audio output does not run.
    pub fn load_chain_sample(
        &mut self,
        track: TrackId,
        index: usize,
        path: PathBuf,
    ) -> Result<(), String> {
        let instrument = self
            .project
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .ok_or("The track has no instrument. Add an instrument first.")?;
        let rack = instrument
            .rack
            .as_deref()
            .ok_or("This device is not a rack. Select a rack first.")?;
        if let Some(id) = rack.chain_patch_id(index) {
            return self.drop_patch_sample(id, &path);
        }
        let chain = rack
            .chains
            .get(index)
            .and_then(|c| c.instrument.as_ref())
            .filter(|i| i.kind == InstrumentKind::Sampler)
            .ok_or("The chain has no sampler and no Sounder Patch.")?;
        let sample = match chain.sample {
            Some(sample) => sample,
            None => {
                let free = instrument.free_sample();
                let rack = self
                    .project
                    .rack_mut(RackOwner::Instrument(track))
                    .ok_or("This device is not a rack. Select a rack first.")?;
                if let Some(chain) = rack.chains[index].instrument.as_mut() {
                    chain.sample = Some(free);
                }
                free
            }
        };
        self.load_sample(track, sample, path)
    }

    /// Change a parameter of the plugin chain instrument with the plugin ID `id`.
    ///
    /// # Errors
    ///
    /// Gives a message if no chain has the plugin, or the parameter does not exist.
    pub fn set_chain_plugin_param(
        &mut self,
        id: DeviceId,
        index: usize,
        value: f32,
    ) -> Result<f32, String> {
        let (track, chain) = self
            .project
            .chain_instrument_place(id)
            .ok_or("No rack chain has this plugin.")?;
        self.set_chain_instrument_param(track, chain, index, value)
    }

    /// Change a parameter of the instrument of a rack chain. Give the clamped value.
    ///
    /// # Errors
    ///
    /// Gives a message if the chain, its instrument or the parameter does not exist.
    pub fn set_chain_instrument_param(
        &mut self,
        track: TrackId,
        chain: usize,
        index: usize,
        value: f32,
    ) -> Result<f32, String> {
        let owner = RackOwner::Instrument(track);
        let instrument = self
            .project
            .rack(owner)
            .and_then(|r| r.chains.get(chain))
            .and_then(|c| c.instrument.as_ref())
            .ok_or("The chain has no instrument.")?;
        if let Some(id) = instrument.id.filter(|_| instrument.is_patch()) {
            // The engine finds a patch by its ID: no new render graph.
            return self.set_device_param(id, index, value);
        }
        let plugin = instrument.id.filter(|_| instrument.plugin.is_some());
        let info = instrument_model_params(&instrument.model())
            .get(index)
            .ok_or_else(|| format!("Parameter {} is gone. Select another parameter.", index + 1))?;
        let value = info.clamp(value);
        if let Some(id) = plugin {
            self.plugins
                .sync_param(sounder_plugin::Owner::Chain(id), index, value);
        }
        self.checkpoint(
            "Chain instrument parameter",
            Some(&format!("chain instrument {track} {chain} {index}")),
        );
        set_chain_param(&mut self.project, owner, chain, index, value);
        // The chain instrument has no command: a new graph moves the voices.
        self.rebuild_graph();
        Ok(value)
    }

    /// Connect macro `index` of a rack to a parameter, over the full range of the parameter.
    ///
    /// # Errors
    ///
    /// Gives a message if the rack, the macro or the parameter does not exist.
    pub fn map_macro(
        &mut self,
        owner: RackOwner,
        index: usize,
        target: MacroTarget,
    ) -> Result<(), String> {
        if index >= MACROS {
            return Err(format!("A rack has {MACROS} macros."));
        }
        let (min, max) = self.target_range(owner, target)?;
        self.checkpoint("Map macro", None);
        let rack = self
            .project
            .rack_mut(owner)
            .ok_or("This device is not a rack. Select a rack first.")?;
        rack.maps.retain(|map| map.target != target);
        rack.maps.push(MacroMap {
            index,
            target,
            min,
            max,
        });
        Ok(())
    }

    /// Give the range of a macro target.
    fn target_range(&self, owner: RackOwner, target: MacroTarget) -> Result<(f32, f32), String> {
        let info = match target {
            MacroTarget::Device(id, param) => {
                let device = self
                    .project
                    .device(id)
                    .ok_or_else(|| format!("Device {id} is gone. Select another device."))?;
                model_params(device).get(param).copied()
            }
            MacroTarget::ChainInstrument(chain, param) => self
                .project
                .rack(owner)
                .and_then(|r| r.chains.get(chain))
                .and_then(|c| c.instrument.as_ref())
                .and_then(|i| instrument_params(i.kind).get(param).copied()),
        }
        .ok_or("The parameter is gone. Select another parameter.")?;
        Ok((info.min, info.max))
    }

    /// Remove macro mapping `map` (the index in the mapping list) of a rack.
    ///
    /// # Errors
    ///
    /// Gives a message if the rack or the mapping does not exist.
    pub fn unmap_macro(&mut self, owner: RackOwner, map: usize) -> Result<(), String> {
        self.project
            .rack(owner)
            .filter(|r| map < r.maps.len())
            .ok_or("The macro mapping is gone. Map the parameter again.")?;
        self.checkpoint("Remove macro mapping", None);
        if let Some(rack) = self.project.rack_mut(owner) {
            rack.maps.remove(map);
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Give macro `index` of a rack the name `name`. An empty name gives the
    /// default name back ("Macro 3").
    ///
    /// # Errors
    ///
    /// Gives a message if the rack or the macro does not exist.
    pub fn rename_macro(
        &mut self,
        owner: RackOwner,
        index: usize,
        name: &str,
    ) -> Result<(), String> {
        if index >= sounder_model::rack::MACROS {
            return Err("The macro is gone. Select a macro from 1 to 8.".into());
        }
        let current = self
            .project
            .rack(owner)
            .ok_or("The rack is gone. Select another rack.")?
            .macro_name(index);
        let name = name.trim();
        if name == current || (name.is_empty() && current == format!("Macro {}", index + 1)) {
            return Ok(());
        }
        self.checkpoint("Rename macro", None);
        if let Some(rack) = self.project.rack_mut(owner) {
            if rack.macro_names.len() <= index {
                rack.macro_names.resize(index + 1, String::new());
            }
            rack.macro_names[index] = name.to_owned();
            while rack.macro_names.last().is_some_and(String::is_empty) {
                rack.macro_names.pop();
            }
        }
        Ok(())
    }

    /// Change the range of macro mapping `map` of a rack.
    ///
    /// # Errors
    ///
    /// Gives a message if the rack or the mapping does not exist.
    pub fn set_macro_range(
        &mut self,
        owner: RackOwner,
        map: usize,
        min: f32,
        max: f32,
    ) -> Result<(), String> {
        let target = self
            .project
            .rack(owner)
            .and_then(|r| r.maps.get(map))
            .map(|m| m.target)
            .ok_or("The macro mapping is gone. Map the parameter again.")?;
        let (low, high) = self.target_range(owner, target)?;
        self.checkpoint("Macro range", Some(&format!("macro range {owner:?} {map}")));
        if let Some(entry) = self
            .project
            .rack_mut(owner)
            .and_then(|r| r.maps.get_mut(map))
        {
            entry.min = min.clamp(low, high);
            entry.max = max.clamp(low, high);
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Give the rack of a device in a rack chain: the rack owner. `None` for a
    /// device outside racks and for a pad chain device.
    pub fn rack_of_device(&self, id: DeviceId) -> Option<RackOwner> {
        match self.project.device_place(id)?.0 {
            ChainRef::Rack(rack, _) => Some(RackOwner::Device(rack)),
            ChainRef::InstrumentRack(track, _) => Some(RackOwner::Instrument(track)),
            ChainRef::Channel(_) | ChainRef::Pad(..) => None,
        }
    }
}

/// Set the parameters that macro `index` of the rack of `owner` controls in
/// `project`, after a change of the macro to `value`. The engine sets them itself.
pub(super) fn apply_macro_to(project: &mut Project, owner: RackOwner, index: usize, value: f32) {
    if index >= MACROS {
        return;
    }
    let Some(changes) = project.rack(owner).map(|r| r.macro_changes(index, value)) else {
        return;
    };
    for (target, value) in changes {
        match target {
            MacroTarget::Device(id, param) => {
                if let Some(device) = project.device_mut(id) {
                    store_device_value(device, param, value);
                }
            }
            MacroTarget::ChainInstrument(chain, param) => {
                set_chain_param(project, owner, chain, param, value);
            }
        }
    }
}

/// Set a parameter of a chain instrument in the model (see [`store_value`]).
pub(super) fn set_chain_param(
    project: &mut Project,
    owner: RackOwner,
    chain: usize,
    index: usize,
    value: f32,
) {
    if let Some(instrument) = project
        .rack_mut(owner)
        .and_then(|r| r.chains.get_mut(chain))
        .and_then(|c| c.instrument.as_mut())
    {
        let builtin = instrument.plugin.is_none();
        let all = builtin.then(|| instrument_params(instrument.kind));
        store_value(&mut instrument.params, all, index, value);
    }
}

/// Give the undo key of a chain change: changes of the same setting join one undo step.
fn change_key(change: &ChainChange) -> &'static str {
    match change {
        ChainChange::Name(_) => "name",
        ChainChange::Volume(_) => "volume",
        ChainChange::Pan(_) => "pan",
        ChainChange::Mute(_) => "mute",
        ChainChange::Solo(_) => "solo",
        ChainChange::Keys(_) => "keys",
        ChainChange::Velocities(_) => "velocities",
        ChainChange::Selector(_) => "selector",
    }
}

#[cfg(test)]
mod tests {
    use sounder_engine::ChannelTarget;

    use super::*;
    use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

    /// Give a controller with `count` audio tracks.
    fn controller_with_tracks(count: usize) -> (Controller, Vec<TrackId>) {
        let mut controller = offline_controller();
        let tracks = (0..count)
            .map(|_| controller.add_track(NewTrack::Audio, None).unwrap())
            .collect();
        (controller, tracks)
    }

    /// Review of phase 163: Synth v2 got its inserts (format 20) after the
    /// racks (format 6). The chain of an older file, or of an older rack preset,
    /// has a shorter list: a write to a new parameter stays in the model and in the file.
    #[test]
    fn a_short_list_of_an_older_file_keeps_each_new_parameter() {
        use crate::controller::mods::ModOwner;
        use crate::controller::project::transport_file;
        use sounder_dsp::synth2::{INSERT_TYPE, insert_param};
        use sounder_model::ProjectFile;
        let (mut c, _) = controller_with_tracks(0);
        let rack = NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Rack)));
        let track = c.add_track(rack, None).unwrap();
        let owner = RackOwner::Instrument(track);
        let eq = DeviceChoice::Builtin(DeviceKind::Eq);
        let device = c
            .insert_chain_device(ChainRef::InstrumentRack(track, 0), None, &eq)
            .unwrap();
        let all = instrument_params(InstrumentKind::Synth2);
        let (first, last) = (insert_param(0, INSERT_TYPE), all.len() - 1);
        let eq_last = c.project().device(device).unwrap().params.len() - 1;
        let value = |i: usize| all[i].max;
        let shorten = |c: &mut Controller| {
            let chain = &mut c.project.rack_mut(owner).unwrap().chains[0];
            chain.instrument.as_mut().unwrap().params.truncate(first);
            c.project.device_mut(device).unwrap().params.truncate(1);
        };
        let saved = |c: &Controller| {
            let (mut file, _) = ProjectFile::new(c.project(), transport_file(&c.settings), None);
            file.version = 19;
            let text = file.to_text().unwrap();
            let project = ProjectFile::from_text(&text).unwrap().into_project(None);
            let project = project.project;
            let chain = &project.rack(owner).unwrap().chains[0];
            (
                chain.instrument.as_ref().unwrap().params.clone(),
                project.device(device).unwrap().params.clone(),
            )
        };
        let mut expected = sounder_dsp::param::defaults(all);
        expected[last] = value(last);

        // The chain panel, then the voice route, then the wavetables.
        shorten(&mut c);
        assert_eq!(saved(&c).0.len(), first, "the file has the short list");
        c.set_chain_instrument_param(track, 0, last, value(last))
            .unwrap();
        assert_eq!(saved(&c).0, expected);
        let place = ModOwner::Chain(track, 0);
        shorten(&mut c);
        c.set_route(place, Default::default(), &[(last, value(last))])
            .unwrap();
        assert_eq!(saved(&c).0, expected);
        shorten(&mut c);
        c.set_waves(place, Default::default(), &[(last, value(last))])
            .unwrap();
        assert_eq!(saved(&c).0, expected);

        // A macro reaches the instrument and a device of the chain.
        shorten(&mut c);
        for target in [
            MacroTarget::ChainInstrument(0, last),
            MacroTarget::Device(device, eq_last),
        ] {
            c.map_macro(owner, 0, target).unwrap();
        }
        c.set_instrument_param(track, 0, 1.0).unwrap();
        let (instrument, device_params) = saved(&c);
        assert_eq!(instrument, expected);
        let infos = sounder_engine::device_params(DeviceKind::Eq);
        let mut eq_expected = sounder_dsp::param::defaults(infos);
        // The short list has the first value of a new EQ.
        eq_expected[0] = sounder_dsp::effects::eq::start_values(5)[0];
        eq_expected[eq_last] = infos[eq_last].max;
        assert_eq!(device_params, eq_expected);
    }

    #[test]
    fn macros_get_names_and_undo_gives_the_old_name() {
        let (mut controller, tracks) = controller_with_tracks(1);
        let rack = controller
            .insert_device(
                ChannelTarget::Track(tracks[0]),
                None,
                &DeviceChoice::Builtin(DeviceKind::AudioRack),
            )
            .unwrap();
        let owner = RackOwner::Device(rack);
        controller.rename_macro(owner, 2, " Brightness ").unwrap();
        let names = |c: &Controller| c.project().rack(owner).unwrap().macro_name(2);
        assert_eq!(names(&controller), "Brightness");
        assert_eq!(
            controller.project().rack(owner).unwrap().macro_names.len(),
            3
        );
        controller.rename_macro(owner, 2, "").unwrap();
        assert_eq!(names(&controller), "Macro 3");
        assert!(
            controller
                .project()
                .rack(owner)
                .unwrap()
                .macro_names
                .is_empty()
        );
        controller.undo().unwrap();
        assert_eq!(names(&controller), "Brightness");
        assert!(controller.rename_macro(owner, 8, "x").is_err());
    }

    #[test]
    fn devices_move_into_a_rack_and_out_of_it() {
        let (mut controller, tracks) = controller_with_tracks(1);
        let target = ChannelTarget::Track(tracks[0]);
        let builtin = |kind| DeviceChoice::Builtin(kind);
        let eq = controller
            .insert_device(target, None, &builtin(DeviceKind::Eq))
            .unwrap();
        let rack = controller
            .insert_device(target, None, &builtin(DeviceKind::AudioRack))
            .unwrap();
        controller.add_rack_chain(RackOwner::Device(rack)).unwrap();
        // Into the rack: the device leaves the track chain.
        let moved = controller
            .move_device_to_chain(eq, ChainRef::Rack(rack, 0), None, false)
            .unwrap();
        let chain = |c: &Controller| c.project().chain(ChainRef::Rack(rack, 0)).unwrap().to_vec();
        assert_eq!(chain(&controller).len(), 1);
        assert_eq!(controller.project().devices(target).unwrap().len(), 1);
        // A rack cannot go into its own chain.
        assert!(
            controller
                .move_device_to_chain(rack, ChainRef::Rack(rack, 0), None, false)
                .is_err()
        );
        // Out of the rack, before the rack.
        controller
            .move_device_to_chain(moved, ChainRef::Channel(target), Some(0), false)
            .unwrap();
        assert!(chain(&controller).is_empty());
        let kinds: Vec<_> = controller
            .project()
            .devices(target)
            .unwrap()
            .iter()
            .map(|d| d.kind)
            .collect();
        assert_eq!(kinds, [DeviceKind::Eq, DeviceKind::AudioRack]);
        // A copy keeps the device in its place.
        let first = controller.project().devices(target).unwrap()[0].id;
        controller
            .move_device_to_chain(first, ChainRef::Rack(rack, 0), None, true)
            .unwrap();
        assert_eq!(chain(&controller).len(), 1);
        assert_eq!(controller.project().devices(target).unwrap().len(), 2);
        controller.undo().unwrap();
        assert!(chain(&controller).is_empty());
    }

    #[test]
    fn audio_rack_chains_devices_and_undo() {
        let (mut controller, tracks) = controller_with_tracks(1);
        let target = ChannelTarget::Track(tracks[0]);
        let rack = controller
            .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::AudioRack))
            .unwrap();
        let owner = RackOwner::Device(rack);
        assert_eq!(controller.add_rack_chain(owner).unwrap(), 0);
        assert_eq!(controller.add_rack_chain(owner).unwrap(), 1);
        let eq = controller
            .insert_chain_device(
                ChainRef::Rack(rack, 1),
                None,
                &DeviceChoice::Builtin(DeviceKind::Eq),
            )
            .unwrap();
        assert_eq!(
            controller.project().device_place(eq),
            Some((ChainRef::Rack(rack, 1), 0))
        );
        assert_eq!(controller.project().device_channel(eq), Some(target));
        assert_eq!(controller.rack_of_device(eq), Some(owner));
        // A MIDI effect does not go into an audio rack.
        assert!(
            controller
                .insert_chain_device(
                    ChainRef::Rack(rack, 0),
                    None,
                    &DeviceChoice::Builtin(DeviceKind::Chord),
                )
                .is_err()
        );
        // The macro sets the mapped parameter in the model.
        controller
            .map_macro(owner, 0, MacroTarget::Device(eq, 0))
            .unwrap();
        controller.set_device_param(rack, 0, 1.0).unwrap();
        let info = model_params(controller.project().device(eq).unwrap())[0];
        assert_eq!(controller.project().device(eq).unwrap().params[0], info.max);
        controller
            .change_rack_chain(owner, 1, ChainChange::Mute(true))
            .unwrap();
        assert!(controller.project().rack(owner).unwrap().chains[1].mute);
        // Removing the chain removes the device and the mapping.
        controller.remove_rack_chain(owner, 1).unwrap();
        assert!(controller.project().device(eq).is_none());
        assert!(controller.project().rack(owner).unwrap().maps.is_empty());
        controller.undo().unwrap();
        assert!(controller.project().device(eq).is_some());
        assert_eq!(controller.project().rack(owner).unwrap().maps.len(), 1);
    }

    #[test]
    fn duplicate_rack_copies_chains_with_new_ids() {
        let (mut controller, tracks) = controller_with_tracks(1);
        let target = ChannelTarget::Track(tracks[0]);
        let eq = controller
            .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::Eq))
            .unwrap();
        let rack = controller.group_into_rack(eq).unwrap();
        controller
            .map_macro(RackOwner::Device(rack), 0, MacroTarget::Device(eq, 1))
            .unwrap();
        let copy = controller.duplicate_device(rack).unwrap();
        let copied = controller.project().rack(RackOwner::Device(copy)).unwrap();
        let inner = copied.chains[0].devices[0].id;
        assert_ne!(inner, eq);
        assert_eq!(copied.maps[0].target, MacroTarget::Device(inner, 1));
        // A device in a chain can be duplicated in its chain.
        let second = controller.duplicate_device(inner).unwrap();
        assert_eq!(
            controller.project().device_place(second),
            Some((ChainRef::Rack(copy, 0), 1))
        );
    }

    #[test]
    fn group_into_rack_keeps_the_device() {
        let (mut controller, tracks) = controller_with_tracks(1);
        let target = ChannelTarget::Track(tracks[0]);
        let eq = controller
            .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::Eq))
            .unwrap();
        controller.set_device_param(eq, 0, 100.0).unwrap();
        let rack = controller.group_into_rack(eq).unwrap();
        let devices = controller.project().devices(target).unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].kind, DeviceKind::AudioRack);
        let chain = &devices[0].rack.as_ref().unwrap().chains[0];
        assert_eq!(chain.devices[0].params[0], 100.0);
        assert_eq!(devices[0].id, rack);
    }

    #[test]
    fn instrument_rack_chains_and_drum_pad_chains() {
        let (mut controller, _) = controller_with_tracks(0);
        let track = controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Rack))),
                None,
            )
            .unwrap();
        let owner = RackOwner::Instrument(track);
        assert_eq!(controller.project().rack(owner).unwrap().chains.len(), 1);
        controller.add_rack_chain(owner).unwrap();
        controller
            .set_chain_instrument_param(track, 1, 0, 2.0)
            .unwrap();
        let chain = &controller.project().rack(owner).unwrap().chains[1];
        assert_eq!(chain.instrument.as_ref().unwrap().params[0], 2.0);
        controller
            .change_rack_chain(owner, 1, ChainChange::Keys(Zone { low: 70, high: 60 }))
            .unwrap();
        let chain = &controller.project().rack(owner).unwrap().chains[1];
        assert_eq!(chain.keys, Zone { low: 60, high: 70 });
        assert!(
            controller
                .set_chain_instrument(track, 0, Some(InstrumentKind::Drums))
                .is_err()
        );

        let drums = controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Drums))),
                None,
            )
            .unwrap();
        let id = controller
            .insert_chain_device(
                ChainRef::Pad(drums, 2),
                None,
                &DeviceChoice::Builtin(DeviceKind::Reverb),
            )
            .unwrap();
        let instrument = controller
            .project()
            .track(drums)
            .unwrap()
            .instrument
            .clone()
            .unwrap();
        assert_eq!(instrument.pad_chain(2)[0].id, id);
        use sounder_dsp::drums::{OUTPUT, pad_param};
        assert_eq!(instrument.params[pad_param(2, OUTPUT)], 1.0);
        controller.set_device_param(id, 0, 0.5).unwrap();
        controller.remove_device(id).unwrap();
        assert!(
            controller
                .project()
                .track(drums)
                .unwrap()
                .instrument
                .as_ref()
                .unwrap()
                .pad_chain(2)
                .is_empty()
        );
    }
}
