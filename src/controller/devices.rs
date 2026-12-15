//! Effect devices: add, remove, move, bypass and parameter changes.
//!
//! A change of the chain (add, remove, move) or of a latency (compressor
//! lookahead) makes a new render graph. Other parameter changes and the
//! bypass go through the command queue.

use sounder_dsp::param::defaults;
use sounder_engine::{
    ChannelTarget, Command, DeviceId, DeviceKind, device_params, model_params,
    param_changes_latency,
};

use sounder_model::AutomationTarget;

use super::Controller;

impl Controller {
    /// Add a device with default values at the end of the chain of a channel. Give its ID.
    ///
    /// # Errors
    ///
    /// Gives a message if the channel does not exist.
    pub fn add_device(
        &mut self,
        target: ChannelTarget,
        kind: DeviceKind,
    ) -> Result<DeviceId, String> {
        if !self.project.has_channel(target) {
            return Err(format!("No channel {target}."));
        }
        self.checkpoint("Add device", None);
        let params = defaults(device_params(kind));
        let id = self
            .project
            .add_device(target, kind, params)
            .ok_or_else(|| format!("No channel {target}."))?;
        self.rebuild_graph();
        Ok(id)
    }

    /// Remove a device.
    ///
    /// # Errors
    ///
    /// Gives a message if the device does not exist.
    pub fn remove_device(&mut self, id: DeviceId) -> Result<(), String> {
        self.project
            .device(id)
            .ok_or_else(|| format!("No device {id}."))?;
        self.checkpoint("Remove device", None);
        self.project
            .remove_device(id)
            .ok_or_else(|| format!("No device {id}."))?;
        self.learn
            .map
            .retain(|(_, target)| target.device() != Some(id));
        self.rebuild_graph();
        Ok(())
    }

    /// Move a device to `position` (from 0) in its chain.
    ///
    /// # Errors
    ///
    /// Gives a message if the device does not exist.
    pub fn move_device(&mut self, id: DeviceId, position: usize) -> Result<(), String> {
        if self.project.device(id).is_some() {
            self.checkpoint("Move device", None);
        }
        if !self.project.move_device(id, position) {
            return Err(format!("No device {id}."));
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Turn the bypass of a device on or off.
    ///
    /// # Errors
    ///
    /// Gives a message if the device does not exist.
    pub fn set_device_bypass(&mut self, id: DeviceId, bypass: bool) -> Result<(), String> {
        self.project
            .device(id)
            .ok_or_else(|| format!("No device {id}."))?;
        self.checkpoint("Bypass", None);
        let device = self
            .project
            .device_mut(id)
            .ok_or_else(|| format!("No device {id}."))?;
        device.bypass = bypass;
        self.send(Command::SetDeviceBypass(id, bypass));
        Ok(())
    }

    /// Change a device parameter. The value is clamped to the range of the parameter.
    /// Give the new value.
    ///
    /// # Errors
    ///
    /// Gives a message if the device or the parameter does not exist.
    pub fn set_device_param(
        &mut self,
        id: DeviceId,
        index: usize,
        value: f32,
    ) -> Result<f32, String> {
        self.project
            .device(id)
            .ok_or_else(|| format!("No device {id}."))?;
        self.checkpoint("Device parameter", Some(&format!("device {id} {index}")));
        let device = self
            .project
            .device_mut(id)
            .ok_or_else(|| format!("No device {id}."))?;
        let kind = device.kind;
        let info = model_params(device)
            .get(index)
            .ok_or_else(|| format!("The {} has no parameter {}.", device.name(), index + 1))?;
        let value = info.clamp(value);
        if let Some(stored) = device.params.get_mut(index) {
            *stored = value;
        }
        if param_changes_latency(kind, index) {
            // A new latency needs a new delay compensation: a new render graph.
            self.rebuild_graph();
        } else {
            self.send(Command::SetDeviceParam(id, index, value));
        }
        if let Some(track) = self.track_of_device(id) {
            self.touch_parameter(track, AutomationTarget::Device(id, index), value);
        }
        Ok(value)
    }
}
