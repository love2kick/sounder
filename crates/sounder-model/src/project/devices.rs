//! The devices of all channels: find, add, remove and move them.

use std::path::{Path, PathBuf};

use crate::automation::AutomationTarget;
use crate::device::{DeviceId, DeviceKind, DeviceModel};
use crate::plugin::PluginRef;
use crate::rack::{all_device_ids, find_device, find_device_mut, find_list_mut, visit_devices_mut};

use super::Project;
use super::ids::ChannelTarget;

impl Project {
    /// The device chain of a mixer channel. `None` if the channel does not exist.
    pub fn devices(&self, target: ChannelTarget) -> Option<&[DeviceModel]> {
        match target {
            ChannelTarget::Track(id) => self.track(id).map(|t| &t.devices[..]),
            ChannelTarget::Return(id) => self.return_track(id).map(|r| &r.devices[..]),
            ChannelTarget::Master => Some(&self.master_devices),
        }
    }

    pub(super) fn devices_mut(&mut self, target: ChannelTarget) -> Option<&mut Vec<DeviceModel>> {
        match target {
            ChannelTarget::Track(id) => self.track_mut(id).map(|t| &mut t.devices),
            ChannelTarget::Return(id) => self
                .returns
                .iter_mut()
                .find(|r| r.id == id)
                .map(|r| &mut r.devices),
            ChannelTarget::Master => Some(&mut self.master_devices),
        }
    }

    /// All device lists with their channels: the chains of the channels, and
    /// the rack chains and the pad chains of the track instruments. The lists
    /// in rack devices are not in it: see [`crate::rack::find_device`].
    fn chains(&self) -> impl Iterator<Item = (ChannelTarget, &Vec<DeviceModel>)> {
        let tracks = self.tracks.iter().flat_map(|t| {
            let target = ChannelTarget::Track(t.id);
            t.device_lists().map(move |list| (target, list))
        });
        let returns = self
            .returns
            .iter()
            .map(|r| (ChannelTarget::Return(r.id), &r.devices));
        tracks
            .chain(returns)
            .chain([(ChannelTarget::Master, &self.master_devices)])
    }

    /// The lists of [`Self::chains`], for a change (see [`crate::rack::find_list_mut`]).
    pub(super) fn chains_mut(
        &mut self,
    ) -> impl Iterator<Item = (ChannelTarget, &mut Vec<DeviceModel>)> {
        let tracks = self.tracks.iter_mut().flat_map(|t| {
            let target = ChannelTarget::Track(t.id);
            t.device_lists_mut().map(move |list| (target, list))
        });
        let returns = self
            .returns
            .iter_mut()
            .map(|r| (ChannelTarget::Return(r.id), &mut r.devices));
        tracks.chain(returns).chain(std::iter::once((
            ChannelTarget::Master,
            &mut self.master_devices,
        )))
    }

    /// Add a device at the end of the chain of a channel. Give its ID.
    ///
    /// A MIDI effect goes after the last MIDI effect of the chain. Gives
    /// `None` if the channel does not exist, or for a MIDI effect on a
    /// channel that is not a MIDI track.
    pub fn add_device(
        &mut self,
        target: ChannelTarget,
        kind: DeviceKind,
        params: Vec<f32>,
    ) -> Option<DeviceId> {
        self.push_device(target, kind, params, None)
    }

    /// Give the IDs of all plugin devices, also in rack chains and pad chains.
    pub fn plugin_device_ids(&self) -> Vec<DeviceId> {
        let mut ids = Vec::new();
        for (_, list) in self.chains() {
            plugin_device_ids(list, &mut ids);
        }
        ids
    }

    /// Add a plugin device at the end of the chain of a channel. Give its ID,
    /// or `None` if the channel does not exist.
    pub fn add_plugin_device(
        &mut self,
        target: ChannelTarget,
        plugin: PluginRef,
        params: Vec<f32>,
    ) -> Option<DeviceId> {
        self.push_device(target, DeviceKind::Plugin, params, Some(plugin))
    }

    fn push_device(
        &mut self,
        target: ChannelTarget,
        kind: DeviceKind,
        params: Vec<f32>,
        plugin: Option<PluginRef>,
    ) -> Option<DeviceId> {
        let id = DeviceId(self.next_device);
        if kind.is_midi() {
            let ChannelTarget::Track(track) = target else {
                return None;
            };
            self.track(track).filter(|t| t.midi)?;
        }
        let chain = self.devices_mut(target)?;
        let device = DeviceModel {
            plugin,
            rack: kind.is_rack().then(Box::default),
            ..new_device(id, kind, params)
        };
        let position = if kind.is_midi() {
            midi_effect_count(chain)
        } else {
            chain.len()
        };
        chain.insert(position, device);
        self.next_device += 1;
        self.mark_modulators(target);
        Some(id)
    }

    /// Insert a device at `position` in the chain of a channel. `None` or a
    /// position after the end adds it at the end. Give its ID, or `None` if
    /// the channel does not exist.
    pub fn insert_device(
        &mut self,
        target: ChannelTarget,
        position: Option<usize>,
        kind: DeviceKind,
        params: Vec<f32>,
        plugin: Option<PluginRef>,
    ) -> Option<DeviceId> {
        let id = self.push_device(target, kind, params, plugin)?;
        if let Some(position) = position {
            self.move_device(id, position);
        }
        Some(id)
    }

    /// Give the ID that the next new device gets.
    pub fn next_device_id(&self) -> DeviceId {
        DeviceId(self.next_device)
    }

    /// Give the channel and the chain position of a device, or `None`.
    pub fn device_location(&self, id: DeviceId) -> Option<(ChannelTarget, usize)> {
        let tracks = self
            .tracks
            .iter()
            .map(|t| (ChannelTarget::Track(t.id), &t.devices));
        let returns = self
            .returns
            .iter()
            .map(|r| (ChannelTarget::Return(r.id), &r.devices));
        tracks
            .chain(returns)
            .chain(std::iter::once((
                ChannelTarget::Master,
                &self.master_devices,
            )))
            .find_map(|(target, chain)| {
                chain
                    .iter()
                    .position(|d| d.id == id)
                    .map(|index| (target, index))
            })
    }

    /// The device with the ID `id`, also a device in a rack chain or a pad chain.
    pub fn device(&self, id: DeviceId) -> Option<&DeviceModel> {
        self.chains().find_map(|(_, list)| find_device(list, id))
    }

    /// Give the impulse files of all convolution reverbs, also in rack chains and pad chains.
    pub fn impulse_files(&self) -> Vec<PathBuf> {
        self.chains()
            .flat_map(|(_, list)| crate::rack::impulse_files(list))
            .collect()
    }

    /// Change the impulse files of all convolution reverbs of [`Self::impulse_files`].
    pub fn change_impulse_files(&mut self, change: &dyn Fn(&Path) -> PathBuf) {
        self.touch();
        for (_, list) in self.chains_mut() {
            crate::project_file::change_impulse_files(list, change);
        }
    }

    /// The device with the ID `id`, for a change.
    pub fn device_mut(&mut self, id: DeviceId) -> Option<&mut DeviceModel> {
        self.touch();
        self.chains_mut()
            .find_map(|(_, chain)| find_device_mut(chain, id))
    }

    /// Give the channel of a device, also of a device in a rack chain or a pad
    /// chain, and of the instrument of a rack chain.
    pub fn device_channel(&self, id: DeviceId) -> Option<ChannelTarget> {
        self.chains()
            .find_map(|(target, list)| find_device(list, id).map(|_| target))
            .or_else(|| {
                let (track, _) = self.chain_instrument_place(id)?;
                Some(ChannelTarget::Track(track))
            })
    }

    /// Give a new ID for a device, or for an instrument in a rack chain.
    pub fn new_device_id(&mut self) -> DeviceId {
        self.touch();
        let id = DeviceId(self.next_device);
        self.next_device += 1;
        id
    }

    /// Remove a device and its automation lanes. Give the removed device.
    ///
    /// The macro mappings to the device (and to the devices in its racks) are removed.
    pub fn remove_device(&mut self, id: DeviceId) -> Option<DeviceModel> {
        self.touch();
        let removed = self.chains_mut().find_map(|(_, chain)| {
            let list = find_list_mut(chain, id)?;
            let index = list.iter().position(|d| d.id == id)?;
            Some(list.remove(index))
        })?;
        let mut gone = Vec::new();
        all_device_ids(std::slice::from_ref(&removed), &mut gone);
        for (_, chain) in self.chains_mut() {
            visit_devices_mut(chain, &mut |device| {
                if let Some(rack) = &mut device.rack {
                    for id in &gone {
                        rack.forget_device(*id);
                    }
                }
            });
        }
        for track in &mut self.tracks {
            if let Some(rack) = track.instrument.as_mut().and_then(|i| i.rack.as_mut()) {
                for id in &gone {
                    rack.forget_device(*id);
                }
            }
        }
        self.retain_lanes(
            |target| !matches!(target, AutomationTarget::Device(d, _) if gone.contains(&d)),
        );
        Some(removed)
    }

    /// Move a device to `position` in its chain. A position after the end moves it to the end.
    ///
    /// Gives `false` if the device does not exist.
    pub fn move_device(&mut self, id: DeviceId, position: usize) -> bool {
        self.touch();
        self.chains_mut().any(|(_, chain)| {
            let Some(chain) = find_list_mut(chain, id) else {
                return false;
            };
            let Some(index) = chain.iter().position(|d| d.id == id) else {
                return false;
            };
            let position = place_after_move(chain, index, position);
            let device = chain.remove(index);
            chain.insert(position, device);
            true
        })
    }

    /// Tell if [`Self::move_device`] with the same values changes nothing: the device is at its
    /// place already. Gives `None` if the device does not exist.
    pub fn move_device_keeps(&self, id: DeviceId, position: usize) -> Option<bool> {
        let (chain, index) = self.device_place(id)?;
        let list = self.chain(chain)?;
        Some(place_after_move(list, index, position) == index)
    }
}

/// Give the place that the device at `index` of `chain` gets with a move to `position`: the
/// MIDI effects stay before the audio effects.
fn place_after_move(chain: &[DeviceModel], index: usize, position: usize) -> usize {
    let others = chain
        .iter()
        .enumerate()
        .filter(|(other, _)| *other != index);
    let midi = others
        .take_while(|(_, device)| device.kind.is_midi())
        .count();
    if chain[index].kind.is_midi() {
        position.min(midi)
    } else {
        position.clamp(midi, chain.len() - 1)
    }
}

/// Give a device with the values `params` and nothing else.
pub(super) fn new_device(id: DeviceId, kind: DeviceKind, params: Vec<f32>) -> DeviceModel {
    DeviceModel {
        old_ranges: false,
        modulation: Vec::new(),
        modulator: None,
        sidechain: None,
        id,
        kind,
        params,
        bypass: false,
        plugin: None,
        rack: None,
        impulse: None,
        patch: None,
    }
}

/// Give the number of MIDI effects at the start of a device chain.
pub(super) fn midi_effect_count(chain: &[DeviceModel]) -> usize {
    chain.iter().take_while(|d| d.kind.is_midi()).count()
}

/// Add the IDs of the plugin devices of a list and of the racks in it to `out`.
fn plugin_device_ids(list: &[DeviceModel], out: &mut Vec<DeviceId>) {
    for device in list {
        if device.plugin.is_some() {
            out.push(device.id);
        } else if let Some(rack) = &device.rack {
            for chain in &rack.chains {
                plugin_device_ids(&chain.devices, out);
            }
        }
    }
}
