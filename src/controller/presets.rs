//! Presets of plugin effects and plugin instruments: list, load and save.

use std::path::{Path, PathBuf};

use sounder_model::PluginPreset;
use sounder_plugin::Owner;

use super::{Controller, NoticeKind};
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

    /// Tell if the plugin of `owner` is FM6, the plugin that reads SysEx voices.
    pub fn is_fm6(&self, owner: Owner) -> bool {
        self.owner_plugin_id(owner).as_deref() == Some(sounder_fm6::ID)
    }

    /// Import the voices of a SysEx file (one voice or a bank of 32) as user presets of FM6.
    /// Then load the first voice into the plugin of `owner` (one undo step).
    ///
    /// The presets get the file name, the voice number and the voice name. Give the number of voices.
    ///
    /// # Errors
    ///
    /// Gives a message if the plugin is not FM6, the file is not a voice or a
    /// bank, or a preset cannot be written.
    pub fn import_sysex(&mut self, owner: Owner, path: &Path) -> Result<usize, String> {
        if !self.is_fm6(owner) {
            return Err("SysEx voices are for the FM6 plugin.".into());
        }
        let bytes =
            std::fs::read(path).map_err(|e| format!("Cannot read {}: {e}.", path.display()))?;
        let decoded = sounder_fm6::sysex::decode(&bytes).map_err(|e| e.to_string())?;
        if !decoded.checksum_ok {
            self.notice(
                NoticeKind::Info,
                format!(
                    "The checksum of {} is wrong. The voices load, but some values can be wrong.",
                    path.display()
                ),
            );
        }
        let root = presets::user_root().ok_or("The data folder is unknown.")?;
        let stem = path
            .file_stem()
            .map_or_else(|| "SysEx".to_owned(), |s| s.to_string_lossy().into_owned());
        let mut first = None;
        for (number, voice) in decoded.voices.iter().enumerate() {
            let name = if decoded.voices.len() == 1 {
                format!("{stem} {}", voice.name())
            } else {
                format!("{stem} {:02} {}", number + 1, voice.name())
            };
            let preset = PluginPreset {
                plugin_id: sounder_fm6::ID.to_owned(),
                name: file_safe(&name),
                state: Some(sounder_fm6::voice_state(voice).into_bytes()),
            };
            let saved = presets::save(&root, &preset)?;
            first.get_or_insert(saved);
        }
        if let Some(first) = first {
            self.load_plugin_preset(owner, &first)?;
        }
        Ok(decoded.voices.len())
    }

    /// Export the current voice of the FM6 plugin of `owner` as a single voice SysEx file.
    ///
    /// A voice without a name gets the name of the last preset.
    ///
    /// # Errors
    ///
    /// Gives a message if the plugin is not FM6, does not run, or the file cannot be written.
    pub fn export_sysex(&mut self, owner: Owner, path: &Path) -> Result<(), String> {
        if !self.is_fm6(owner) {
            return Err("SysEx voices are for the FM6 plugin.".into());
        }
        let state = self
            .plugins
            .current_state(owner)
            .ok_or("The plugin does not run or cannot save its state.")?;
        let mut voice = sounder_fm6::state_voice(&String::from_utf8_lossy(&state))
            .map_err(|e| format!("Cannot read the plugin state: {e}."))?;
        if voice.name().is_empty()
            && let Some(name) = self.plugin_preset_name(owner)
        {
            voice.set_name(name);
        }
        std::fs::write(path, sounder_fm6::sysex::encode_voice(&voice))
            .map_err(|e| format!("Cannot write {}: {e}.", path.display()))
    }
}

/// Give a preset name that is a valid file name on all systems.
fn file_safe(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    safe.trim().trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voice_names_become_safe_file_names() {
        assert_eq!(file_safe("bank 01 E.PIANO 1"), "bank 01 E.PIANO 1");
        assert_eq!(file_safe("bank 02 A/B:C*?"), "bank 02 A-B-C--");
        assert_eq!(file_safe(" name.\u{7}"), "name");
    }
}
