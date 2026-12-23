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
//! - `window` is the parent window of a plugin window, `run_loop` the timers and
//!   file descriptors of a plugin, `clap_gui` the window calls of CLAP.
//!
//! The crate uses `clack-host` for CLAP and the `vst3` bindings for VST3. The
//! `unsafe` code is the load of a plugin file (a plugin is foreign code that
//! Rust cannot check), the VST3 COM calls, the map of the shared memory of
//! a plugin process, the parent window that a plugin gets, and two calls of
//! system libraries (`poll` and the error handler of Xlib).

pub mod builtin;
pub mod catalog;
mod clap_gui;
mod clap_runner;
pub mod folders;
mod host;
pub mod isolation;
mod processor;
mod run_loop;
pub mod vst3;
mod window;

use std::path::Path;

use clack_host::prelude::PluginEntry;

pub use builtin::BuiltinPlugin;
pub use catalog::{Catalog, PluginInfo, SCAN_FLAG, ScanError, ScanProgress, Scanner};
pub use folders::PluginFolders;
pub use host::{Owner, OwnerChange, PluginHost, PluginStatus, PumpResult, SounderHost};
pub use isolation::{HostProgram, PLUGIN_HOST_FLAG, RemoteProcessor};
pub use processor::{BLOCK_FRAMES, ParamChange, ParamEdit, PluginProcessor, Role};
pub use window::Desktop;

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
    /// The window of the plugin did not open. The text tells why.
    #[error("{0}")]
    Window(String),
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
    #[cfg(target_os = "linux")]
    let entry = unsafe {
        use clack_host::entry::LibraryEntry;
        let bundle = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())
            .map_err(|e| PluginError::Load(e.to_string()))?;
        LibraryEntry::load_from_library(open_library(path)?)
            .and_then(|library| PluginEntry::load_from(library, &bundle))
    };
    #[cfg(not(target_os = "linux"))]
    let entry = unsafe { PluginEntry::load(path) };
    entry.map_err(|e| PluginError::Load(e.to_string()))
}

/// Open the library of a plugin and find all its functions now.
///
/// The standard way of `libloading` finds a function at its first call. A
/// graphics driver that the plugin loads for its window can bring a second copy
/// of a library that the plugin has inside (for example FreeType). The
/// plugin then gets some functions from one copy and some from the other, and
/// crashes. Other hosts also open plugins in this way.
///
/// # Safety
///
/// The library runs its initializers: see [`load_entry`].
#[cfg(target_os = "linux")]
pub(crate) unsafe fn open_library(path: &Path) -> Result<libloading::Library, PluginError> {
    use libloading::os::unix::{Library, RTLD_LOCAL, RTLD_NOW};
    // SAFETY: the caller takes the risk of the foreign code.
    unsafe { Library::open(Some(path), RTLD_NOW | RTLD_LOCAL) }
        .map(Into::into)
        .map_err(|e| PluginError::Load(format!("{}: {e}", path.display())))
}

/// Open the library of a plugin.
///
/// # Safety
///
/// The library runs its initializers: see [`load_entry`].
#[cfg(not(target_os = "linux"))]
pub(crate) unsafe fn open_library(path: &Path) -> Result<libloading::Library, PluginError> {
    // SAFETY: the caller takes the risk of the foreign code.
    unsafe { libloading::Library::new(path) }
        .map_err(|e| PluginError::Load(format!("{}: {e}", path.display())))
}
