//! The state of a plugin: description, project state, presets and `.vstpreset` files.

use std::io::Cursor;
use std::path::Path;

use clack_host::prelude::*;
use sounder_model::{PluginFormat, PluginParam, PluginRef};
use sounder_synths::params::{STATE_HEADER, with_values};

use super::clap_calls::{extensions, flush_values, load_state, params_and_values, save_state};
use super::clap_handlers::SounderHost;
use super::record::BaseState;
use super::{Owner, PluginHost};
use crate::PluginError;
use crate::processor::Role;
use crate::vst3::preset::VstPreset;
use crate::vst3::{self, Vst3Instance};

/// What a plugin tells about itself.
struct Description {
    params: Vec<PluginParam>,
    values: Vec<f32>,
    state: Option<Vec<u8>>,
}

/// The temporary second instance of a running plugin (see [`PluginHost::state_with`]).
struct SecondInstance {
    plugin_id: String,
    sample_rate: u32,
    role: Role,
    params: Vec<PluginParam>,
}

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
        let info = self.known_plugin(plugin_id)?;
        let Description {
            params,
            values,
            state,
        } = if info.format == PluginFormat::Vst3 {
            describe_vst3(&self.instantiate_vst3(&info)?, preset)?
        } else {
            describe_clap(&mut self.instantiate(&info)?, preset)?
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
        self.records.get_mut(&owner)?.plugin.live_state()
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
        let live = record.plugin.state_for(base)?;
        if live.starts_with(STATE_HEADER.as_bytes()) {
            let text = sounder_state(&live, &record.params, base);
            return Some(text.unwrap_or(live));
        }
        let moved = record.plugin.moved(base);
        if moved.is_empty() {
            return Some(live);
        }
        if let Some(last) = &record.base
            && last.live == live
            && last.moved == moved
        {
            return Some(last.state.clone());
        }
        let second = SecondInstance {
            plugin_id: record.plugin_id.clone(),
            sample_rate: record.sample_rate,
            role: match owner {
                Owner::Device(_) => Role::Effect,
                Owner::Instrument(_) | Owner::Chain(_) => Role::Instrument,
            },
            params: record.params.clone(),
        };
        match self.state_with(&second, &live, &moved) {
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
                let plugin_id = second.plugin_id;
                tracing::warn!(%error, plugin_id, "The state keeps the automation values");
                Some(live)
            }
        }
    }

    /// Give `state`, a state of the Sounder synth of `owner`, with the parameter values `base`:
    /// the state that [`Self::base_state`] gives after a load of `state`. `None` for another
    /// plugin.
    pub fn with_base(&self, owner: Owner, state: &[u8], base: &[f32]) -> Option<Vec<u8>> {
        sounder_state(state, &self.records.get(&owner)?.params, base)
    }

    /// Give `state` of the plugin `second` with the parameters `values`
    /// (index and value). A temporary instance does the change:
    /// the running instance and its sound stay as they are.
    fn state_with(
        &mut self,
        second: &SecondInstance,
        state: &[u8],
        values: &[(usize, f32)],
    ) -> Result<Vec<u8>, PluginError> {
        let info = self.known_plugin(&second.plugin_id)?;
        if info.format == PluginFormat::Vst3 {
            let mut instance = self.instantiate_vst3(&info)?;
            instance.load_state(state)?;
            instance.apply_values(second.role, second.sample_rate, &second.params, values)?;
            return instance.save_state().ok_or_else(no_state);
        }
        let mut instance = self.instantiate(&info)?;
        let used = extensions(&instance).ok_or_else(no_state)?;
        let (state_ext, params_ext) = used.state.zip(used.params).ok_or_else(no_state)?;
        state_ext
            .load(&instance.plugin_handle(), &mut Cursor::new(state))
            .map_err(|e| PluginError::Load(e.to_string()))?;
        flush_values(&mut instance, params_ext, &second.params, values)?;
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
        record.plugin.load_state(state, &record.params)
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

fn no_state() -> PluginError {
    PluginError::Load("the plugin gave no state".into())
}

/// Describe a new CLAP instance, after it loads the state `preset`.
fn describe_clap(
    instance: &mut PluginInstance<SounderHost>,
    preset: Option<&[u8]>,
) -> Result<Description, PluginError> {
    if let Some(state) = preset {
        if extensions(instance).and_then(|e| e.state).is_none() {
            return Err(PluginError::Load("the plugin cannot load a state".into()));
        }
        load_state(instance, state);
    }
    let (params, values) = params_and_values(instance);
    Ok(Description {
        params,
        values,
        state: save_state(instance),
    })
}

/// Describe a new VST3 instance, after it loads the state `preset`.
fn describe_vst3(
    instance: &Vst3Instance,
    preset: Option<&[u8]>,
) -> Result<Description, PluginError> {
    if let Some(state) = preset {
        instance.load_state(state)?;
    }
    let params = instance.params();
    Ok(Description {
        values: instance.values(&params),
        params,
        state: instance.save_state(),
    })
}

/// Give the state `live` of a Sounder synth with the values `base` of its parameters `params`.
/// The state is text.
fn sounder_state(live: &[u8], params: &[PluginParam], base: &[f32]) -> Option<Vec<u8>> {
    let values: Vec<(u32, f64)> = params
        .iter()
        .zip(base)
        .map(|(param, value)| (param.id, f64::from(*value)))
        .collect();
    let text = with_values(std::str::from_utf8(live).ok()?, &values)?;
    Some(text.into_bytes())
}
