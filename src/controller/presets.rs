//! Presets of plugin effects and plugin instruments: list, load and save.

use std::path::{Path, PathBuf};

use sounder_model::PluginPreset;
use sounder_plugin::Owner;

use super::Controller;
use crate::presets::{self, PresetEntry};

impl Controller {
    /// Give the plugin ID of the plugin of `owner`.
    fn owner_plugin_id(&self, owner: Owner) -> Option<String> {
        let plugin = match owner {
            Owner::Device(id) => self.project.device(id)?.plugin.as_ref(),
            Owner::Instrument(track) => self
                .project
                .track(track)?
                .instrument
                .as_ref()?
                .plugin
                .as_ref(),
        };
        plugin.map(|p| p.id.clone())
    }

    /// List the factory and user presets of the plugin of `owner`.
    pub fn plugin_presets(&self, owner: Owner) -> Vec<PresetEntry> {
        let Some(id) = self.owner_plugin_id(owner) else {
            return Vec::new();
        };
        presets::list(
            &id,
            presets::factory_root().as_deref(),
            presets::user_root().as_deref(),
        )
    }

    /// The name of the last preset that the plugin of `owner` loaded or saved.
    pub fn plugin_preset_name(&self, owner: Owner) -> Option<&str> {
        self.preset_names.get(&owner).map(String::as_str)
    }

    /// Load the preset file `path` into the plugin of `owner`. It is one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the file is not a preset of this plugin or the plugin does not run.
    pub fn load_plugin_preset(&mut self, owner: Owner, path: &Path) -> Result<(), String> {
        let id = self
            .owner_plugin_id(owner)
            .ok_or("The device has no plugin.")?;
        let preset = presets::read(path)?;
        if preset.plugin_id != id {
            return Err(format!(
                "The preset is for the plugin {}.",
                preset.plugin_id
            ));
        }
        let state = preset.state.ok_or("The preset has no plugin state.")?;
        let values = self
            .plugins
            .load_preset_state(owner, &state)
            .map_err(|e| format!("Cannot load the preset: {e}."))?;
        self.checkpoint(&format!("Load preset {}", preset.name), None);
        let model = match owner {
            Owner::Device(id) => self
                .project
                .device_mut(id)
                .map(|d| (&mut d.params, d.plugin.as_mut())),
            Owner::Instrument(track) => self
                .project
                .track_mut(track)
                .and_then(|t| t.instrument.as_mut())
                .map(|i| (&mut i.params, i.plugin.as_mut())),
        };
        if let Some((params, plugin)) = model {
            *params = values;
            if let Some(plugin) = plugin {
                plugin.state = Some(state);
            }
        }
        self.preset_names.insert(owner, preset.name);
        // The new graph has the new values. The plugin instance moves to it.
        self.rebuild_graph();
        Ok(())
    }

    /// Load the next (`step` = 1) or the previous (`step` = -1) preset of the list.
    ///
    /// # Errors
    ///
    /// Gives a message if the plugin has no presets or the load fails.
    pub fn step_plugin_preset(&mut self, owner: Owner, step: isize) -> Result<(), String> {
        let list = self.plugin_presets(owner);
        if list.is_empty() {
            return Err("The plugin has no presets.".into());
        }
        let current = self
            .plugin_preset_name(owner)
            .and_then(|name| list.iter().position(|e| e.name == name));
        let next = match current {
            Some(index) => (index as isize + step).rem_euclid(list.len() as isize) as usize,
            None if step < 0 => list.len() - 1,
            None => 0,
        };
        self.load_plugin_preset(owner, &list[next].path)
    }

    /// Save the current state of the plugin of `owner` as the user preset `name`.
    ///
    /// # Errors
    ///
    /// Gives a message if the plugin does not run, has no state or the file cannot be written.
    pub fn save_plugin_preset(&mut self, owner: Owner, name: &str) -> Result<PathBuf, String> {
        let plugin_id = self
            .owner_plugin_id(owner)
            .ok_or("The device has no plugin.")?;
        let state = self
            .plugins
            .current_state(owner)
            .ok_or("The plugin does not run or cannot save its state.")?;
        let root = presets::user_root().ok_or("The data folder is unknown.")?;
        let preset = PluginPreset {
            plugin_id,
            name: name.trim().to_owned(),
            state: Some(state),
        };
        let path = presets::save(&root, &preset)?;
        self.preset_names.insert(owner, preset.name);
        Ok(path)
    }
}
