//! The actions of the plugins and their presets.

use std::path::PathBuf;

use sounder_plugin::Owner;

use crate::controller::Controller;

/// An action of a plugin and its presets.
#[derive(Debug, Clone, PartialEq)]
pub enum PluginAction {
    /// Scan the plugin folders again.
    Rescan,
    /// Open the window of a plugin.
    OpenWindow(Owner),
    /// Close the window of a plugin.
    CloseWindow(Owner),
    /// Run a plugin in its own process (`true`) or in the Sounder process.
    SetIsolated(Owner, bool),
    /// Start a crashed plugin process again.
    Restart(Owner),
    /// Start a plugin again with the default values and no state.
    RestartDefaults(Owner),
    /// Add a plugin parameter to the favorites of its plugin, or remove it.
    ToggleFavorite(Owner, usize),
    /// Load a preset file into a plugin.
    LoadPreset(Owner, PathBuf),
    /// Load the next (1) or the previous (-1) preset of a plugin.
    StepPreset(Owner, isize),
    /// Save the state of a plugin as a user preset with this name.
    SavePreset(Owner, String, Vec<String>),
}

impl PluginAction {
    /// Do the action in the controller.
    pub(super) fn apply(self, controller: &mut Controller) -> Result<(), String> {
        match self {
            Self::Rescan => controller.start_plugin_scan(true),
            Self::OpenWindow(owner) => controller.open_plugin_window(owner)?,
            Self::CloseWindow(owner) => controller.close_plugin_window(owner),
            Self::SetIsolated(owner, on) => controller.set_plugin_isolated(owner, on)?,
            Self::Restart(owner) => controller.restart_plugin(owner)?,
            Self::RestartDefaults(owner) => controller.restart_plugin_defaults(owner)?,
            Self::LoadPreset(owner, path) => controller.load_preset(owner, &path)?,
            Self::StepPreset(owner, step) => controller.step_preset(owner, step)?,
            Self::SavePreset(owner, name, tags) => {
                controller.save_preset(owner, &name, tags)?;
            }
            Self::ToggleFavorite(owner, index) => {
                controller.toggle_favorite(owner, index)?;
            }
        }
        Ok(())
    }
}
