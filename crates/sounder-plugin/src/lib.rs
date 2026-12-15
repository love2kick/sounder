//! Plugin host of Sounder. CLAP is the plugin format.
//!
//! - [`catalog`] finds the plugin files and reads their plugin descriptions.
//! - [`PluginHost`] makes plugin instances on the UI thread and gives their
//!   processors to the render graph (it is a [`sounder_engine::PluginProvider`]).
//! - [`PluginProcessor`] runs a plugin in the audio thread, block by block.
//!
//! The crate uses `clack-host`. The only `unsafe` code is the load of a
//! plugin file: a plugin is foreign code that Rust cannot check.

pub mod catalog;
mod host;
mod processor;

use std::path::Path;

use clack_host::prelude::PluginEntry;

pub use catalog::{Catalog, PluginInfo, SCAN_FLAG, ScanError, Scanner};
pub use host::{Owner, OwnerChange, PluginHost, PluginStatus, SounderHost};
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

/// Load a plugin file.
///
/// # Errors
///
/// Gives an error if the file is not a CLAP plugin or its entry fails.
pub(crate) fn load_entry(path: &Path) -> Result<PluginEntry, PluginError> {
    // SAFETY: a CLAP file is foreign code. Loading it runs its initializers and
    // its `clap_entry.init`. Rust cannot check this code: a broken plugin can
    // crash the process. Sounder reduces the risk: the scan loads unknown files
    // in a child process (see `catalog`), and only files that loaded there are
    // used here.
    unsafe { PluginEntry::load(path) }.map_err(|e| PluginError::Load(e.to_string()))
}
