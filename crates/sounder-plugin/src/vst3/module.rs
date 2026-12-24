//! The load of a VST3 module (a `.vst3` bundle or file) and its classes.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use vst3::ComPtr;
use vst3::Steinberg::{
    IPluginFactory, IPluginFactory2, IPluginFactory2Trait, IPluginFactoryTrait, PClassInfo,
    PClassInfo2, PFactoryInfo, TUID, kResultOk,
};

use super::com::cstring;
use crate::PluginError;
use crate::catalog::PluginInfo;
use sounder_model::PluginFormat;

/// The class category of an audio processor component.
const AUDIO_MODULE_CLASS: &str = "Audio Module Class";

/// A loaded VST3 module: the library and its plugin factory.
///
/// The module calls the exit function of the library when it is dropped.
/// Each instance keeps its module alive (an `Arc`).
pub(crate) struct Module {
    /// The factory. It is `None` only in `drop`.
    factory: Option<ComPtr<IPluginFactory>>,
    library: Option<libloading::Library>,
}

// SAFETY: the factory is a COM object of the plugin. Sounder calls it only on
// the UI thread, but the module moves between threads inside the host, and
// the reference count of COM objects is thread safe (VST3 API).
unsafe impl Send for Module {}
// SAFETY: see `Send`. Shared references only read the factory pointer.
unsafe impl Sync for Module {}

impl Module {
    /// Load the module at `path`: a `.vst3` bundle folder or a `.vst3` file.
    ///
    /// # Errors
    ///
    /// Gives an error if the library does not load, its entry function
    /// fails, or it has no plugin factory.
    pub(crate) fn load(path: &Path) -> Result<Self, PluginError> {
        let binary = binary_path(path)?;
        // SAFETY: a VST3 module is foreign code. Loading it runs its
        // initializers, and the entry function runs plugin code. Rust cannot
        // check this code: a broken plugin can crash the process. The scan
        // loads unknown files in a child process (see `catalog`).
        unsafe {
            let library = crate::open_library(&binary)?;
            let (library, handle) = library_handle(library);
            enter(&library, handle)?;
            let get_factory = library
                .get::<unsafe extern "system" fn() -> *mut IPluginFactory>(b"GetPluginFactory\0")
                .map_err(|_| PluginError::Load("the file has no GetPluginFactory".into()))?;
            let Some(factory) = ComPtr::from_raw(get_factory()) else {
                exit(&library);
                return Err(PluginError::Load("the plugin factory is missing".into()));
            };
            Ok(Self {
                factory: Some(factory),
                library: Some(library),
            })
        }
    }

    /// The plugin factory.
    pub(crate) fn factory(&self) -> &ComPtr<IPluginFactory> {
        self.factory
            .as_ref()
            .expect("the factory lives until the module is dropped")
    }

    /// Describe the audio processor classes of the module. `path` is the
    /// module path for the catalog.
    pub(crate) fn describe(&self, path: &Path) -> Vec<PluginInfo> {
        let factory = self.factory();
        let factory2 = factory.cast::<IPluginFactory2>();
        // SAFETY: the factory is a valid COM object, the info structs are
        // plain C structs that the plugin fills.
        unsafe {
            let mut factory_info: PFactoryInfo = std::mem::zeroed();
            let factory_vendor = if factory.getFactoryInfo(&mut factory_info) == kResultOk {
                cstring(&factory_info.vendor)
            } else {
                String::new()
            };
            (0..factory.countClasses())
                .filter_map(|index| {
                    let mut info2: PClassInfo2 = std::mem::zeroed();
                    if let Some(factory2) = &factory2
                        && factory2.getClassInfo2(index, &mut info2) == kResultOk
                    {
                        if cstring(&info2.category) != AUDIO_MODULE_CLASS {
                            return None;
                        }
                        let vendor = cstring(&info2.vendor);
                        return Some(class_info(
                            path,
                            &info2.cid,
                            cstring(&info2.name),
                            if vendor.is_empty() {
                                factory_vendor.clone()
                            } else {
                                vendor
                            },
                            cstring(&info2.version),
                            &cstring(&info2.subCategories),
                        ));
                    }
                    let mut info: PClassInfo = std::mem::zeroed();
                    if factory.getClassInfo(index, &mut info) != kResultOk
                        || cstring(&info.category) != AUDIO_MODULE_CLASS
                    {
                        return None;
                    }
                    Some(class_info(
                        path,
                        &info.cid,
                        cstring(&info.name),
                        factory_vendor.clone(),
                        String::new(),
                        "",
                    ))
                })
                .collect()
        }
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        // The factory is released before the exit function of the library.
        drop(self.factory.take());
        if let Some(library) = self.library.take() {
            // SAFETY: no object of the module is alive: each instance keeps
            // the module, and the factory is released above.
            unsafe { exit(&library) };
        }
    }
}

/// Make the catalog entry of one class.
fn class_info(
    path: &Path,
    cid: &TUID,
    name: String,
    vendor: String,
    version: String,
    sub_categories: &str,
) -> PluginInfo {
    let words: Vec<String> = sub_categories
        .split('|')
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let mut features = words.clone();
    if !words.iter().any(|w| w == "instrument") {
        features.push("audio-effect".into());
    }
    PluginInfo {
        id: cid_text(cid),
        name,
        vendor,
        version,
        path: path.to_owned(),
        features,
        format: PluginFormat::Vst3,
    }
}

/// The byte of a class ID for each byte of its text. The memory of Windows has
/// the layout of a COM GUID: the first three fields have the low byte first.
/// The text is the same on each system, so a project finds its plugins.
const TEXT_ORDER: [usize; 16] = if cfg!(windows) {
    [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15]
} else {
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]
};

/// Give the class ID as 32 hexadecimal digits, as in `.vstpreset` files.
pub(crate) fn cid_text(cid: &TUID) -> String {
    TEXT_ORDER
        .iter()
        .map(|index| format!("{:02X}", cid[*index] as u8))
        .collect()
}

/// Read a class ID from 32 hexadecimal digits.
pub(crate) fn cid_from_text(text: &str) -> Option<TUID> {
    if text.len() != 32 || !text.is_ascii() {
        return None;
    }
    let mut cid: TUID = [0; 16];
    for (index, place) in TEXT_ORDER.into_iter().enumerate() {
        cid[place] = u8::from_str_radix(&text[2 * index..2 * index + 2], 16).ok()? as _;
    }
    Some(cid)
}

/// Give the library file of a module: the binary inside a bundle folder, or
/// the file itself.
///
/// # Errors
///
/// Gives an error if a bundle has no binary for this system.
pub(crate) fn binary_path(path: &Path) -> Result<PathBuf, PluginError> {
    if !path.is_dir() {
        return Ok(path.to_owned());
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let arch = std::env::consts::ARCH;
    let binary = if cfg!(target_os = "macos") {
        path.join("Contents/MacOS").join(&stem)
    } else if cfg!(windows) {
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
    if cfg!(target_os = "macos") {
        // `bundleEntry` needs a CFBundle reference: not done yet.
        return Err(PluginError::Load(
            "VST3 on macOS is not supported yet".into(),
        ));
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_id_text_round_trips() {
        let cid = vst3::uid(0x0011_2233, 0x4455_6677, 0x8899_AABB, 0xCCDD_EEFF);
        let text = cid_text(&cid);
        assert_eq!(text, "00112233445566778899AABBCCDDEEFF");
        assert_eq!(cid_from_text(&text), Some(cid));
        assert_eq!(cid_from_text("xyz"), None);
    }

    #[test]
    fn instrument_sub_category_sets_the_instrument_feature() {
        let cid: TUID = [1; 16];
        let path = Path::new("/a.vst3");
        let synth = class_info(
            path,
            &cid,
            "S".into(),
            String::new(),
            String::new(),
            "Instrument|Synth",
        );
        assert!(synth.is_instrument());
        let fx = class_info(
            path,
            &cid,
            "F".into(),
            String::new(),
            String::new(),
            "Fx|Delay",
        );
        assert!(!fx.is_instrument());
        assert!(fx.features.contains(&"audio-effect".to_owned()));
    }
}
