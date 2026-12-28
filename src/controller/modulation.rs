//! Modulators: the targets of a modulator and the map mode.
//!
//! A modulator (LFO, envelope follower, step modulator, random modulator)
//! is a device in a chain. Its targets are parameters of the same channel:
//! the volume, the pan, a send, a parameter of a device or of the
//! instrument, or a rack macro. The render graph adds the output of the
//! modulator, times the amount, to the value of each target. The model
//! keeps the values of the knobs: modulation does not change them.
//!
//! The map mode connects a modulator to a knob: the user clicks "Map" on
//! the modulator, then a knob. The new target gets the amount
//! of [`Controller::start_amount`]. The polarity of a target is in
//! [`super::modulation_route`].

use sounder_engine::DeviceId;
use sounder_model::rack::find_device;
use sounder_model::{AutomationTarget, ChannelTarget, DeviceModel, LearnTarget};

use super::Controller;
use super::automation_groups::AutomationGroup;

/// The amount of a new target (see [`Controller::start_amount`]).
pub const MAP_AMOUNT: f32 = 0.5;

/// One modulation of a parameter, for the ring around its knob.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModulationView {
    /// The modulator.
    pub source: DeviceId,
    /// The parameter that the modulator moves.
    pub target: AutomationTarget,
    /// The amount from -1 to 1.
    pub amount: f32,
    /// The last output of the modulator from the engine with the polarity of the target, or
    /// 0 before the first report.
    pub output: f32,
    /// Tells if the output goes from -1 to 1 (both directions). Else it goes from 0 to 1.
    pub bipolar: bool,
    /// Tells if the modulator is on.
    pub on: bool,
}

/// Tell if the output of a modulator goes from -1 to 1 (else from 0 to 1).
pub fn is_bipolar(device: &DeviceModel) -> bool {
    use sounder_dsp::modulator::lfo;
    match device.kind {
        sounder_engine::DeviceKind::EnvelopeFollower => false,
        sounder_engine::DeviceKind::Lfo => {
            device.params.get(lfo::POLARITY).is_none_or(|p| *p < 0.5)
        }
        _ => true,
    }
}

impl Controller {
    /// Give the name of a device for people: the name of its kind or its plugin.
    /// From the second device with the same name on the channel, a number
    /// follows: `Filter`, `Filter 2`. The devices of the chain come first, then the
    /// devices in its rack chains. A device in a pad chain has no number.
    /// A modulator always has its own number, which stays: `LFO 1`
    /// (see [`sounder_model::ModulatorMark`]). A Sounder Patch in a rack chain
    /// has the name of its chain: `Sounder Patch (Chain 2)`.
    pub fn device_label(&self, device: DeviceId) -> String {
        let Some(model) = self.project.device(device) else {
            let patch = self.chain_instrument_label(device);
            return patch.unwrap_or_else(|| "Device".to_owned());
        };
        let name = model.name();
        let channel = self.project.device_channel(device);
        let list = channel
            .map(|c| self.numbered_devices(c))
            .unwrap_or_default();
        let position = list.iter().position(|d| d.id == device).unwrap_or(0);
        let before = list[..position].iter().filter(|d| d.name() == name).count();
        match before {
            0 => name.into_owned(),
            n => format!("{name} {}", n + 1),
        }
    }

    /// Give the modulators that can move the parameters of `channel`, in the
    /// order of the chain.
    pub fn modulators(&self, channel: ChannelTarget) -> impl Iterator<Item = DeviceId> {
        let devices = self.project.devices(channel).unwrap_or_default();
        devices
            .iter()
            .filter(|d| d.kind.is_modulator())
            .map(|d| d.id)
    }

    /// Give the channel and the target of a control that a modulator can move.
    ///
    /// # Errors
    ///
    /// Gives the reason if no modulator can move the control.
    pub fn modulation_target(
        &self,
        control: LearnTarget,
    ) -> Result<(ChannelTarget, AutomationTarget), String> {
        let (channel, target) = self
            .learn_parameter(control)
            .ok_or("A modulator moves the controls of devices and faders only. Click a knob.")?;
        self.check_modulation_target(channel, target)?;
        Ok((channel, target))
    }

    /// Add an LFO that moves the parameter of `control` with the amount of
    /// [`Self::start_amount`], in one undo step. Give the LFO.
    ///
    /// The LFO goes after the device of the parameter or after the instrument,
    /// so the knob keeps its place in the window. It also goes after the other
    /// modulators.
    ///
    /// # Errors
    ///
    /// Gives a message if no modulator can move the parameter.
    pub fn add_lfo_on(&mut self, control: LearnTarget) -> Result<DeviceId, String> {
        let (channel, target) = self.modulation_target(control)?;
        let kind = sounder_engine::DeviceKind::Lfo;
        let (kind, params, plugin) = self.device_model(&super::DeviceChoice::Builtin(kind))?;
        let devices = self.project.devices(channel).unwrap_or_default();
        // The place after the last device that must stay before the LFO.
        let after = |before: &dyn Fn(&DeviceModel) -> bool| {
            devices.iter().rposition(before).map_or(0, |last| last + 1)
        };
        let owner = match target {
            AutomationTarget::Device(id, _) => {
                after(&|d| find_device(std::slice::from_ref(d), id).is_some())
            }
            _ => 0,
        };
        let position = owner.max(after(&|d| d.kind.is_midi() || d.kind.is_modulator()));
        self.checkpoint("New LFO on a knob", None);
        let lfo = self
            .project
            .insert_device(channel, Some(position), kind, params, plugin)
            .ok_or_else(|| format!("Channel {channel} is gone. Select another track."))?;
        let amount = self.start_amount(channel, target);
        self.project.set_modulation(lfo, target, Some(amount))?;
        self.rebuild_graph();
        Ok(lfo)
    }

    /// Set the amount of a target of a modulator: add the target, change its
    /// amount, or remove it (`None`). A drag of the amount is one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the device is not a modulator at the top level of
    /// a chain, if the target is not a parameter of its channel, or if the
    /// amount is not a finite number.
    pub fn set_modulation(
        &mut self,
        device: DeviceId,
        target: AutomationTarget,
        amount: Option<f32>,
    ) -> Result<(), String> {
        let channel = self.modulator_channel(device)?;
        let before = self
            .project
            .device(device)
            .and_then(|d| d.modulation.iter().find(|m| m.target == target))
            .map(|m| m.amount);
        let exists = before.is_some();
        let label = match amount {
            Some(amount) => {
                if !amount.is_finite() {
                    return Err("The amount is not a number. Give a value from -1 to 1.".into());
                }
                if exists {
                    "Modulation amount"
                } else {
                    self.check_modulation_target(channel, target)?;
                    "Add modulation"
                }
            }
            None if exists => "Remove modulation",
            None => return Ok(()),
        };
        let merge = format!("modulation {device} {target}");
        let merge = (amount.is_some() && exists).then_some(merge.as_str());
        self.checkpoint(label, merge);
        self.project.set_modulation(device, target, amount)?;
        // The graph has no node for an amount of 0.
        let in_graph = |amount: Option<f32>| amount.is_some_and(|amount| amount != 0.0);
        if in_graph(before) && in_graph(amount) {
            self.send_modulation(device, target);
        } else {
            self.rebuild_graph();
        }
        Ok(())
    }

    /// Give the channel of a modulator at the top level of a chain.
    fn modulator_channel(&self, device: DeviceId) -> Result<ChannelTarget, String> {
        let model = self
            .project
            .device(device)
            .ok_or_else(|| format!("Device {device} is gone. Select another device."))?;
        if !model.kind.is_modulator() {
            return Err(format!(
                "{} is not a modulator. Select an LFO or another modulator.",
                model.name()
            ));
        }
        let channel = self
            .project
            .device_channel(device)
            .ok_or_else(|| format!("Device {device} is gone. Select another device."))?;
        let top = self
            .project
            .devices(channel)
            .is_some_and(|list| list.iter().any(|d| d.id == device));
        if !top {
            return Err(
                "A modulator in a rack chain does not run. Move it out of the rack.".into(),
            );
        }
        Ok(channel)
    }

    /// Check that a target is a parameter of `channel` that a modulator can move.
    fn check_modulation_target(
        &self,
        channel: ChannelTarget,
        target: AutomationTarget,
    ) -> Result<(), String> {
        if matches!(
            target,
            AutomationTarget::Mute | AutomationTarget::Crossfader
        ) {
            return Err(format!(
                "A modulator cannot move the {target}. Select a knob or a fader."
            ));
        }
        if let AutomationTarget::Device(id, _) = target
            && let Some(reason) = self.chain_instrument_block(id)
        {
            return Err(reason.to_owned());
        }
        if let Some(reason) = self.modulation_block(target) {
            return Err(reason.to_owned());
        }
        if matches!(channel, ChannelTarget::Return(_) | ChannelTarget::Master)
            && matches!(
                target,
                AutomationTarget::Send(_) | AutomationTarget::Instrument(_)
            )
        {
            return Err(format!("The {channel} has no {target}."));
        }
        if self.target_info(channel, target).is_none() {
            let in_channel = matches!(target, AutomationTarget::Device(id, _)
                if self.project.device_channel(id) == Some(channel));
            return Err(if in_channel {
                "The device is in the chain of a drum pad: the modulators of the track do not \
                 reach it."
                    .to_owned()
            } else {
                format!(
                    "{target} is not a parameter of the {channel}. Select a knob of the channel."
                )
            });
        }
        Ok(())
    }

    /// Give the parameters that a modulator can move and that it does not move
    /// yet, in the groups of [`Self::automation_groups`].
    pub fn modulation_groups(&self, device: DeviceId) -> Vec<AutomationGroup> {
        let Ok(channel) = self.modulator_channel(device) else {
            return Vec::new();
        };
        let model = self.project.device(device);
        let used = model.map_or(&[][..], |d| &d.modulation);
        let mut groups = self.automation_groups(channel);
        for group in &mut groups {
            group.params.retain(|param| {
                used.iter().all(|m| m.target != param.target)
                    && self.check_modulation_target(channel, param.target).is_ok()
            });
        }
        groups.retain(|group| !group.params.is_empty());
        groups
    }

    /// Give the name of a target of a modulator for people, for example
    /// `Filter 2: Cutoff`, or `None` if the channel does not have it (for
    /// example a removed device).
    pub fn modulation_target_name(
        &self,
        device: DeviceId,
        target: AutomationTarget,
    ) -> Option<String> {
        let channel = self.project.device_channel(device)?;
        Some(self.target_info(channel, target)?.name())
    }

    /// Give the last output of a modulator from the engine, or `None`
    /// before the first report.
    pub fn modulator_output(&self, device: DeviceId) -> Option<f32> {
        self.device_status(device)
            .map(|status| status.display)
            .filter(|value| value.is_finite())
    }

    /// Give the modulations of the parameter of a control (its MIDI learn
    /// target), in the order of the devices.
    pub fn modulations_on(&self, control: LearnTarget) -> Vec<ModulationView> {
        let Some((channel, target)) = self.learn_parameter(control) else {
            return Vec::new();
        };
        let Some(devices) = self.project.devices(channel) else {
            return Vec::new();
        };
        devices
            .iter()
            .filter(|d| d.kind.is_modulator())
            .flat_map(|d| {
                let routes = d.modulation.iter().filter(|m| m.target == target);
                routes.map(|m| self.modulation_view(d, m))
            })
            .collect()
    }

    /// Give the channel and the target of the parameter of a control, or
    /// `None` for a control that is not a parameter (a launch button).
    pub fn learn_parameter(
        &self,
        control: LearnTarget,
    ) -> Option<(ChannelTarget, AutomationTarget)> {
        match control {
            LearnTarget::Volume(channel) => Some((channel, AutomationTarget::Volume)),
            LearnTarget::Pan(channel) => Some((channel, AutomationTarget::Pan)),
            LearnTarget::Mute(channel) => Some((channel, AutomationTarget::Mute)),
            LearnTarget::Crossfader => Some((ChannelTarget::Master, AutomationTarget::Crossfader)),
            LearnTarget::Send(track, ret) => {
                Some((ChannelTarget::Track(track), AutomationTarget::Send(ret)))
            }
            LearnTarget::Instrument(track, index) => Some((
                ChannelTarget::Track(track),
                AutomationTarget::Instrument(index),
            )),
            LearnTarget::Device(id, index) => Some((
                self.project.device_channel(id)?,
                AutomationTarget::Device(id, index),
            )),
            _ => None,
        }
    }

    /// The modulator that waits in the map mode for a click on a knob, or `None`.
    pub fn modulation_mapping(&self) -> Option<DeviceId> {
        self.modulation_map
    }

    /// Give the modulator in the map mode and the target that a click on
    /// `control` makes, or `None` if the modulator cannot move the control.
    pub fn mapping_target(&self, control: LearnTarget) -> Option<(DeviceId, AutomationTarget)> {
        let device = self.modulation_map?;
        let (channel, target) = self.modulation_target(control).ok()?;
        (self.project.device_channel(device) == Some(channel)).then_some((device, target))
    }

    /// Start the map mode for a modulator, or end it (`None`).
    pub fn set_modulation_mapping(&mut self, device: Option<DeviceId>) {
        self.modulation_map = device.filter(|id| self.modulator_channel(*id).is_ok());
    }

    /// Make the parameter of a control a target of the modulator that waits
    /// in the map mode, with the amount of [`Self::start_amount`]. The map mode ends.
    ///
    /// # Errors
    ///
    /// Gives a message if no modulator waits, or the control is not a
    /// parameter of the channel of the modulator.
    pub fn map_modulation(&mut self, control: LearnTarget) -> Result<String, String> {
        let device = self
            .modulation_map
            .take()
            .ok_or("No modulator waits for a knob. Click Map on a modulator first.")?;
        let (channel, target) = self.modulation_target(control)?;
        if self.project.device_channel(device) != Some(channel) {
            return Err(
                "A modulator moves only knobs of its own track. Click another knob.".into(),
            );
        }
        if self
            .project
            .device(device)
            .is_some_and(|d| d.modulation.iter().any(|m| m.target == target))
        {
            return Err(
                "The modulator moves this parameter already. Click the ring of its knob.".into(),
            );
        }
        let amount = self.start_amount(channel, target);
        self.set_modulation(device, target, Some(amount))?;
        let name = self
            .modulation_target_name(device, target)
            .unwrap_or_else(|| "the parameter".to_owned());
        Ok(format!("The modulator moves {name}."))
    }
}

#[cfg(test)]
mod tests;
