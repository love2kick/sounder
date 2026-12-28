//! The modulators: their marks and their targets.

use crate::automation::AutomationTarget;
use crate::device::{DeviceId, DeviceKind, DeviceModel, ModulationTarget, ModulatorMark};
use crate::midi::InstrumentModel;
use crate::rack::visit_devices_mut;

use super::Project;
use super::ids::ChannelTarget;

impl Project {
    /// Set the amount of a target of a modulator: add the target, change its
    /// amount, or remove it (`None`). The amount is clamped to
    /// [`ModulationTarget::RANGE`].
    ///
    /// The caller checks that the target is a parameter of the channel of
    /// the modulator: the render graph leaves out other targets.
    ///
    /// # Errors
    ///
    /// The device does not exist or is not a modulator.
    pub fn set_modulation(
        &mut self,
        device: DeviceId,
        target: AutomationTarget,
        amount: Option<f32>,
    ) -> Result<(), String> {
        let model = self
            .device_mut(device)
            .ok_or_else(|| format!("Device {device} is gone. Select another device."))?;
        if !model.kind.is_modulator() {
            return Err(format!(
                "{} is not a modulator. Select an LFO or another modulator.",
                model.name()
            ));
        }
        match amount {
            Some(amount) => {
                let route = ModulationTarget::new(target, amount);
                match model.modulation.iter_mut().find(|m| m.target == target) {
                    Some(old) => old.amount = route.amount,
                    None => model.modulation.push(route),
                }
            }
            None => model.modulation.retain(|m| m.target != target),
        }
        Ok(())
    }

    /// Set the polarity of a target of a modulator (see [`ModulationTarget::bipolar`]).
    /// Give `false` if the device does not have the target.
    pub fn set_modulation_polarity(
        &mut self,
        device: DeviceId,
        target: AutomationTarget,
        bipolar: Option<bool>,
    ) -> bool {
        let targets = self.device_mut(device).map(|d| &mut d.modulation);
        let route = targets.and_then(|list| list.iter_mut().find(|m| m.target == target));
        route.map(|route| route.bipolar = bipolar).is_some()
    }

    /// Give the modulators of a channel their marks (see [`mark_modulators`]).
    pub(super) fn mark_modulators(&mut self, target: ChannelTarget) {
        match target {
            ChannelTarget::Track(id) => {
                if let Some(track) = self.track_mut(id) {
                    mark_modulators(&mut track.devices, track.instrument.as_mut());
                }
            }
            _ => {
                if let Some(devices) = self.devices_mut(target) {
                    mark_modulators(devices, None);
                }
            }
        }
    }
}

/// Give each modulator of a channel its [`ModulatorMark`]: `devices` is the
/// chain and `instrument` the instrument of the channel.
///
/// A mark stays. A modulator without a mark, or a newer one (a higher ID) with
/// the number or the color of another one (a copy), gets the lowest free one.
/// The order without marks is: the chain, the chains of the instrument, the
/// chains in racks.
pub(super) fn mark_modulators(
    devices: &mut [DeviceModel],
    mut instrument: Option<&mut InstrumentModel>,
) {
    let mut found: Vec<(DeviceId, DeviceKind, Option<ModulatorMark>)> = Vec::new();
    let mut add = |device: &mut DeviceModel| {
        if device.kind.is_modulator() {
            found.push((device.id, device.kind, device.modulator));
        }
    };
    devices.iter_mut().for_each(&mut add);
    for list in instrument.iter_mut().flat_map(|i| i.device_lists_mut()) {
        visit_devices_mut(list, &mut add);
    }
    for rack in devices.iter_mut().filter_map(|d| d.rack.as_mut()) {
        for chain in &mut rack.chains {
            visit_devices_mut(&mut chain.devices, &mut add);
        }
    }
    if found.is_empty() {
        return;
    }

    // The older marks first, then the modulators without a mark (a stable sort).
    found.sort_by_key(|&(id, _, mark)| (mark.is_none(), mark.map(|_| id)));
    let mut taken: Vec<(DeviceId, DeviceKind, ModulatorMark)> = Vec::new();
    for (id, kind, mark) in found {
        let number = |n: &u32| *n > 0 && !taken.iter().any(|t| t.1 == kind && t.2.number == *n);
        let color = |n: &u32| !taken.iter().any(|t| t.2.color == *n);
        let free = ModulatorMark {
            number: mark
                .map(|m| m.number)
                .into_iter()
                .chain(1..)
                .find(number)
                .unwrap_or(1),
            color: mark
                .map(|m| m.color)
                .into_iter()
                .chain(0..)
                .find(color)
                .unwrap_or(0),
        };
        taken.push((id, kind, free));
    }

    let mut set = |device: &mut DeviceModel| {
        device.modulator = taken
            .iter()
            .find(|(id, ..)| *id == device.id)
            .map(|(_, _, mark)| *mark);
    };
    visit_devices_mut(devices, &mut set);
    for list in instrument.iter_mut().flat_map(|i| i.device_lists_mut()) {
        visit_devices_mut(list, &mut set);
    }
}
