//! One target of a modulator: its polarity, its start amount, its live value, and the
//! reasons why a control takes no modulator.
//!
//! The on switch of a modulator is the bypass of its device
//! ([`Controller::set_device_bypass`]): the audio goes through a modulator anyway, so
//! the bypass has no other meaning for it.

use sounder_engine::{Command, DeviceId, DeviceKind, param_changes_latency};
use sounder_model::{AutomationTarget, ChannelTarget, DeviceModel, ModulationTarget};

use super::modulation::{MAP_AMOUNT, ModulationView, is_bipolar};
use super::{Controller, ValueScale};

impl Controller {
    /// Give what a knob shows of the target `route` of the modulator `device`.
    pub fn modulation_view(
        &self,
        device: &DeviceModel,
        route: &ModulationTarget,
    ) -> ModulationView {
        let native = is_bipolar(device);
        let output = self.modulator_output(device.id);
        ModulationView {
            source: device.id,
            target: route.target,
            amount: route.amount,
            output: output.map_or(0.0, |output| route.shaped(output, native)),
            bipolar: route.bipolar.unwrap_or(native),
            on: !device.bypass,
        }
    }

    /// Set the polarity of a target of a modulator: `bipolar` moves the parameter to
    /// both sides of its value, else to one side. The polarity that the modulator has
    /// by itself is the neutral state: the target then follows the modulator. This is one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the modulator does not have the target.
    pub fn set_modulation_polarity(
        &mut self,
        device: DeviceId,
        target: AutomationTarget,
        bipolar: bool,
    ) -> Result<(), String> {
        let model = self.project.device(device);
        let found =
            model.and_then(|d| Some((d, d.modulation.iter().find(|m| m.target == target)?)));
        let (model, route) = found
            .ok_or_else(|| format!("{device} does not move {target}. Set an amount first."))?;
        let native = is_bipolar(model);
        if route.bipolar.unwrap_or(native) == bipolar {
            return Ok(());
        }
        let bipolar = (bipolar != native).then_some(bipolar);
        self.checkpoint("Modulation directions", None);
        self.project
            .set_modulation_polarity(device, target, bipolar);
        self.send_modulation(device, target);
        Ok(())
    }

    /// Send the amount and the polarity of a target to the engine, without a new graph.
    pub(super) fn send_modulation(&mut self, device: DeviceId, target: AutomationTarget) {
        let model = self.project.device(device);
        let route = model.and_then(|d| d.modulation.iter().find(|m| m.target == target));
        if let Some(route) = route.copied() {
            self.send(Command::SetModulation(device, route));
        }
    }

    /// Give the amount of a new target. A switch with two steps gets the full
    /// amount: half of it would reach the other step only at the peak of the output.
    pub fn start_amount(&self, channel: ChannelTarget, target: AutomationTarget) -> f32 {
        match self.target_info(channel, target).map(|info| info.scale) {
            Some(ValueScale::Param(info)) if info.steps.len() == 2 => 1.0,
            _ => MAP_AMOUNT,
        }
    }

    /// Give the reason why the engine cannot move `target` with a modulator, or
    /// `None` for a parameter that it can move.
    pub(super) fn modulation_block(&self, target: AutomationTarget) -> Option<&'static str> {
        let AutomationTarget::Device(id, index) = target else {
            return None;
        };
        let kind = self.project.device(id)?.kind;
        if kind.is_midi() {
            Some(
                "This device works on the notes before the instrument: the modulators of the \
                 track do not reach it.",
            )
        } else if !param_changes_latency(kind, index) {
            None
        } else if kind == DeviceKind::Convolution {
            Some(
                "This control makes a new impulse in the background: that is too slow for a \
                 modulator.",
            )
        } else {
            Some(
                "This control changes the latency of the device: it cannot move while the song \
                 plays.",
            )
        }
    }
}

#[cfg(test)]
mod tests;
