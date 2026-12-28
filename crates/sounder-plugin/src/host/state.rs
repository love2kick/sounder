//! The state of a plugin: description, project state, presets and `.vstpreset` files.

use std::io::Cursor;
use std::path::Path;

use sounder_model::{PluginFormat, PluginParam, PluginRef};
use sounder_synths::params::{STATE_HEADER, with_values};

use super::clap_calls::{
    extensions, flush_values, load_state, param_value, read_params, save_state,
};
use super::record::{Backend, BaseState, Record};
use super::{BASE_STATE_TIMEOUT, Owner, PluginHost, STATE_TIMEOUT};
use crate::PluginError;
use crate::isolation::{Reply, Request};
use crate::processor::Role;
use crate::vst3;
use crate::vst3::preset::VstPreset;

impl PluginHost {
    /// Load a plugin of the catalog for a short time and describe it: name,
    /// parameters with their current values and the start state.
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin is not in the catalog or does not load.
    pub fn describe(&mut self, plugin_id: &str) -> Result<(PluginRef, Vec<f32>), PluginError> {
        self.describe_with(plugin_id, None)
    }

    /// Describe a plugin like [`Self::describe`] after it loads `state` (a
    /// preset): the values and the state are the values of the preset. The
    /// instance is temporary, so a preset can play in an offline project.
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin cannot load or does not take the state.
    pub fn describe_state(
        &mut self,
        plugin_id: &str,
        state: &[u8],
    ) -> Result<(PluginRef, Vec<f32>), PluginError> {
        self.describe_with(plugin_id, Some(state))
    }

    fn describe_with(
        &mut self,
        plugin_id: &str,
        preset: Option<&[u8]>,
    ) -> Result<(PluginRef, Vec<f32>), PluginError> {
        let info = self
            .catalog
            .find(plugin_id)
            .cloned()
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_owned()))?;
        let (params, values, state) = if info.format == PluginFormat::Vst3 {
            let instance = self.instantiate_vst3(&info)?;
            if let Some(state) = preset {
                instance.load_state(state)?;
            }
            let params = instance.params();
            let values = instance.values(&params);
            (params, values, instance.save_state())
        } else {
            let mut instance = self.instantiate(&info)?;
            if let Some(state) = preset {
                if extensions(&instance).and_then(|e| e.state).is_none() {
                    return Err(PluginError::Load("the plugin cannot load a state".into()));
                }
                load_state(&mut instance, state);
            }
            let params = read_params(&mut instance);
            let values = params
                .iter()
                .map(|p| param_value(&mut instance, p.id).unwrap_or(p.default))
                .collect();
            let state = save_state(&mut instance);
            (params, values, state)
        };
        let plugin = PluginRef {
            id: info.id.clone(),
            name: info.name.clone(),
            vendor: info.vendor.clone(),
            version: info.version.clone(),
            params,
            state,
            favorites: Vec::new(),
            isolated: false,
            format: info.format,
        };
        Ok((plugin, values))
    }

    /// Give the state of the running plugin of `owner` with the values that
    /// play now: also the values that automation or a modulator moved.
    ///
    /// Use it only to give the state back to the plugin. The project and the
    /// presets get [`Self::base_state`].
    pub fn live_state(&mut self, owner: Owner) -> Option<Vec<u8>> {
        self.records.get_mut(&owner)?.live_state()
    }

    /// Give the state of the running plugin of `owner` with the parameter
    /// values `base`: the values of the project, in the index order of the
    /// device. A value that only automation, a clip envelope or a modulator
    /// moved is not in it. All other data of the plugin is the current data.
    ///
    /// The state of a Sounder synth is text: its values are replaced. For
    /// another plugin whose values moved, a second instance loads the state,
    /// gets the values of `base` and saves again. If that fails, the state
    /// keeps the values that play now, because the other data must not get lost.
    pub fn base_state(&mut self, owner: Owner, base: &[f32]) -> Option<Vec<u8>> {
        let record = self.records.get_mut(&owner)?;
        let live = match &mut record.backend {
            Backend::Remote(remote) => remote.state(Some(base), BASE_STATE_TIMEOUT),
            Backend::Local { .. } | Backend::Vst3 { .. } => record.live_state(),
        }?;
        if live.starts_with(STATE_HEADER.as_bytes()) {
            let values: Vec<(u32, f64)> = record
                .params
                .iter()
                .zip(base)
                .map(|(param, value)| (param.id, f64::from(*value)))
                .collect();
            let text = std::str::from_utf8(&live)
                .ok()
                .and_then(|text| with_values(text, &values));
            return Some(text.map_or(live, String::into_bytes));
        }
        let moved = record.moved(base);
        if moved.is_empty() {
            return Some(live);
        }
        if let Some(last) = &record.base
            && last.live == live
            && last.moved == moved
        {
            return Some(last.state.clone());
        }
        let (plugin_id, sample_rate) = (record.plugin_id.clone(), record.sample_rate);
        let params = record.params.clone();
        let role = match owner {
            Owner::Device(_) => Role::Effect,
            Owner::Instrument(_) | Owner::Chain(_) => Role::Instrument,
        };
        match self.state_with(&plugin_id, sample_rate, role, &params, &live, &moved) {
            Ok(state) => {
                if let Some(record) = self.records.get_mut(&owner) {
                    record.base = Some(BaseState {
                        live,
                        moved,
                        state: state.clone(),
                    });
                }
                Some(state)
            }
            Err(error) => {
                tracing::warn!(%error, plugin_id, "The state keeps the automation values");
                Some(live)
            }
        }
    }

    /// Give `state` of the plugin `plugin_id` with the parameters `values`
    /// (index in `params` and value). A temporary instance does the change:
    /// the running instance and its sound stay as they are.
    fn state_with(
        &mut self,
        plugin_id: &str,
        sample_rate: u32,
        role: Role,
        params: &[PluginParam],
        state: &[u8],
        values: &[(usize, f32)],
    ) -> Result<Vec<u8>, PluginError> {
        let info = self
            .catalog
            .find(plugin_id)
            .cloned()
            .ok_or_else(|| PluginError::NotFound(plugin_id.to_owned()))?;
        let no_state = || PluginError::Load("the plugin gave no state".into());
        if info.format == PluginFormat::Vst3 {
            let mut instance = self.instantiate_vst3(&info)?;
            instance.load_state(state)?;
            instance.apply_values(role, sample_rate, params, values)?;
            return instance.save_state().ok_or_else(no_state);
        }
        let mut instance = self.instantiate(&info)?;
        let used = extensions(&instance).ok_or_else(no_state)?;
        let (state_ext, params_ext) = used.state.zip(used.params).ok_or_else(no_state)?;
        state_ext
            .load(&instance.plugin_handle(), &mut Cursor::new(state))
            .map_err(|e| PluginError::Load(e.to_string()))?;
        flush_values(&mut instance, params_ext, params, values)?;
        save_state(&mut instance).ok_or_else(no_state)
    }

    /// Load a state (a preset) into the running plugin of `owner`. Give the
    /// parameter values after the load, in the index order of the device.
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin does not run or has no state extension.
    pub fn load_preset_state(
        &mut self,
        owner: Owner,
        state: &[u8],
    ) -> Result<Vec<f32>, PluginError> {
        let record = self
            .records
            .get_mut(&owner)
            .ok_or_else(|| PluginError::Load("the plugin does not run".into()))?;
        let instance = match &mut record.backend {
            Backend::Local { instance, .. } => instance,
            Backend::Vst3 { instance, .. } => {
                instance.load_state(state)?;
                return Ok(instance.values(&record.params));
            }
            Backend::Remote(remote) => {
                return match remote.request(&Request::LoadState(state.to_vec()), STATE_TIMEOUT)? {
                    Reply::Values(values) => {
                        remote.last_state = Some(state.to_vec());
                        Ok(values)
                    }
                    Reply::Failed(reason) => Err(PluginError::Load(reason)),
                    other => Err(PluginError::Load(format!("plugin process: {other:?}"))),
                };
            }
        };
        if extensions(instance).and_then(|e| e.state).is_none() {
            return Err(PluginError::Load("the plugin cannot load a state".into()));
        }
        load_state(instance, state);
        let params = read_params(instance);
        Ok(params
            .iter()
            .map(|p| param_value(instance, p.id).unwrap_or(p.default))
            .collect())
    }

    /// Write the state of the VST3 plugin of `owner` with the parameter values
    /// `base` of the project to a `.vstpreset` file. The plugin can run in this process or in its own process.
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin is not a running VST3 plugin or the file
    /// does not write.
    pub fn export_vstpreset(
        &mut self,
        owner: Owner,
        base: &[f32],
        path: &Path,
    ) -> Result<(), PluginError> {
        let class_id = self.vst3_class_id(owner)?;
        let no_state = || PluginError::Load("the plugin gave no state".into());
        let state = self.base_state(owner, base).ok_or_else(no_state)?;
        let (component, controller) = vst3::instance::unpack_state(&state).ok_or_else(no_state)?;
        VstPreset {
            class_id,
            component: component.to_vec(),
            controller: controller.to_vec(),
        }
        .write(path)
        .map_err(PluginError::Load)
    }

    /// Load a `.vstpreset` file into the VST3 plugin of `owner`. Give the
    /// parameter values after the load, in the index order of the device.
    /// The plugin can run in this process or in its own process.
    ///
    /// # Errors
    ///
    /// Gives an error if the plugin is not a running VST3 plugin, the file is
    /// not a preset of this plugin, or the plugin refuses it.
    pub fn import_vstpreset(&mut self, owner: Owner, path: &Path) -> Result<Vec<f32>, PluginError> {
        let preset = VstPreset::read(path).map_err(PluginError::Load)?;
        let class_id = self.vst3_class_id(owner)?;
        if !preset.class_id.eq_ignore_ascii_case(&class_id) {
            return Err(PluginError::Load("the preset is for another plugin".into()));
        }
        if let Some(Record {
            backend: Backend::Vst3 { instance, .. },
            params,
            ..
        }) = self.records.get(&owner)
        {
            instance.load_parts(&preset.component, &preset.controller)?;
            return Ok(instance.values(params));
        }
        let state = vst3::instance::pack_state(&preset.component, &preset.controller);
        self.load_preset_state(owner, &state)
    }

    /// Give the class ID of the running VST3 plugin of `owner`.
    fn vst3_class_id(&self, owner: Owner) -> Result<String, PluginError> {
        let record = self
            .records
            .get(&owner)
            .ok_or_else(|| PluginError::Load("the plugin does not run".into()))?;
        let format = self.catalog.find(&record.plugin_id).map(|info| info.format);
        if format != Some(PluginFormat::Vst3) {
            return Err(PluginError::Load(
                "only a VST3 plugin has .vstpreset files".into(),
            ));
        }
        Ok(record.plugin_id.clone())
    }
}
