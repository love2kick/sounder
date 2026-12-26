//! The VST3 side of the plugin host.
//!
//! - [`module`] loads a `.vst3` bundle or file and reads its classes. `library` has the
//!   part of the load that is different on each system.
//! - [`instance`] makes and starts the component and the controller of one
//!   plugin, reads its parameters and keeps its state.
//! - [`runner`] runs the plugin in the audio thread.
//! - `view` opens the window of the plugin, and `run_loop` calls its timers and
//!   file descriptors.
//! - `link` carries the parameter values between the controller and the processor.
//! - [`com`] has the COM objects that Sounder gives to the plugin.
//! - [`preset`] reads and writes `.vstpreset` files.
//!
//! The crate uses the COM bindings of the `vst3` crate. The `unsafe` code is
//! the load of the module and the COM calls into the plugin.

mod com;
pub(crate) mod instance;
#[cfg(not(target_os = "macos"))]
mod library;
#[cfg(target_os = "macos")]
#[path = "library_macos.rs"]
mod library;
mod link;
pub(crate) mod module;
pub mod preset;
mod run_loop;
pub(crate) mod runner;
mod view;

use std::path::Path;

pub(crate) use instance::Vst3Instance;
pub(crate) use module::{Module, cid_from_text};

use crate::PluginError;
use crate::catalog::PluginInfo;

/// The type of `GetPluginFactory`, which each module has.
type GetFactory = unsafe extern "system" fn() -> *mut ::vst3::Steinberg::IPluginFactory;

/// The file extension of VST3 modules.
pub const EXTENSION: &str = "vst3";

/// Tell if `path` is a VST3 module by its extension.
pub fn is_vst3(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}

/// Read the plugin descriptions of one VST3 module in this process.
///
/// # Errors
///
/// Gives an error if the module does not load.
pub fn scan_module(path: &Path) -> Result<Vec<PluginInfo>, PluginError> {
    Ok(Module::load(path)?.describe(path))
}

/// The type of the enums of the `vst3` crate: `i32` on Windows, `u32` on the
/// other systems.
type EnumValue = ::vst3::Steinberg::Vst::MediaTypes;

/// Give an enum value of the `vst3` crate for a signed field. The bits stay the same.
pub(crate) const fn signed(value: EnumValue) -> i32 {
    i32::from_ne_bytes(value.to_ne_bytes())
}

/// Give an enum value of the `vst3` crate for a field with flags. The bits stay the same.
pub(crate) const fn flags(value: EnumValue) -> u32 {
    u32::from_ne_bytes(value.to_ne_bytes())
}

/// The restart flags of a plugin that always need a new render graph: new
/// buses or a new I/O mode.
pub(crate) const RESTART_FLAGS: i32 = ::vst3::Steinberg::Vst::RestartFlags_::kIoChanged
    | ::vst3::Steinberg::Vst::RestartFlags_::kReloadComponent;

/// The restart flag of a new latency. Not each report needs a new graph.
pub(crate) const LATENCY_FLAG: i32 = ::vst3::Steinberg::Vst::RestartFlags_::kLatencyChanged;
