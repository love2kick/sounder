//! The bundle of a VST3 module on macOS.

use std::ffi::c_void;
use std::path::Path;
use std::ptr::NonNull;

use super::GetFactory;
use crate::PluginError;
use crate::bundle::Bundle;

/// The type of `bundleEntry` in the VST3 SDK. The argument is a `CFBundleRef`.
type BundleEntry = unsafe extern "system" fn(*mut c_void) -> bool;

/// The type of `bundleExit` in the VST3 SDK.
type BundleExit = unsafe extern "system" fn() -> bool;

/// The open bundle of a module. Its entry function ran.
///
/// The end of the module releases the bundle. The code stays in the process (see
/// [`Bundle::load`]).
pub(super) struct Library(Bundle);

impl Library {
    /// Open the module `path` and call its entry function.
    ///
    /// # Errors
    ///
    /// Gives an error if `path` is no bundle for this computer, if its binary does not load,
    /// or if its entry function fails.
    ///
    /// # Safety
    ///
    /// The module is foreign code, which Rust cannot check.
    pub(super) unsafe fn open(path: &Path) -> Result<Self, PluginError> {
        let bundle = Bundle::open(path)?;
        // SAFETY: the caller takes the risk of the foreign code.
        unsafe { bundle.load()? };
        if let Some(entry) = bundle.function("bundleEntry") {
            // SAFETY: the function has this type in the VST3 SDK. The bundle is valid during
            // the call. A plugin that keeps it takes its own reference.
            let entered = unsafe {
                let entry = std::mem::transmute::<NonNull<c_void>, BundleEntry>(entry);
                entry(bundle.as_ptr())
            };
            tracing::debug!(entered, "VST3 bundleEntry");
            if !entered {
                return Err(PluginError::Load("the module entry failed".into()));
            }
        }
        Ok(Self(bundle))
    }

    /// Give the function that makes the plugin factory. It is valid while `self` lives.
    ///
    /// # Errors
    ///
    /// Gives an error if the bundle has no such function.
    pub(super) fn factory(&self) -> Result<GetFactory, PluginError> {
        let function = (self.0)
            .function("GetPluginFactory")
            .ok_or_else(|| PluginError::Load("the file has no GetPluginFactory".into()))?;
        // SAFETY: the function has this type in the VST3 SDK.
        Ok(unsafe { std::mem::transmute::<NonNull<c_void>, GetFactory>(function) })
    }

    /// Call the exit function of the module.
    ///
    /// # Safety
    ///
    /// No object of the module may be alive. Call it one time.
    pub(super) unsafe fn exit(&self) {
        if let Some(exit) = self.0.function("bundleExit") {
            // SAFETY: the function has this type in the VST3 SDK, and `bundleEntry` ran.
            let left = unsafe { std::mem::transmute::<NonNull<c_void>, BundleExit>(exit)() };
            tracing::debug!(left, "VST3 bundleExit");
        }
    }
}
