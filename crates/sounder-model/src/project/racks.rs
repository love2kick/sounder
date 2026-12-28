//! The racks and the instruments in their chains.

use crate::device::{DeviceId, DeviceKind, DeviceModel};
use crate::midi::InstrumentModel;
use crate::rack::{ChainInstrument, RackModel, all_device_ids, find_list_mut};

use super::Project;
use super::copies::{follow_maps, follow_modulation};
use super::devices::new_device;
use super::ids::{ChainRef, ChannelTarget, RackOwner, TrackId};

impl Project {
    /// Put a device into a new rack of the kind `kind` at its place. The
    /// device keeps its ID (so its automation stays), the rack gets a new ID
    /// and the values `params`. Give the ID of the rack, or `None` if the
    /// device does not exist.
    pub fn group_device(
        &mut self,
        id: DeviceId,
        kind: DeviceKind,
        params: Vec<f32>,
    ) -> Option<DeviceId> {
        self.touch();
        let rack_id = DeviceId(self.next_device);
        let list = self
            .chains_mut()
            .find_map(|(_, chain)| find_list_mut(chain, id))?;
        let index = list.iter().position(|d| d.id == id)?;
        let device = list.remove(index);
        let mut chain = crate::rack::RackChain::new(device.name());
        chain.devices.push(device);
        let rack = RackModel {
            chains: vec![chain],
            ..RackModel::default()
        };
        let device = DeviceModel {
            rack: Some(Box::new(rack)),
            ..new_device(rack_id, kind, params)
        };
        list.insert(index, device);
        self.next_device += 1;
        Some(rack_id)
    }

    /// The rack of a rack device or of an instrument rack.
    pub fn rack(&self, owner: RackOwner) -> Option<&RackModel> {
        match owner {
            RackOwner::Device(id) => self.device(id)?.rack.as_deref(),
            RackOwner::Instrument(track) => self.track(track)?.instrument.as_ref()?.rack.as_deref(),
        }
    }

    /// The rack of a rack device or of an instrument rack, for a change.
    pub fn rack_mut(&mut self, owner: RackOwner) -> Option<&mut RackModel> {
        self.touch();
        match owner {
            RackOwner::Device(id) => self.device_mut(id)?.rack.as_deref_mut(),
            RackOwner::Instrument(track) => self
                .track_mut(track)?
                .instrument
                .as_mut()?
                .rack
                .as_deref_mut(),
        }
    }

    /// Give the chain of a rack as a [`ChainRef`].
    pub fn rack_chain(owner: RackOwner, index: usize) -> ChainRef {
        match owner {
            RackOwner::Device(id) => ChainRef::Rack(id, index),
            RackOwner::Instrument(track) => ChainRef::InstrumentRack(track, index),
        }
    }

    /// Put `rack` in the place of the rack of `owner`: for example from a
    /// preset. The devices of `rack` get new IDs. The automation lanes of the
    /// devices of the old rack are removed. Give `false` if the rack does not exist.
    pub fn replace_rack(&mut self, owner: RackOwner, mut rack: RackModel) -> bool {
        self.touch();
        let Some(old) = self.rack(owner) else {
            return false;
        };
        let mut gone = Vec::new();
        for chain in &old.chains {
            all_device_ids(&chain.devices, &mut gone);
            gone.extend(chain.instrument.as_ref().and_then(|i| i.id));
        }
        let mut new_ids = Vec::new();
        for chain in &mut rack.chains {
            self.renumber_list(&mut chain.devices, &mut new_ids);
        }
        follow_maps(&mut rack, &new_ids);
        self.renumber_chain_instruments(&mut rack, &mut new_ids);
        for chain in &mut rack.chains {
            follow_modulation(&mut chain.devices, &new_ids);
        }
        if let Some(place) = self.rack_mut(owner) {
            *place = rack;
        }
        let channel = match owner {
            RackOwner::Device(id) => self.device_channel(id),
            RackOwner::Instrument(track) => Some(ChannelTarget::Track(track)),
        };
        if let Some(channel) = channel {
            self.mark_modulators(channel);
        }
        self.forget_lanes(&gone);
        true
    }

    /// Give an ID to each instrument in the chains of the rack `instrument` that has none, for
    /// example of an older project file.
    pub(super) fn name_chain_instruments(&mut self, instrument: &mut InstrumentModel) {
        let chains = instrument.rack.iter_mut().flat_map(|rack| &mut rack.chains);
        let instruments = chains.filter_map(|chain| chain.instrument.as_mut());
        for instrument in instruments.filter(|instrument| instrument.id.is_none()) {
            instrument.id = Some(self.new_device_id());
        }
    }

    /// The chain instrument with the ID `id`, in the instrument rack of a track.
    pub fn chain_instrument(&self, id: DeviceId) -> Option<&ChainInstrument> {
        self.tracks
            .iter()
            .filter_map(|t| t.instrument.as_ref()?.rack.as_deref())
            .flat_map(|rack| &rack.chains)
            .filter_map(|chain| chain.instrument.as_ref())
            .find(|instrument| instrument.id == Some(id))
    }

    /// Give the plugin IDs of all plugin chain instruments.
    pub fn chain_plugin_ids(&self) -> Vec<DeviceId> {
        self.tracks
            .iter()
            .filter_map(|t| t.instrument.as_ref()?.rack.as_deref())
            .flat_map(|rack| &rack.chains)
            .filter_map(|chain| chain.instrument.as_ref())
            .filter(|instrument| instrument.plugin.is_some())
            .filter_map(|instrument| instrument.id)
            .collect()
    }

    /// Give the track and the chain index of the chain instrument with the ID `id`.
    pub fn chain_instrument_place(&self, id: DeviceId) -> Option<(TrackId, usize)> {
        self.tracks.iter().find_map(|t| {
            let rack = t.instrument.as_ref()?.rack.as_deref()?;
            let chain = rack
                .chains
                .iter()
                .position(|c| c.instrument.as_ref().is_some_and(|i| i.id == Some(id)))?;
            Some((t.id, chain))
        })
    }

    /// The chain instrument with the ID `id`, for a change.
    pub fn chain_instrument_mut(&mut self, id: DeviceId) -> Option<&mut ChainInstrument> {
        self.touch();
        self.tracks
            .iter_mut()
            .filter_map(|t| t.instrument.as_mut()?.rack.as_deref_mut())
            .flat_map(|rack| &mut rack.chains)
            .filter_map(|chain| chain.instrument.as_mut())
            .find(|instrument| instrument.id == Some(id))
    }
}
