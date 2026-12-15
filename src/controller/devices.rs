//! Effect devices: add, insert, replace, remove, move, bypass and parameter changes.
//!
//! A change of the chain (add, remove, move) or of a latency (compressor
//! lookahead) makes a new render graph. Other parameter changes and the
//! bypass go through the command queue.

use sounder_dsp::param::defaults;
use sounder_engine::{
    ChannelTarget, Command, DeviceId, DeviceKind, device_params, model_params,
    param_changes_latency,
};

use sounder_model::{AutomationTarget, PluginRef};

use super::Controller;

/// An effect device: a built-in effect or a CLAP plugin effect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceChoice {
    /// A built-in effect with default values.
    Builtin(DeviceKind),
    /// A CLAP effect (plugin ID).
    Plugin(String),
}

impl Controller {
    /// Insert a device with default values at `position` (from 0) in the chain
    /// of a channel. `None` adds it at the end. Give its ID.
    ///
    /// # Errors
    ///
    /// Gives a message if the channel does not exist or a plugin does not load.
    pub fn insert_device(
        &mut self,
        target: ChannelTarget,
        position: Option<usize>,
        choice: &DeviceChoice,
    ) -> Result<DeviceId, String> {
        if !self.project.has_channel(target) {
            return Err(format!("No channel {target}."));
        }
        let (kind, params, plugin) = self.device_model(choice)?;
        self.check_midi_effect(target, kind)?;
        self.checkpoint("Add device", None);
        let id = self
            .project
            .insert_device(target, position, kind, params, plugin)
            .ok_or_else(|| format!("No channel {target}."))?;
        self.rebuild_graph();
        Ok(id)
    }

    /// Put a new device with default values in the place of a device. Give the new ID.
    ///
    /// The automation and the MIDI learn connections of the old device are removed.
    ///
    /// # Errors
    ///
    /// Gives a message if the device does not exist or a plugin does not load.
    pub fn replace_device(
        &mut self,
        id: DeviceId,
        choice: &DeviceChoice,
    ) -> Result<DeviceId, String> {
        let (target, position) = self
            .project
            .device_location(id)
            .ok_or_else(|| format!("No device {id}."))?;
        let (kind, params, plugin) = self.device_model(choice)?;
        self.check_midi_effect(target, kind)?;
        // Undo gives back the old plugin with its current state.
        self.store_plugin_states();
        self.checkpoint("Replace device", None);
        self.project.remove_device(id);
        self.forget_device_learn(id);
        let new = self
            .project
            .insert_device(target, Some(position), kind, params, plugin)
            .ok_or_else(|| format!("No channel {target}."))?;
        self.rebuild_graph();
        Ok(new)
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
        self.store_plugin_states();
        self.checkpoint("Remove device", None);
        self.project
            .remove_device(id)
            .ok_or_else(|| format!("No device {id}."))?;
        self.forget_device_learn(id);
        self.rebuild_graph();
        Ok(())
    }

    /// Give an error for a MIDI effect on a channel that is not a MIDI track.
    fn check_midi_effect(&self, target: ChannelTarget, kind: DeviceKind) -> Result<(), String> {
        let midi_track = match target {
            ChannelTarget::Track(id) => self.project.track(id).is_some_and(|t| t.is_midi()),
            _ => false,
        };
        if kind.is_midi() && !midi_track {
            return Err(format!(
                "{} is a MIDI effect: only a MIDI track can have it.",
                kind.name()
            ));
        }
        Ok(())
    }

    fn forget_device_learn(&mut self, id: DeviceId) {
        self.learn
            .map
            .retain(|(_, target)| target.device() != Some(id));
    }

    /// Give the kind, the default values and the plugin reference of a new device.
    fn device_model(
        &mut self,
        choice: &DeviceChoice,
    ) -> Result<(DeviceKind, Vec<f32>, Option<PluginRef>), String> {
        match choice {
            DeviceChoice::Builtin(kind) => Ok((*kind, defaults(device_params(*kind)), None)),
            DeviceChoice::Plugin(id) => {
                let (plugin, values) = self.plugins.describe(id).map_err(|e| e.to_string())?;
                Ok((DeviceKind::Plugin, values, Some(plugin)))
            }
        }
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

#[cfg(test)]
mod tests {
    use sounder_engine::TrackId;
    use sounder_model::AutomationOwner;

    use super::*;
    use crate::controller::{NewTrack, offline_controller};

    #[test]
    fn insert_and_replace_keep_positions_and_undo() {
        let mut controller = offline_controller();
        let track = controller.add_track(NewTrack::Audio, None).unwrap();
        let target = ChannelTarget::Track(track);
        let builtin = |kind| DeviceChoice::Builtin(kind);
        let eq = controller
            .insert_device(target, None, &builtin(DeviceKind::Eq))
            .unwrap();
        let delay = controller
            .insert_device(target, Some(0), &builtin(DeviceKind::Delay))
            .unwrap();
        controller
            .add_automation_lane(
                AutomationOwner::Track(track),
                AutomationTarget::Device(eq, 0),
            )
            .unwrap();
        let reverb = controller
            .replace_device(eq, &builtin(DeviceKind::Reverb))
            .unwrap();
        let chain: Vec<_> = controller
            .project()
            .devices(target)
            .unwrap()
            .iter()
            .map(|d| (d.id, d.kind))
            .collect();
        assert_eq!(
            chain,
            [(delay, DeviceKind::Delay), (reverb, DeviceKind::Reverb)]
        );
        assert!(
            controller
                .project()
                .track(track)
                .unwrap()
                .automation
                .is_empty()
        );

        assert_eq!(controller.undo().unwrap(), "Replace device");
        assert_eq!(
            controller.project().device(eq).unwrap().kind,
            DeviceKind::Eq
        );
        assert!(
            controller
                .replace_device(reverb, &builtin(DeviceKind::Eq))
                .is_err()
        );
        assert!(
            controller
                .insert_device(
                    ChannelTarget::Track(TrackId(99)),
                    None,
                    &builtin(DeviceKind::Eq)
                )
                .is_err()
        );
    }

    #[test]
    fn midi_effects_need_a_midi_track() {
        let mut controller = offline_controller();
        let audio = controller.add_track(NewTrack::Audio, None).unwrap();
        let midi = controller.add_track(NewTrack::Midi(None), None).unwrap();
        let eq = controller
            .insert_device(
                ChannelTarget::Track(audio),
                None,
                &DeviceChoice::Builtin(DeviceKind::Eq),
            )
            .unwrap();
        let undo = controller.undo_label().map(str::to_owned);
        let arp = DeviceChoice::Builtin(DeviceKind::Arpeggiator);
        assert!(
            controller
                .insert_device(ChannelTarget::Track(audio), None, &arp)
                .is_err()
        );
        assert!(
            controller
                .insert_device(ChannelTarget::Master, None, &arp)
                .is_err()
        );
        assert!(controller.replace_device(eq, &arp).is_err());
        assert!(
            controller.project().device(eq).is_some(),
            "a failed replace keeps the device"
        );
        assert_eq!(
            controller.undo_label().map(str::to_owned),
            undo,
            "no new undo step"
        );
        let target = ChannelTarget::Track(midi);
        let filter = controller
            .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::Filter))
            .unwrap();
        let chord = controller
            .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::Chord))
            .unwrap();
        let order: Vec<_> = controller
            .project()
            .devices(target)
            .unwrap()
            .iter()
            .map(|d| d.id)
            .collect();
        assert_eq!(order, [chord, filter], "the MIDI effect goes first");
    }
}
