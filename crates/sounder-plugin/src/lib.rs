//! Plugin host of Sounder. The plugin formats are CLAP and VST3.
//!
//! - [`builtin`] has the plugins that are part of the program (the Sounder synths).
//! - [`catalog`] finds the plugin files and reads their plugin descriptions.
//! - [`folders`] has the plugin folders of the settings and the search in a folder.
//! - [`PluginHost`] makes plugin instances on the UI thread and gives their
//!   processors to the render graph (it is a [`sounder_engine::PluginProvider`]).
//! - [`PluginProcessor`] runs a plugin in the audio thread, block by block.
//! - [`isolation`] runs a plugin in a separate process, so that a crash of the
//!   plugin does not stop Sounder.
//! - [`vst3`] is the VST3 side: module load, instance, runner and presets.
//!
//! The crate uses `clack-host` for CLAP and the `vst3` bindings for VST3. The
//! `unsafe` code is the load of a plugin file (a plugin is foreign code that
//! Rust cannot check), the VST3 COM calls and the map of the shared memory of
//! a plugin process.

pub mod builtin;
pub mod catalog;
mod clap_runner;
pub mod folders;
mod host;
pub mod isolation;
mod processor;
pub mod vst3;

use std::path::Path;

use clack_host::prelude::PluginEntry;

pub use builtin::BuiltinPlugin;
pub use catalog::{Catalog, PluginInfo, SCAN_FLAG, ScanError, ScanProgress, Scanner};
pub use folders::PluginFolders;
pub use host::{Owner, OwnerChange, PluginHost, PluginStatus, SounderHost};
pub use isolation::{HostProgram, PLUGIN_HOST_FLAG, RemoteProcessor};
pub use processor::{BLOCK_FRAMES, ParamChange, PluginProcessor, Role};

/// An error of the plugin host.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PluginError {
    /// No known plugin has this ID.
    #[error("plugin {0} not found")]
    NotFound(String),
    /// The plugin file or the plugin did not load.
    #[error("{0}")]
    Load(String),
    /// The plugin has no window for this system.
    #[error("the plugin has no window")]
    NoWindow,
}

/// Load a plugin file, or make the entry of the built-in plugin at `path`.
///
/// # Errors
///
/// Gives an error if the file is not a CLAP plugin or its entry fails.
pub(crate) fn load_entry(path: &Path) -> Result<PluginEntry, PluginError> {
    if let Some(entry) = builtin::load(path) {
        return entry;
    }
    // SAFETY: a CLAP file is foreign code. Loading it runs its initializers and
    // its `clap_entry.init`. Rust cannot check this code: a broken plugin can
    // crash the process. Sounder reduces the risk: the scan loads unknown files
    // in a child process (see `catalog`), and only files that loaded there are
    // used here.
    unsafe { PluginEntry::load(path) }.map_err(|e| PluginError::Load(e.to_string()))
}
