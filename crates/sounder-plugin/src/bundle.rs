//! The bundle folder of a plugin on macOS (`CFBundle`).
//!
//! The file `Contents/Info.plist` names the binary (`CFBundleExecutable`). The system reads
//! it, as XML and in the binary form. The scan, the program and the plugin process find and
//! check a binary with the same functions.

use std::ffi::c_void;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

use objc2_core_foundation::{CFBundle, CFError, CFRetained, CFString, CFURL};

use crate::PluginError;
use crate::macho::{Cpu, processors, wrong_processor};

/// The number of bytes from the start of a binary that have the list of its processors.
const HEADER_BYTES: usize = 1024;

/// An open bundle.
pub(crate) struct Bundle {
    bundle: CFRetained<CFBundle>,
    binary: PathBuf,
}

impl Bundle {
    /// Open the bundle folder `path` and check its binary. No plugin code runs.
    ///
    /// # Errors
    ///
    /// Gives an error if `path` is no bundle, or if it has no binary for this computer.
    pub(crate) fn open(path: &Path) -> Result<Self, PluginError> {
        let bundle = CFURL::from_directory_path(path)
            .and_then(|url| CFBundle::new(None, Some(&url)))
            .ok_or_else(|| PluginError::Load("the folder is no plugin bundle".into()))?;
        let key = CFString::from_static_str("CFBundleExecutable");
        let name = bundle.value_for_info_dictionary_key(Some(&key));
        let name = name.and_then(|name| name.downcast::<CFString>().ok());
        let name = name.map(|name| name.to_string());
        let binary = bundle.executable_url().and_then(|url| url.to_file_path());
        tracing::debug!(path = %path.display(), ?name, ?binary, "Plugin bundle");
        let Some(binary) = binary.filter(|binary| binary.is_file()) else {
            return Err(PluginError::Load(match name {
                Some(name) => format!("the bundle has no binary Contents/MacOS/{name}"),
                None => "the bundle has no binary: Contents/Info.plist does not name one".into(),
            }));
        };
        check_processor(&binary)?;
        Ok(Self { bundle, binary })
    }

    /// The file with the code.
    pub(crate) fn binary(&self) -> &Path {
        &self.binary
    }

    /// The `CFBundleRef` for the plugin. It is valid while `self` lives.
    pub(crate) fn as_ptr(&self) -> *mut c_void {
        CFRetained::as_ptr(&self.bundle).as_ptr().cast()
    }

    /// Load the binary. Its code stays in the process, as in
    /// [`open_library`](crate::open_library).
    ///
    /// # Errors
    ///
    /// Gives an error with the text of the system if the binary does not load.
    ///
    /// # Safety
    ///
    /// The binary runs its initializers: see [`load_entry`](crate::load_entry).
    pub(crate) unsafe fn load(&self) -> Result<(), PluginError> {
        let mut error: *mut CFError = std::ptr::null_mut();
        // SAFETY: a valid place for the error. The caller takes the risk of the foreign code.
        let loaded = unsafe { self.bundle.load_executable_and_return_error(&mut error) };
        // SAFETY: the system gives the error with one reference for the caller, or null.
        let error = NonNull::new(error).map(|error| unsafe { CFRetained::from_raw(error) });
        tracing::debug!(loaded, ?error, "Load of the plugin binary");
        if loaded {
            // The end of the bundle would remove the code. This call keeps it.
            // SAFETY: the initializers ran already.
            return unsafe { crate::open_library(&self.binary) }.map(drop);
        }
        let text = error.and_then(|error| error.description());
        Err(PluginError::Load(text.map_or_else(
            || format!("{} does not load", self.binary.display()),
            |text| text.to_string(),
        )))
    }

    /// Give the address of the function `name` in the loaded binary.
    pub(crate) fn function(&self, name: &'static str) -> Option<NonNull<c_void>> {
        let function = self
            .bundle
            .function_pointer_for_name(Some(&CFString::from_static_str(name)));
        tracing::debug!(name, found = !function.is_null(), "Function of the plugin");
        NonNull::new(function)
    }
}

/// Check that the plugin binary `path` has code for this computer. A file that is no Mach-O
/// file passes: the load then gives the error.
///
/// # Errors
///
/// Gives an error if the file has only code for another processor, or cannot be read.
pub(crate) fn check_processor(path: &Path) -> Result<(), PluginError> {
    let mut header = Vec::with_capacity(HEADER_BYTES);
    File::open(path)
        .and_then(|file| file.take(HEADER_BYTES as u64).read_to_end(&mut header))
        .map_err(|error| PluginError::Load(format!("{}: {error}", path.display())))?;
    let found = processors(&header);
    tracing::debug!(binary = %path.display(), ?found, own = ?Cpu::OWN, "Processors of the plugin");
    match found.and_then(|found| wrong_processor(&found, Cpu::OWN)) {
        Some(text) => Err(PluginError::Load(text)),
        None => Ok(()),
    }
}
