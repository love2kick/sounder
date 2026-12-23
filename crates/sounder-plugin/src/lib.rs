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
//!   file descriptors of a plugin, `clap_gui` the window calls of CLAP and
//!   `vst3::view` the window calls of VST3.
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

/// Make the command for a process that runs the code of plugins.
///
/// The process gets its own process group. Glitch 2 sends `SIGKILL` to its full
/// group if it finds no X display: Sounder and its terminal must not be in it.
pub(crate) fn plugin_command(program: &Path) -> std::process::Command {
    let command = std::process::Command::new(program);
    #[cfg(unix)]
    let command = {
        let mut command = command;
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        command
    };
    command
}

/// Open the library of a plugin and find all its functions now.
///
/// The standard way of `libloading` finds a function at its first call. A
/// graphics driver that the plugin loads for its window can bring a second copy
/// of a library that the plugin has inside (for example FreeType). The
/// plugin then gets some functions from one copy and some from the other, and
/// crashes. Other hosts also open plugins in this way.
///
/// A plugin can have an optional function that this system does not have. It
/// opens in the standard way then, with a warning in the log.
///
/// # Safety
///
/// The library runs its initializers: see [`load_entry`].
#[cfg(target_os = "linux")]
pub(crate) unsafe fn open_library(path: &Path) -> Result<libloading::Library, PluginError> {
    use libloading::os::unix::{Library, RTLD_LAZY, RTLD_LOCAL, RTLD_NOW};
    // SAFETY: the caller takes the risk of the foreign code.
    let open = |mode| unsafe { Library::open(Some(path), mode | RTLD_LOCAL) };
    open(RTLD_NOW)
        .or_else(|error| {
            if !error.to_string().contains("undefined symbol") {
                return Err(error);
            }
            tracing::warn!(%error, path = %path.display(), "A plugin library misses a function");
            open(RTLD_LAZY)
        })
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

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::process::Command;

    use super::{open_library, plugin_command};

    #[test]
    fn a_plugin_process_has_its_own_group() {
        let output = plugin_command("sh".as_ref())
            .args(["-c", "echo $$; ps -o pgid= -p $$"])
            .output()
            .expect("the shell runs");
        let text = String::from_utf8_lossy(&output.stdout);
        let ids: Vec<&str> = text.split_whitespace().collect();
        assert_eq!(ids.len(), 2, "{text}");
        assert_eq!(ids[0], ids[1], "the process leads its group");
    }

    /// Some plugins have an optional function that this system does not have.
    #[test]
    fn a_library_with_a_missing_function_opens() {
        let folder = std::env::temp_dir().join(format!("sounder-missing-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a folder for the test");
        let (code, library) = (folder.join("missing.c"), folder.join("missing.so"));
        let text = "int sounder_no_such_function(void);\n\
                    int works(void) { return 7; }\n\
                    int fails(void) { return sounder_no_such_function(); }\n";
        std::fs::write(&code, text).expect("the code file");
        let made = Command::new("cc")
            .args(["-shared", "-fPIC", "-o"])
            .args([&library, &code])
            .status();
        if !made.is_ok_and(|status| status.success()) {
            eprintln!("SKIPPED: this test needs a C compiler (`cc`).");
            return;
        }
        // SAFETY: the library of this test runs no code when it loads.
        let opened = unsafe { open_library(&library) }.expect("the library opens");
        // SAFETY: the type of the function in the code above.
        let works = unsafe { opened.get::<extern "C" fn() -> i32>(b"works") };
        assert_eq!(works.expect("the function is there")(), 7);
        // SAFETY: no library is there, so no code runs.
        assert!(unsafe { open_library(&folder.join("none.so")) }.is_err());
        let _ = std::fs::remove_dir_all(folder);
    }
}
