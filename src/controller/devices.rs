//! Effect devices: add, insert, replace, remove, move, copy, bypass,
//! favorite parameters and parameter changes.
//!
//! A change of the chain (add, remove, move) or of a latency (compressor
//! lookahead) makes a new render graph. Other parameter changes and the
//! bypass go through the command queue.

use sounder_dsp::ParamInfo;
use sounder_dsp::param::defaults;
use sounder_engine::{
    ChannelTarget, Command, DeviceId, DeviceKind, device_params, model_params,
    param_changes_latency,
};

use sounder_model::{AutomationTarget, ChainRef, DeviceModel, PluginRef};
use sounder_plugin::Owner;

use super::Controller;

/// The most favorite parameters of one plugin.
pub const MAX_FAVORITES: usize = 8;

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
            return Err(format!("Channel {target} is gone. Select another track."));
        }
        let (kind, params, plugin) = self.device_model(choice)?;
        self.check_midi_effect(target, kind)?;
        self.checkpoint("Add device", None);
        let id = self
            .project
            .insert_device(target, position, kind, params, plugin)
            .ok_or_else(|| format!("Channel {target} is gone. Select another track."))?;
        self.rebuild_graph();
        Ok(id)
    }

    /// Put a new device in the place of a device. Give the new ID.
    ///
    /// A device of the same kind (the same plugin) keeps the values and the
    /// plugin state. Another kind starts with default values. The automation and the MIDI learn connections of the old device are removed.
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
            .ok_or_else(|| format!("Device {id} is gone. Select another device."))?;
        let (kind, mut params, mut plugin) = self.device_model(choice)?;
        self.check_midi_effect(target, kind)?;
        // Undo gives back the old plugin with its current state.
        self.store_plugin_states();
        if let Some(old) = self.project.device(id)
            && same_device(old.kind, old.plugin.as_ref(), kind, plugin.as_ref())
        {
            // The same kind keeps the values (and the plugin state).
            params.clone_from(&old.params);
            plugin.clone_from(&old.plugin);
        }
        self.checkpoint("Replace device", None);
        self.project.remove_device(id);
        self.forget_device_learn(id);
        let new = self
            .project
            .insert_device(target, Some(position), kind, params, plugin)
            .ok_or_else(|| format!("Channel {target} is gone. Select another track."))?;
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
            .ok_or_else(|| format!("Device {id} is gone. Select another device."))?;
        self.store_plugin_states();
        self.checkpoint("Remove device", None);
        self.project
            .remove_device(id)
            .ok_or_else(|| format!("Device {id} is gone. Select another device."))?;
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

    pub(super) fn forget_device_learn(&mut self, id: DeviceId) {
        self.learn
            .map
            .retain(|(_, target)| target.device() != Some(id));
    }

    /// Give the kind, the default values and the plugin reference of a new device.
    pub(super) fn device_model(
        &mut self,
        choice: &DeviceChoice,
    ) -> Result<(DeviceKind, Vec<f32>, Option<PluginRef>), String> {
        match choice {
            DeviceChoice::Builtin(DeviceKind::Eq) => {
                let values = sounder_dsp::effects::eq::start_values(self.eq_start_points());
                Ok((DeviceKind::Eq, values, None))
            }
            DeviceChoice::Builtin(DeviceKind::Reverb) => {
                // The defaults are the ones of an older reverb.
                let values = sounder_dsp::effects::reverb::start_values();
                Ok((DeviceKind::Reverb, values, None))
            }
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
            return Err(format!("Device {id} is gone. Select another device."));
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Put a copy of a device directly after it. Give the ID of the copy.
    ///
    /// # Errors
    ///
    /// Gives a message if the device does not exist.
    pub fn duplicate_device(&mut self, id: DeviceId) -> Result<DeviceId, String> {
        let (chain, position) = self
            .project
            .device_place(id)
            .ok_or_else(|| format!("Device {id} is gone. Select another device."))?;
        let copy = self.device_copy(id)?;
        self.checkpoint("Duplicate device", None);
        let new = self
            .project
            .insert_device_model(chain, Some(position + 1), copy)
            .ok_or_else(|| format!("Device {id} is gone. Select another device."))?;
        self.rebuild_graph();
        Ok(new)
    }

    /// Copy a device with its values and its plugin state for [`Controller::paste_device`].
    ///
    /// # Errors
    ///
    /// Gives a message if the device does not exist.
    pub fn copy_device(&mut self, id: DeviceId) -> Result<(), String> {
        self.device_clipboard = Some(self.device_copy(id)?);
        Ok(())
    }

    /// Tell if a copied device waits for a paste.
    pub fn has_copied_device(&self) -> bool {
        self.device_clipboard.is_some()
    }

    /// Insert the copied device at `position` (from 0) in the chain of a
    /// channel. `None` adds it at the end. Give the ID of the new device.
    ///
    /// # Errors
    ///
    /// Gives a message if no device is copied, the channel does not exist, or
    /// the copy is a MIDI effect and the channel is not a MIDI track.
    pub fn paste_device(
        &mut self,
        target: ChannelTarget,
        position: Option<usize>,
    ) -> Result<DeviceId, String> {
        let copy = self
            .device_clipboard
            .clone()
            .ok_or("No device is copied. Copy a device first.")?;
        if !self.project.has_channel(target) {
            return Err(format!("Channel {target} is gone. Select another track."));
        }
        self.check_midi_effect(target, copy.kind)?;
        self.checkpoint("Paste device", None);
        let new = self.insert_copy(target, position, copy)?;
        self.rebuild_graph();
        Ok(new)
    }

    /// Move a device, or a copy of it (`copy`), to `position` (from 0) in the
    /// chain of a channel. `None` puts it at the end. Give the ID of the device
    /// at the new place.
    ///
    /// `position` is the index in the chain before the move: a device that
    /// moves to the right in its own chain goes before the device that had the
    /// index `position`. A move in the same chain keeps the device ID and its
    /// automation. A move to another channel makes a new device with the
    /// values and the plugin state: the automation and the MIDI learn
    /// connections of the old device are removed.
    ///
    /// # Errors
    ///
    /// Gives a message if the device or the channel does not exist, or a MIDI
    /// effect goes to a channel that is not a MIDI track.
    pub fn move_device_to(
        &mut self,
        id: DeviceId,
        target: ChannelTarget,
        position: Option<usize>,
        copy: bool,
    ) -> Result<DeviceId, String> {
        let (source, index) = self
            .project
            .device_location(id)
            .ok_or_else(|| format!("Device {id} is gone. Select another device."))?;
        if !self.project.has_channel(target) {
            return Err(format!("Channel {target} is gone. Select another track."));
        }
        if source == target && !copy {
            let len = self.project.devices(target).map_or(0, <[_]>::len);
            let position = position.unwrap_or(len);
            let position = if position > index {
                position - 1
            } else {
                position
            };
            if position != index {
                self.move_device(id, position)?;
            }
            return Ok(id);
        }
        let model = self.device_copy(id)?;
        self.check_midi_effect(target, model.kind)?;
        self.checkpoint(if copy { "Copy device" } else { "Move device" }, None);
        let new = self.insert_copy(target, position, model)?;
        if !copy {
            self.project.remove_device(id);
            self.forget_device_learn(id);
        }
        self.rebuild_graph();
        Ok(new)
    }

    /// Move a device, or a copy of it (`copy`), to a position in any chain:
    /// a channel, a rack chain or a pad chain (`None`: the end). The device
    /// can come from any chain too, so a device goes into a rack and out of
    /// it. The position is the index before the move. Give the ID of the
    /// device at the new place.
    ///
    /// # Errors
    ///
    /// Gives a message if the device or the chain does not exist, the chain
    /// does not take the device, or the chain is inside the device.
    pub fn move_device_to_chain(
        &mut self,
        id: DeviceId,
        chain: ChainRef,
        position: Option<usize>,
        copy: bool,
    ) -> Result<DeviceId, String> {
        let (source, index) = self
            .project
            .device_place(id)
            .ok_or_else(|| format!("Device {id} is gone. Select another device."))?;
        if let (ChainRef::Channel(_), ChainRef::Channel(to)) = (source, chain) {
            return self.move_device_to(id, to, position, copy);
        }
        let model = self
            .project
            .device(id)
            .cloned()
            .ok_or_else(|| format!("Device {id} is gone. Select another device."))?;
        if let ChainRef::Rack(rack, _) = chain {
            let mut inside = Vec::new();
            sounder_model::rack::all_device_ids(std::slice::from_ref(&model), &mut inside);
            if inside.contains(&rack) {
                return Err("A rack cannot go into its own chain.".into());
            }
        }
        if !self.project.chain_takes(chain, model.kind) {
            return Err(format!("The chain cannot take a {}.", model.kind.name()));
        }
        let position = match position {
            Some(p) if source == chain && !copy && p > index => Some(p - 1),
            other => other,
        };
        if source == chain && !copy && position.unwrap_or(usize::MAX) == index {
            return Ok(id);
        }
        let model = self.device_copy(id)?;
        self.checkpoint(if copy { "Copy device" } else { "Move device" }, None);
        if !copy {
            self.project.remove_device(id);
            self.forget_device_learn(id);
        }
        let new = self
            .project
            .insert_device_model(chain, position, model)
            .ok_or("The chain does not exist.")?;
        if let ChainRef::Pad(track, pad) = chain {
            self.pad_to_chain(track, pad);
        }
        self.rebuild_graph();
        Ok(new)
    }

    /// Give a copy of a device model with the current plugin state.
    fn device_copy(&mut self, id: DeviceId) -> Result<DeviceModel, String> {
        self.store_plugin_states();
        self.project
            .device(id)
            .cloned()
            .ok_or_else(|| format!("Device {id} is gone. Select another device."))
    }

    /// Insert a copy of a device model with a new ID (also new IDs for the
    /// devices in its racks). Give the new ID.
    fn insert_copy(
        &mut self,
        target: ChannelTarget,
        position: Option<usize>,
        model: DeviceModel,
    ) -> Result<DeviceId, String> {
        self.project
            .insert_device_model(ChainRef::Channel(target), position, model)
            .ok_or_else(|| format!("Channel {target} is gone. Select another track."))
    }

    /// Add parameter `index` of a plugin to its favorites, or remove it.
    /// Give `true` if the parameter is a favorite now.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner has no plugin, the parameter does not
    /// exist, or the plugin has [`MAX_FAVORITES`] favorites already.
    pub fn toggle_favorite(&mut self, owner: Owner, index: usize) -> Result<bool, String> {
        let plugin = self.plugin_ref(owner).ok_or("The device has no plugin.")?;
        let param = plugin
            .params
            .get(index)
            .map(|p| p.id)
            .ok_or_else(|| format!("The plugin has no parameter {}.", index + 1))?;
        let favorite = plugin.favorites.contains(&param);
        if !favorite && plugin.favorite_indices().len() >= MAX_FAVORITES {
            return Err(format!(
                "A device has at most {MAX_FAVORITES} favorite parameters."
            ));
        }
        self.checkpoint("Favorite parameter", None);
        let plugin = self
            .plugin_ref_mut(owner)
            .ok_or("The device has no plugin.")?;
        if favorite {
            plugin.favorites.retain(|id| *id != param);
        } else {
            plugin.favorites.push(param);
        }
        Ok(!favorite)
    }

    /// The plugin reference of a plugin device or a plugin instrument.
    pub fn plugin_ref(&self, owner: Owner) -> Option<&PluginRef> {
        match owner {
            Owner::Device(id) => self.project.device(id)?.plugin.as_ref(),
            Owner::Chain(id) => self.project.chain_instrument(id)?.plugin.as_ref(),
            Owner::Instrument(track) => self
                .project
                .track(track)?
                .instrument
                .as_ref()?
                .plugin
                .as_ref(),
        }
    }

    /// The parameter values of a plugin device or a plugin instrument.
    pub(super) fn plugin_params(&self, owner: Owner) -> Option<&[f32]> {
        match owner {
            Owner::Device(id) => self.project.device(id).map(|d| &d.params[..]),
            Owner::Chain(id) => self.project.chain_instrument(id).map(|i| &i.params[..]),
            Owner::Instrument(track) => self
                .project
                .track(track)
                .and_then(|t| t.instrument.as_ref())
                .map(|i| &i.params[..]),
        }
    }

    /// The parameter values of a plugin device or a plugin instrument, for a change.
    pub(super) fn plugin_params_mut(&mut self, owner: Owner) -> Option<&mut Vec<f32>> {
        match owner {
            Owner::Device(id) => self.project.device_mut(id).map(|d| &mut d.params),
            Owner::Chain(id) => self.project.chain_instrument_mut(id).map(|i| &mut i.params),
            Owner::Instrument(track) => self
                .project
                .track_mut(track)
                .and_then(|t| t.instrument.as_mut())
                .map(|i| &mut i.params),
        }
    }

    pub(super) fn plugin_ref_mut(&mut self, owner: Owner) -> Option<&mut PluginRef> {
        match owner {
            Owner::Device(id) => self.project.device_mut(id)?.plugin.as_mut(),
            Owner::Chain(id) => self.project.chain_instrument_mut(id)?.plugin.as_mut(),
            Owner::Instrument(track) => self
                .project
                .track_mut(track)?
                .instrument
                .as_mut()?
                .plugin
                .as_mut(),
        }
    }

    /// Turn the bypass of a device on or off.
    ///
    /// # Errors
    ///
    /// Gives a message if the device does not exist.
    pub fn set_device_bypass(&mut self, id: DeviceId, bypass: bool) -> Result<(), String> {
        self.project
            .device(id)
            .ok_or_else(|| format!("Device {id} is gone. Select another device."))?;
        self.checkpoint("Bypass", None);
        let device = self
            .project
            .device_mut(id)
            .ok_or_else(|| format!("Device {id} is gone. Select another device."))?;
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
        self.check_device(id)?;
        self.checkpoint("Device parameter", Some(&format!("device {id} {index}")));
        self.apply_device_param(id, index, value)
    }

    /// Change more than one parameter of a device in one undo step, for
    /// example the frequency and the gain of an EQ band from a handle drag.
    ///
    /// # Errors
    ///
    /// Gives a message if the device or a parameter does not exist.
    pub fn set_device_params(
        &mut self,
        id: DeviceId,
        changes: &[(usize, f32)],
    ) -> Result<(), String> {
        self.check_device(id)?;
        let indices: Vec<String> = changes.iter().map(|(index, _)| index.to_string()).collect();
        let key = format!("device {id} {}", indices.join(" "));
        self.checkpoint("Device parameters", Some(&key));
        for &(index, value) in changes {
            self.apply_device_param(id, index, value)?;
        }
        Ok(())
    }

    /// Change parameters of a device that a drag draws one after the other, for example the steps
    /// of a step modulator. The changes of one `stroke` (the number of the drag) are one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the device or a parameter does not exist.
    pub fn draw_device_params(
        &mut self,
        id: DeviceId,
        stroke: u64,
        changes: &[(usize, f32)],
    ) -> Result<(), String> {
        self.check_device(id)?;
        self.checkpoint("Draw values", Some(&format!("draw device {id} {stroke}")));
        for &(index, value) in changes {
            self.apply_device_param(id, index, value)?;
        }
        Ok(())
    }

    /// Change parameters of a device in an undo step of its own with the name
    /// `label`, for example when the user removes a point of an EQ. The step
    /// does not join the one before it.
    ///
    /// # Errors
    ///
    /// Gives a message if the device or a parameter does not exist.
    pub fn edit_device(
        &mut self,
        id: DeviceId,
        label: &str,
        changes: &[(usize, f32)],
    ) -> Result<(), String> {
        self.check_device(id)?;
        self.checkpoint(label, None);
        for &(index, value) in changes {
            self.apply_device_param(id, index, value)?;
        }
        Ok(())
    }

    /// Change parameters of a device while the user draws over them. The steps of one drag are one
    /// undo step with the name `label`, also if each step changes other parameters.
    ///
    /// # Errors
    ///
    /// Gives a message if the device or a parameter does not exist.
    pub fn draw_device(
        &mut self,
        id: DeviceId,
        label: &str,
        changes: &[(usize, f32)],
    ) -> Result<(), String> {
        self.check_device(id)?;
        self.checkpoint(label, Some(&format!("draw {id} {label}")));
        for &(index, value) in changes {
            self.apply_device_param(id, index, value)?;
        }
        Ok(())
    }

    /// Give a copy of the project with parameter `index` of device `id` at
    /// `value`, as [`Self::set_device_param`] sets it, and the clamped value.
    /// The project and the engine do not change.
    ///
    /// # Errors
    ///
    /// Gives a message if the device or the parameter does not exist.
    pub fn project_with_device_param(
        &self,
        id: DeviceId,
        index: usize,
        value: f32,
    ) -> Result<(sounder_model::Project, f32), String> {
        let mut project = self.project.clone();
        let value = store_device_param(&mut project, id, index, value)?;
        Ok((project, value))
    }

    /// Change a device parameter without an undo step. Give the clamped value.
    fn apply_device_param(
        &mut self,
        id: DeviceId,
        index: usize,
        value: f32,
    ) -> Result<f32, String> {
        if let Some(result) = self.apply_chain_patch_param(id, index, value) {
            return result;
        }
        let value = store_device_param(&mut self.project, id, index, value)?;
        let Some(device) = self.project.device(id) else {
            return Err(format!("Device {id} is gone. Select another device."));
        };
        let kind = device.kind;
        if device.plugin.is_some() {
            self.plugins.sync_param(Owner::Device(id), index, value);
        }
        if kind == DeviceKind::Convolution && param_changes_latency(kind, index) {
            self.change_impulse(id);
        } else if param_changes_latency(kind, index) {
            // A new latency needs a new delay compensation: a new render graph.
            self.rebuild_graph();
        } else {
            self.send(Command::SetDeviceParam(id, index, value));
        }
        if kind.is_rack() {
            self.change_impulses_of_macro(sounder_model::RackOwner::Device(id), index);
        }
        if let Some(channel) = self.project.device_channel(id) {
            self.touch_parameter(channel, AutomationTarget::Device(id, index), value);
        }
        Ok(value)
    }
}

/// Write `value` to parameter `index` of the list `params` of the model.
///
/// `all` has the parameters of a built-in device or instrument, `None` for a
/// plugin. A built-in one of an older project has fewer values: the new ones
/// start at their default values, so the write is not lost.
pub(super) fn store_value(
    params: &mut Vec<f32>,
    all: Option<&[ParamInfo]>,
    index: usize,
    value: f32,
) {
    if let Some(all) = all.filter(|all| (params.len()..all.len()).contains(&index)) {
        params.extend(all[params.len()..].iter().map(|i| i.default));
    }
    if let Some(stored) = params.get_mut(index) {
        *stored = value;
    }
}

/// Write `value` to parameter `index` of `device` (see [`store_value`]).
pub(super) fn store_device_value(device: &mut DeviceModel, index: usize, value: f32) {
    let all = device.plugin.is_none().then(|| model_params(device));
    store_value(&mut device.params, all, index, value);
}

/// Set parameter `index` of device `id` in `project`, and the parameters
/// that it controls as a rack macro. Give the clamped value.
pub(super) fn store_device_param(
    project: &mut sounder_model::Project,
    id: DeviceId,
    index: usize,
    value: f32,
) -> Result<f32, String> {
    if let Some(result) = super::chain_patch::store_chain_patch_param(project, id, index, value) {
        return result;
    }
    let device = project
        .device_mut(id)
        .ok_or_else(|| format!("Device {id} is gone. Select another device."))?;
    let kind = device.kind;
    let info = model_params(device)
        .get(index)
        .ok_or_else(|| format!("The {} has no parameter {}.", device.name(), index + 1))?;
    let value = info.clamp(value);
    store_device_value(device, index, value);
    if kind.is_rack() {
        super::racks::apply_macro_to(project, sounder_model::RackOwner::Device(id), index, value);
    }
    Ok(value)
}

/// Tell if a new device is the same as an old one: the same built-in kind, or
/// the same plugin.
pub(crate) fn same_device<K: PartialEq>(
    old: K,
    old_plugin: Option<&PluginRef>,
    new: K,
    new_plugin: Option<&PluginRef>,
) -> bool {
    match (old_plugin, new_plugin) {
        (Some(old), Some(new)) => old.id == new.id,
        (None, None) => old == new,
        _ => false,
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

    fn chain(controller: &Controller, target: ChannelTarget) -> Vec<(DeviceId, DeviceKind)> {
        controller
            .project()
            .devices(target)
            .unwrap()
            .iter()
            .map(|d| (d.id, d.kind))
            .collect()
    }

    #[test]
    fn duplicate_copy_and_paste_keep_values_and_bypass() {
        let mut controller = offline_controller();
        let a = controller.add_track(NewTrack::Audio, None).unwrap();
        let b = controller.add_track(NewTrack::Audio, None).unwrap();
        let (ta, tb) = (ChannelTarget::Track(a), ChannelTarget::Track(b));
        let eq = controller
            .insert_device(ta, None, &DeviceChoice::Builtin(DeviceKind::Eq))
            .unwrap();
        let reverb = controller
            .insert_device(ta, None, &DeviceChoice::Builtin(DeviceKind::Reverb))
            .unwrap();
        controller.set_device_param(eq, 1, 6.0).unwrap();
        controller.set_device_bypass(eq, true).unwrap();

        let copy = controller.duplicate_device(eq).unwrap();
        assert_eq!(
            chain(&controller, ta),
            [
                (eq, DeviceKind::Eq),
                (copy, DeviceKind::Eq),
                (reverb, DeviceKind::Reverb)
            ]
        );
        let model = controller.project().device(copy).unwrap();
        assert_eq!(model.params[1], 6.0);
        assert!(model.bypass);
        assert_eq!(controller.undo().unwrap(), "Duplicate device");
        assert!(controller.project().device(copy).is_none());

        assert!(controller.paste_device(tb, None).is_err(), "nothing copied");
        controller.copy_device(eq).unwrap();
        assert!(controller.has_copied_device());
        let pasted = controller.paste_device(tb, None).unwrap();
        assert_eq!(controller.project().device(pasted).unwrap().params[1], 6.0);
        assert_eq!(controller.undo_label(), Some("Paste device"));
    }

    #[test]
    fn move_device_to_reorders_and_moves_between_channels() {
        let mut controller = offline_controller();
        let a = controller.add_track(NewTrack::Audio, None).unwrap();
        let b = controller.add_track(NewTrack::Audio, None).unwrap();
        let (ta, tb) = (ChannelTarget::Track(a), ChannelTarget::Track(b));
        let builtin = |kind| DeviceChoice::Builtin(kind);
        let eq = controller
            .insert_device(ta, None, &builtin(DeviceKind::Eq))
            .unwrap();
        let delay = controller
            .insert_device(ta, None, &builtin(DeviceKind::Delay))
            .unwrap();
        let reverb = controller
            .insert_device(ta, None, &builtin(DeviceKind::Reverb))
            .unwrap();

        // Drop the EQ before the reverb (index 2): it goes to index 1.
        assert_eq!(
            controller.move_device_to(eq, ta, Some(2), false).unwrap(),
            eq
        );
        assert_eq!(
            chain(&controller, ta),
            [
                (delay, DeviceKind::Delay),
                (eq, DeviceKind::Eq),
                (reverb, DeviceKind::Reverb)
            ]
        );
        controller.set_device_param(delay, 2, 0.7).unwrap();
        let copy = controller.move_device_to(delay, tb, None, true).unwrap();
        assert_eq!(chain(&controller, ta).len(), 3, "a copy keeps the device");
        assert_eq!(controller.project().device(copy).unwrap().params[2], 0.7);
        let moved = controller
            .move_device_to(reverb, tb, Some(0), false)
            .unwrap();
        assert!(controller.project().device(reverb).is_none());
        assert_eq!(
            chain(&controller, tb),
            [(moved, DeviceKind::Reverb), (copy, DeviceKind::Delay)]
        );
        assert_eq!(controller.undo().unwrap(), "Move device");
        assert!(controller.project().device(reverb).is_some());

        let midi = controller.add_track(NewTrack::Midi(None), None).unwrap();
        let arp = controller
            .insert_device(
                ChannelTarget::Track(midi),
                None,
                &builtin(DeviceKind::Arpeggiator),
            )
            .unwrap();
        assert!(controller.move_device_to(arp, ta, None, false).is_err());
        assert!(controller.project().device(arp).is_some());
    }

    #[test]
    fn replace_with_the_same_kind_keeps_the_values() {
        let mut controller = offline_controller();
        let track = controller.add_track(NewTrack::Audio, None).unwrap();
        let target = ChannelTarget::Track(track);
        let eq = controller
            .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::Eq))
            .unwrap();
        controller.set_device_param(eq, 1, 4.0).unwrap();
        let same = controller
            .replace_device(eq, &DeviceChoice::Builtin(DeviceKind::Eq))
            .unwrap();
        assert_eq!(controller.project().device(same).unwrap().params[1], 4.0);
        let other = controller
            .replace_device(same, &DeviceChoice::Builtin(DeviceKind::Filter))
            .unwrap();
        assert_eq!(
            controller.project().device(other).unwrap().params,
            defaults(device_params(DeviceKind::Filter))
        );
    }

    #[test]
    fn favorites_toggle_with_a_limit_and_undo() {
        let mut controller = offline_controller();
        let track = controller.add_track(NewTrack::Audio, None).unwrap();
        let params = (0..10)
            .map(|n| sounder_model::PluginParam {
                id: 100 + n,
                name: format!("P{n}"),
                min: 0.0,
                max: 1.0,
                default: 0.0,
                stepped: false,
                steps: Vec::new(),
                unit: String::new(),
                module: String::new(),
            })
            .collect();
        let plugin = PluginRef {
            id: "org.example.test".into(),
            name: "Test".into(),
            vendor: String::new(),
            version: String::new(),
            params,
            state: None,
            favorites: Vec::new(),
            isolated: false,
            format: Default::default(),
        };
        let id = controller
            .project
            .insert_device(
                ChannelTarget::Track(track),
                None,
                DeviceKind::Plugin,
                vec![0.0; 10],
                Some(plugin),
            )
            .unwrap();
        let owner = Owner::Device(id);
        for index in 0..MAX_FAVORITES {
            assert!(controller.toggle_favorite(owner, index).unwrap());
        }
        assert!(controller.toggle_favorite(owner, 9).is_err(), "the limit");
        assert!(!controller.toggle_favorite(owner, 0).unwrap());
        let plugin = controller.plugin_ref(owner).unwrap();
        assert_eq!(plugin.favorite_indices(), [1, 2, 3, 4, 5, 6, 7]);
        controller.undo().unwrap();
        assert_eq!(
            controller
                .plugin_ref(owner)
                .unwrap()
                .favorite_indices()
                .len(),
            8
        );
        assert!(controller.toggle_favorite(owner, 10).is_err());
        let eq = controller
            .insert_device(
                ChannelTarget::Track(track),
                None,
                &DeviceChoice::Builtin(DeviceKind::Eq),
            )
            .unwrap();
        assert!(controller.toggle_favorite(Owner::Device(eq), 0).is_err());
    }
}
