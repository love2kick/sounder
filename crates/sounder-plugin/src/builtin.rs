//! CLAP plugins that are part of the program: the Sounder synths.
//!
//! The program links the synth crates and registers their entries with
//! [`register`] at the start. A built-in plugin has a plugin path like a file
//! (`plugins/<Name>.clap` next to the program), but the path does not need a
//! file: [`load`] makes the entry from the linked code. A plugin uses the path
//! to find its own files (the Workstation samples next to it).
//!
//! The scan lists the built-in plugins first. A plugin file with the ID of a
//! built-in plugin is not used (see [`crate::Catalog::duplicates`]). The
//! child process of "Run in own process" is the same program: it registers the
//! same entries, so it finds the plugin at the same path.

use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use clack_host::entry::PluginEntryError;
use clack_host::prelude::PluginEntry;
use clack_plugin::entry::Entry;

use crate::PluginError;

/// The function that makes the entry of a built-in plugin for a path.
type LoadEntry = fn(&std::ffi::CStr) -> Result<PluginEntry, PluginEntryError>;

/// A plugin that is part of the program.
#[derive(Clone)]
pub struct BuiltinPlugin {
    path: PathBuf,
    load: LoadEntry,
}

impl BuiltinPlugin {
    /// Make a built-in plugin from the entry type `E` with the plugin path `path`.
    pub fn new<E: Entry>(path: PathBuf) -> Self {
        Self {
            path,
            load: PluginEntry::load_from_clack::<E>,
        }
    }

    /// The plugin path.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// The built-in plugins of this process.
static BUILTINS: OnceLock<Vec<BuiltinPlugin>> = OnceLock::new();

/// Register the built-in plugins of the program.
///
/// Call it one time at the start, before a scan or a plugin load. A second
/// call changes nothing.
pub fn register(plugins: Vec<BuiltinPlugin>) {
    // A second call keeps the first list: the paths of the loaded plugins stay valid.
    let _ = BUILTINS.set(plugins);
}

/// Give the built-in plugins (empty if the program registered none).
pub fn plugins() -> &'static [BuiltinPlugin] {
    BUILTINS.get().map_or(&[], Vec::as_slice)
}

/// Tell if `path` is the path of a built-in plugin.
pub fn is_builtin(path: &Path) -> bool {
    plugins().iter().any(|plugin| plugin.path == path)
}

/// Make the entry of the built-in plugin at `path`, or `None` if no built-in plugin has it.
pub(crate) fn load(path: &Path) -> Option<Result<PluginEntry, PluginError>> {
    let plugin = plugins().iter().find(|plugin| plugin.path == path)?;
    let text = CString::new(path.to_string_lossy().into_owned())
        .map_err(|_| PluginError::Load(format!("bad plugin path {}", path.display())));
    Some(text.and_then(|text| {
        (plugin.load)(&text).map_err(|e| PluginError::Load(format!("{}: {e}", path.display())))
    }))
}
