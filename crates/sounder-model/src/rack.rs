//! Racks: devices that hold parallel chains, with macro controls.
//!
//! A rack is a device ([`crate::DeviceKind::AudioRack`],
//! [`crate::DeviceKind::MidiRack`]) or an instrument
//! ([`crate::InstrumentKind::Rack`]). Its parameters are the 8 macros, the
//! chain selector and the mix (see [`MACROS`], [`SELECTOR`], [`MIX`]).
//!
//! - All chains of a rack get the same input. The outputs add up.
//! - The chain selector is a value from 0 to 127. A chain plays only while
//!   the selector is in its selector zone.
//! - In an instrument rack and a MIDI rack, a note goes only to the chains
//!   with the pitch in the key zone and the velocity in the velocity zone.
//! - A macro is a value from 0 to 1. Each mapping of a macro sets one
//!   parameter to `min + (max - min) * macro`.

use serde::{Deserialize, Serialize};

use crate::device::{DeviceId, DeviceModel};
use crate::midi::{InstrumentKind, InstrumentModel};
use crate::plugin::PluginRef;

/// The number of macros of a rack.
pub const MACROS: usize = 8;

/// The rack parameter of the chain selector, from 0 to 127. The macros are the parameters before it.
pub const SELECTOR: usize = MACROS;

/// The rack parameter of the mix of an audio rack: 0 is the input, 1 is the chains.
pub const MIX: usize = MACROS + 1;

/// The number of rack parameters.
pub const RACK_PARAM_COUNT: usize = MACROS + 2;

/// The most chains of one rack.
pub const MAX_CHAINS: usize = 16;

/// A range of MIDI values (pitch, velocity or selector), both ends included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Zone {
    /// The lowest value in the zone.
    pub low: u8,
    /// The highest value in the zone.
    pub high: u8,
}

impl Zone {
    /// The zone with all values from 0 to 127.
    pub const FULL: Self = Self { low: 0, high: 127 };

    /// Tell if `value` is in the zone.
    pub fn contains(self, value: u8) -> bool {
        (self.low..=self.high).contains(&value)
    }
}

impl Default for Zone {
    fn default() -> Self {
        Self::FULL
    }
}

/// The parameter that a macro mapping controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MacroTarget {
    /// A parameter of a device in a chain of the rack.
    Device(DeviceId, usize),
    /// A parameter of the instrument of a chain (chain index, parameter index).
    ChainInstrument(usize, usize),
}

/// The connection of a macro to one parameter.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MacroMap {
    /// The macro, from 0 to [`MACROS`] - 1.
    pub index: usize,
    /// The parameter.
    pub target: MacroTarget,
    /// The parameter value at macro 0.
    pub min: f32,
    /// The parameter value at macro 1.
    pub max: f32,
}

impl MacroMap {
    /// Give the parameter value for the macro value `value` (0 to 1).
    pub fn value(&self, value: f32) -> f32 {
        self.min + (self.max - self.min) * value.clamp(0.0, 1.0)
    }
}

/// The instrument of a chain of an instrument rack.
///
/// The project file keeps the kind, the values, the plugin, the plugin ID and
/// the sample index. A chain sampler keeps its sample in the samples of the
/// track instrument (the rack), at the index `sample`. A Sounder Patch keeps
/// its patch and its sample slots (see [`crate::chain_patch`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChainInstrument {
    /// The kind of instrument: a built-in synth, a Sounder Patch, the sampler or
    /// a plugin. Not a rack.
    pub kind: InstrumentKind,
    /// The parameter values.
    pub params: Vec<f32>,
    /// The external plugin, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<PluginRef>,
    /// The ID of a plugin (the plugin host knows the instance by it) or of a
    /// Sounder Patch. `None` for the other built-in instruments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<DeviceId>,
    /// The index of the sample of a chain sampler in the samples of the track
    /// instrument, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample: Option<usize>,
    /// The routes and the modulators of the Mod kit (Synth v2).
    #[serde(default, skip_serializing_if = "sounder_modkit::ModPatch::is_empty")]
    pub mods: sounder_modkit::ModPatch,
    /// The user wavetables and the remap curves of the oscillators (Synth v2).
    #[serde(
        default,
        skip_serializing_if = "sounder_core::wave::WavePatch::is_empty"
    )]
    pub waves: sounder_core::wave::WavePatch,
    /// The voice route and the drawn filter responses (Synth v2).
    #[serde(
        default,
        skip_serializing_if = "sounder_core::route::RoutePatch::is_empty"
    )]
    pub route: sounder_core::route::RoutePatch,
    /// The modules and cables of a Sounder Patch, or `None` for the other kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patch: Option<Box<sounder_patch::Patch>>,
    /// The samples of a Sounder Patch: for each slot the index in the samples
    /// of the track instrument, or `None`. The list can be shorter than the
    /// number of slots.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub patch_samples: Vec<Option<usize>>,
    /// The A/B compare: the state that does not play now, or `None` before its first use.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::compare::in_file"
    )]
    pub compare: Option<crate::compare::Compare>,
}

impl ChainInstrument {
    /// Give the instrument as a model without samples, for the engine.
    pub fn model(&self) -> InstrumentModel {
        InstrumentModel {
            kind: self.kind,
            params: self.params.clone(),
            samples: Vec::new(),
            plugin: self.plugin.clone(),
            rack: None,
            pad_chains: Vec::new(),
            zones: Vec::new(),
            mods: self.mods.clone(),
            waves: self.waves.clone(),
            route: self.route.clone(),
            patch: self.patch.clone(),
            compare: None,
        }
    }

    /// The name for people.
    pub fn name(&self) -> String {
        match &self.plugin {
            Some(plugin) => plugin.name.clone(),
            None => self.kind.name().to_owned(),
        }
    }
}

/// One chain of a rack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RackChain {
    /// The chain name.
    pub name: String,
    /// The instrument of a chain of an instrument rack, or `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instrument: Option<ChainInstrument>,
    /// The devices, in signal order.
    #[serde(default)]
    pub devices: Vec<DeviceModel>,
    /// The pitches that the chain plays (instrument and MIDI racks).
    #[serde(default)]
    pub keys: Zone,
    /// The velocities that the chain plays (instrument and MIDI racks).
    #[serde(default)]
    pub velocities: Zone,
    /// The chain selector values for which the chain plays.
    #[serde(default)]
    pub selector: Zone,
    /// The volume in dB.
    #[serde(default)]
    pub volume_db: f32,
    /// The pan from -1 (left) to 1 (right).
    #[serde(default)]
    pub pan: f32,
    /// Tells if the chain is silent.
    #[serde(default)]
    pub mute: bool,
    /// Tells if the chain is soloed: then only the soloed chains play.
    #[serde(default)]
    pub solo: bool,
}

impl RackChain {
    /// Make an empty chain with full zones.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            instrument: None,
            devices: Vec::new(),
            keys: Zone::FULL,
            velocities: Zone::FULL,
            selector: Zone::FULL,
            volume_db: 0.0,
            pan: 0.0,
            mute: false,
            solo: false,
        }
    }
}

/// The chains and the macro mappings of a rack.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RackModel {
    /// The chains.
    #[serde(default)]
    pub chains: Vec<RackChain>,
    /// The macro mappings.
    #[serde(default)]
    pub maps: Vec<MacroMap>,
    /// The macro names. An empty name shows "Macro N".
    #[serde(default)]
    pub macro_names: Vec<String>,
}

impl RackModel {
    /// Give the name of macro `index` for people.
    pub fn macro_name(&self, index: usize) -> String {
        self.macro_names
            .get(index)
            .filter(|name| !name.is_empty())
            .cloned()
            .unwrap_or_else(|| format!("Macro {}", index + 1))
    }

    /// Give the parameter changes of macro `index` at the value `value`.
    pub fn macro_changes(&self, index: usize, value: f32) -> Vec<(MacroTarget, f32)> {
        self.maps
            .iter()
            .filter(|map| map.index == index)
            .map(|map| (map.target, map.value(value)))
            .collect()
    }

    /// Remove the mappings to a device. Use this when the device is removed.
    pub fn forget_device(&mut self, id: DeviceId) {
        self.maps
            .retain(|map| !matches!(map.target, MacroTarget::Device(d, _) if d == id));
        for chain in &mut self.chains {
            for device in &mut chain.devices {
                if let Some(rack) = &mut device.rack {
                    rack.forget_device(id);
                }
            }
        }
    }

    /// Remove chain `index` and the mappings to its instrument.
    pub fn remove_chain(&mut self, index: usize) -> Option<RackChain> {
        if index >= self.chains.len() {
            return None;
        }
        let chain = self.chains.remove(index);
        self.maps.retain_mut(|map| match &mut map.target {
            MacroTarget::ChainInstrument(c, _) if *c == index => false,
            MacroTarget::ChainInstrument(c, _) => {
                if *c > index {
                    *c -= 1;
                }
                true
            }
            MacroTarget::Device(..) => true,
        });
        for device in &chain.devices {
            self.forget_device(device.id);
        }
        Some(chain)
    }
}

/// Find a device in a device list or in the racks in it.
pub fn find_device(list: &[DeviceModel], id: DeviceId) -> Option<&DeviceModel> {
    list.iter().find_map(|device| {
        if device.id == id {
            return Some(device);
        }
        device
            .rack
            .as_ref()
            .and_then(|rack| rack.chains.iter().find_map(|c| find_device(&c.devices, id)))
    })
}

/// Give the side-chain inputs of the devices in `list` and in the racks in it.
pub fn sidechains(list: &[DeviceModel]) -> Vec<crate::routing::Sidechain> {
    list.iter()
        .flat_map(|device| {
            let nested = device
                .rack
                .iter()
                .flat_map(|rack| &rack.chains)
                .flat_map(|chain| sidechains(&chain.devices));
            device.sidechain.into_iter().chain(nested)
        })
        .collect()
}

/// Give the impulse files of the convolution reverbs in `list` and in the racks in it.
pub fn impulse_files(list: &[DeviceModel]) -> Vec<std::path::PathBuf> {
    list.iter()
        .flat_map(|device| {
            let nested = device
                .rack
                .iter()
                .flat_map(|rack| &rack.chains)
                .flat_map(|chain| impulse_files(&chain.devices));
            device.impulse.clone().into_iter().chain(nested)
        })
        .collect()
}

/// Remove the side-chain inputs from the track `track` in `list` and in the racks in it.
pub fn remove_sidechains(list: &mut [DeviceModel], track: crate::TrackId) {
    for device in list {
        if device.sidechain.is_some_and(|s| s.track == track) {
            device.sidechain = None;
        }
        for chain in device.rack.iter_mut().flat_map(|rack| &mut rack.chains) {
            remove_sidechains(&mut chain.devices, track);
        }
    }
}

/// Find a device in a device list or in the racks in it, for a change.
pub fn find_device_mut(list: &mut [DeviceModel], id: DeviceId) -> Option<&mut DeviceModel> {
    for device in list.iter_mut() {
        if device.id == id {
            return Some(device);
        }
        if let Some(rack) = &mut device.rack {
            for chain in &mut rack.chains {
                if let Some(found) = find_device_mut(&mut chain.devices, id) {
                    return Some(found);
                }
            }
        }
    }
    None
}

/// Find the device list that has a device, in a list or in the racks in it.
pub fn find_list_mut(list: &mut Vec<DeviceModel>, id: DeviceId) -> Option<&mut Vec<DeviceModel>> {
    if list.iter().any(|d| d.id == id) {
        return Some(list);
    }
    for device in list.iter_mut() {
        if let Some(rack) = &mut device.rack {
            for chain in &mut rack.chains {
                if let Some(found) = find_list_mut(&mut chain.devices, id) {
                    return Some(found);
                }
            }
        }
    }
    None
}

/// Give all device IDs in a list and in the racks in it.
pub fn all_device_ids(list: &[DeviceModel], ids: &mut Vec<DeviceId>) {
    for device in list {
        ids.push(device.id);
        if let Some(rack) = &device.rack {
            for chain in &rack.chains {
                all_device_ids(&chain.devices, ids);
            }
        }
    }
}

/// Call `visit` for each device in a list and in the racks in it.
pub fn visit_devices_mut(list: &mut [DeviceModel], visit: &mut impl FnMut(&mut DeviceModel)) {
    for device in list.iter_mut() {
        visit(device);
        if let Some(rack) = &mut device.rack {
            for chain in &mut rack.chains {
                visit_devices_mut(&mut chain.devices, visit);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DeviceKind;

    fn device(id: u32, rack: Option<RackModel>) -> DeviceModel {
        DeviceModel {
            old_ranges: false,
            modulation: Vec::new(),
            modulator: None,
            sidechain: None,
            id: DeviceId(id),
            kind: if rack.is_some() {
                DeviceKind::AudioRack
            } else {
                DeviceKind::Eq
            },
            params: Vec::new(),
            bypass: false,
            plugin: None,
            rack: rack.map(Box::new),
            impulse: None,
            patch: None,
        }
    }

    fn nested() -> Vec<DeviceModel> {
        let mut inner = RackChain::new("a");
        inner.devices = vec![device(3, None)];
        let rack = RackModel {
            chains: vec![inner, RackChain::new("b")],
            maps: vec![MacroMap {
                index: 0,
                target: MacroTarget::Device(DeviceId(3), 1),
                min: 0.0,
                max: 10.0,
            }],
            macro_names: Vec::new(),
        };
        vec![device(1, None), device(2, Some(rack))]
    }

    #[test]
    fn devices_in_racks_are_found() {
        let mut list = nested();
        assert_eq!(find_device(&list, DeviceId(3)).unwrap().id, DeviceId(3));
        assert!(find_device(&list, DeviceId(4)).is_none());
        find_device_mut(&mut list, DeviceId(3)).unwrap().bypass = true;
        assert!(find_device(&list, DeviceId(3)).unwrap().bypass);
        let owner = find_list_mut(&mut list, DeviceId(3)).unwrap();
        assert_eq!(owner.len(), 1);
        let mut ids = Vec::new();
        all_device_ids(&list, &mut ids);
        assert_eq!(ids, [DeviceId(1), DeviceId(2), DeviceId(3)]);
    }

    #[test]
    fn macro_maps_scale_and_follow_removals() {
        let mut list = nested();
        let rack = list[1].rack.as_mut().unwrap();
        assert_eq!(
            rack.macro_changes(0, 0.5),
            [(MacroTarget::Device(DeviceId(3), 1), 5.0)]
        );
        assert_eq!(rack.macro_name(2), "Macro 3");
        rack.remove_chain(0);
        assert!(rack.maps.is_empty());
        assert_eq!(rack.chains.len(), 1);
        assert!(Zone { low: 36, high: 48 }.contains(48));
        assert!(!Zone { low: 36, high: 48 }.contains(49));
    }
}
