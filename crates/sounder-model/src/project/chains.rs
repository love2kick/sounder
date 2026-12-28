//! The device lists of the channels, the racks and the drum pads.

use crate::device::{DeviceId, DeviceKind, DeviceModel};
use crate::midi::{DRUM_PADS as PADS, InstrumentKind};

use super::Project;
use super::devices::midi_effect_count;
use super::ids::{ChainRef, ChannelTarget};
use super::track::TrackModel;

impl Project {
    /// Give the chain and the position of a device: also of a device in a rack
    /// chain or a pad chain.
    pub fn device_place(&self, id: DeviceId) -> Option<(ChainRef, usize)> {
        if let Some((target, index)) = self.device_location(id) {
            return Some((ChainRef::Channel(target), index));
        }
        for track in &self.tracks {
            let mut found = None;
            find_place(&track.devices, id, &mut found);
            if let Some(instrument) = &track.instrument {
                if let Some(rack) = &instrument.rack {
                    for (chain, c) in rack.chains.iter().enumerate() {
                        if let Some(index) = c.devices.iter().position(|d| d.id == id) {
                            return Some((ChainRef::InstrumentRack(track.id, chain), index));
                        }
                        find_place(&c.devices, id, &mut found);
                    }
                }
                for (pad, list) in instrument.pad_chains.iter().enumerate() {
                    if let Some(index) = list.iter().position(|d| d.id == id) {
                        return Some((ChainRef::Pad(track.id, pad), index));
                    }
                    find_place(list, id, &mut found);
                }
            }
            if found.is_some() {
                return found;
            }
        }
        let mut found = None;
        for list in self
            .returns
            .iter()
            .map(|r| &r.devices)
            .chain(std::iter::once(&self.master_devices))
        {
            find_place(list, id, &mut found);
        }
        found
    }

    /// The device list of a chain.
    pub fn chain(&self, chain: ChainRef) -> Option<&[DeviceModel]> {
        match chain {
            ChainRef::Channel(target) => self.devices(target),
            ChainRef::Rack(rack, index) => self
                .device(rack)
                .and_then(|d| d.rack.as_ref())
                .and_then(|r| r.chains.get(index))
                .map(|c| &c.devices[..]),
            ChainRef::InstrumentRack(track, index) => self
                .track(track)
                .and_then(|t| t.instrument.as_ref())
                .and_then(|i| i.rack.as_ref())
                .and_then(|r| r.chains.get(index))
                .map(|c| &c.devices[..]),
            ChainRef::Pad(track, pad) => self
                .track(track)
                .and_then(|t| t.instrument.as_ref())
                .filter(|i| i.kind == InstrumentKind::Drums && pad < PADS)
                .map(|i| i.pad_chain(pad)),
        }
    }

    /// The device list of a chain, for a change.
    pub fn chain_mut(&mut self, chain: ChainRef) -> Option<&mut Vec<DeviceModel>> {
        self.touch();
        match chain {
            ChainRef::Channel(target) => self.devices_mut(target),
            ChainRef::Rack(rack, index) => self
                .device_mut(rack)
                .and_then(|d| d.rack.as_mut())
                .and_then(|r| r.chains.get_mut(index))
                .map(|c| &mut c.devices),
            ChainRef::InstrumentRack(track, index) => self
                .track_mut(track)
                .and_then(|t| t.instrument.as_mut())
                .and_then(|i| i.rack.as_mut())
                .and_then(|r| r.chains.get_mut(index))
                .map(|c| &mut c.devices),
            ChainRef::Pad(track, pad) => self
                .track_mut(track)
                .and_then(|t| t.instrument.as_mut())
                .filter(|i| i.kind == InstrumentKind::Drums && pad < PADS)
                .map(|i| i.pad_chain_mut(pad)),
        }
    }

    /// Insert a copy of a device model at `position` in a chain. `None` or a
    /// position after the end adds it at the end. The device and the devices
    /// in its racks get new IDs. Give the new ID, or `None` if the chain does
    /// not exist or does not take the device: a MIDI effect goes only to a
    /// MIDI track or a MIDI rack, an audio effect not to a MIDI rack.
    pub fn insert_device_model(
        &mut self,
        chain: ChainRef,
        position: Option<usize>,
        mut model: DeviceModel,
    ) -> Option<DeviceId> {
        if !self.chain_takes(chain, model.kind) {
            return None;
        }
        let mut new_ids = Vec::new();
        self.renumber_list(std::slice::from_mut(&mut model), &mut new_ids);
        let id = model.id;
        let list = self.chain_mut(chain)?;
        let midi = midi_effect_count(list);
        let end = if model.kind.is_midi() {
            midi
        } else {
            list.len()
        };
        let position = position.map_or(end, |p| {
            if model.kind.is_midi() {
                p.min(midi)
            } else {
                p.clamp(midi, list.len())
            }
        });
        list.insert(position, model);
        if let Some(channel) = self.device_channel(id) {
            self.mark_modulators(channel);
        }
        Some(id)
    }

    /// Tell if a chain exists and takes a device of the kind `kind`.
    pub fn chain_takes(&self, chain: ChainRef, kind: DeviceKind) -> bool {
        if self.chain(chain).is_none() {
            return false;
        }
        match chain {
            ChainRef::Channel(ChannelTarget::Track(track)) => {
                !kind.is_midi() || self.track(track).is_some_and(TrackModel::is_midi)
            }
            ChainRef::Channel(_) | ChainRef::InstrumentRack(..) | ChainRef::Pad(..) => {
                !kind.is_midi()
            }
            ChainRef::Rack(rack, _) => {
                let midi_rack = self
                    .device(rack)
                    .is_some_and(|d| d.kind == DeviceKind::MidiRack);
                kind.is_midi() == midi_rack
            }
        }
    }
}

/// Find the chain and the position of a device in the racks of a list.
fn find_place(list: &[DeviceModel], id: DeviceId, found: &mut Option<(ChainRef, usize)>) {
    for device in list {
        let Some(rack) = &device.rack else { continue };
        for (index, chain) in rack.chains.iter().enumerate() {
            if let Some(position) = chain.devices.iter().position(|d| d.id == id) {
                *found = Some((ChainRef::Rack(device.id, index), position));
                return;
            }
            find_place(&chain.devices, id, found);
            if found.is_some() {
                return;
            }
        }
    }
}
