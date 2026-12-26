//! The library file of a VST3 module on Linux and Windows.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use super::GetFactory;
use crate::PluginError;

/// The open library of a module. Its entry function ran.
pub(super) struct Library(libloading::Library);

impl Library {
    /// Open the module `path` and call its entry function.
    ///
    /// # Errors
    ///
    /// Gives an error if the library does not load or its entry function fails.
    ///
    /// # Safety
    ///
    /// The module is foreign code, which Rust cannot check.
    pub(super) unsafe fn open(path: &Path) -> Result<Self, PluginError> {
        let binary = binary_path(path)?;
        tracing::debug!(path = %path.display(), binary = %binary.display(), "Load a VST3 module");
        // SAFETY: the caller takes the risk of the foreign code.
        unsafe {
            let library = crate::open_library(&binary)?;
            let (library, handle) = library_handle(library);
            enter(&library, handle)?;
            Ok(Self(library))
        }
    }

    /// Give the function that makes the plugin factory. It is valid while `self` lives.
    ///
    /// # Errors
    ///
    /// Gives an error if the library has no such function.
    pub(super) fn factory(&self) -> Result<GetFactory, PluginError> {
        // SAFETY: the function has this signature in the VST3 SDK.
        let function = unsafe { self.0.get::<GetFactory>(b"GetPluginFactory\0") };
        function
            .map(|function| *function)
            .map_err(|_| PluginError::Load("the file has no GetPluginFactory".into()))
    }

    /// Call the exit function of the module.
    ///
    /// # Safety
    ///
    /// No object of the module may be alive. Call it one time.
    pub(super) unsafe fn exit(&self) {
        // SAFETY: the entry function ran in `open`.
        unsafe { exit(&self.0) };
    }
}

/// Give the library file of a module: the binary inside a bundle folder, or
/// the file itself.
///
/// # Errors
///
/// Gives an error if a bundle has no binary for this system.
fn binary_path(path: &Path) -> Result<PathBuf, PluginError> {
    if !path.is_dir() {
        return Ok(path.to_owned());
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let arch = std::env::consts::ARCH;
    let binary = if cfg!(windows) {
        path.join(format!("Contents/{arch}-win"))
            .join(format!("{stem}.vst3"))
    } else {
        path.join(format!("Contents/{arch}-linux"))
            .join(format!("{stem}.so"))
    };
    if binary.is_file() {
        Ok(binary)
    } else {
        Err(PluginError::Load(format!(
            "the bundle has no binary for this system ({})",
            binary.display()
        )))
    }
}

/// Give the handle of an open library for its entry function.
#[cfg(target_os = "linux")]
fn library_handle(library: libloading::Library) -> (libloading::Library, *mut c_void) {
    use libloading::os::unix::Library;
    let handle = Library::from(library).into_raw();
    // SAFETY: the handle comes from `into_raw` and has one owner again.
    (unsafe { Library::from_raw(handle) }.into(), handle)
}

/// Give the handle of an open library: the entry functions of this system take none.
#[cfg(not(target_os = "linux"))]
fn library_handle(library: libloading::Library) -> (libloading::Library, *mut c_void) {
    (library, std::ptr::null_mut())
}

/// Call the entry function of the module for this system, if it has one.
///
/// # Safety
///
/// `library` must be a VST3 module.
unsafe fn enter(library: &libloading::Library, handle: *mut c_void) -> Result<(), PluginError> {
    let name: &[u8] = if cfg!(windows) {
        b"InitDll\0"
    } else {
        b"ModuleEntry\0"
    };
    // SAFETY: the caller gives a VST3 module. The entry functions have this
    // signature in the VST3 SDK. On Linux, the argument is the library handle:
    // many plugins find the pictures of their window with it.
    unsafe {
        if let Ok(entry) = library.get::<unsafe extern "system" fn(*mut c_void) -> bool>(name)
            && !entry(handle)
        {
            return Err(PluginError::Load("the module entry failed".into()));
        }
    }
    Ok(())
}

/// Call the exit function of the module for this system, if it has one.
///
/// # Safety
///
/// `library` must be a VST3 module whose entry function ran.
unsafe fn exit(library: &libloading::Library) {
    let name: &[u8] = if cfg!(windows) {
        b"ExitDll\0"
    } else {
        b"ModuleExit\0"
    };
    // SAFETY: the caller gives a VST3 module. The exit functions have this
    // signature in the VST3 SDK.
    unsafe {
        if let Ok(exit) = library.get::<unsafe extern "system" fn() -> bool>(name) {
            exit();
        }
    }
}
