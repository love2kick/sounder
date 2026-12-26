//! The load of a VST3 module (a `.vst3` bundle or file) and its classes.

use std::path::Path;

use vst3::ComPtr;
use vst3::Steinberg::{
    IPluginFactory, IPluginFactory2, IPluginFactory2Trait, IPluginFactoryTrait, PClassInfo,
    PClassInfo2, PFactoryInfo, TUID, kResultOk,
};

use super::com::cstring;
use super::library::Library;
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
    library: Option<Library>,
}

// SAFETY: the factory is a COM object of the plugin. Sounder calls it only on
// the UI thread, but the module moves between threads inside the host, and
// the reference count of COM objects is thread safe (VST3 API). The functions
// of the system for a library or a bundle work on each thread.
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
        // SAFETY: a VST3 module is foreign code. Loading it runs its
        // initializers, and the entry function runs plugin code. Rust cannot
        // check this code: a broken plugin can crash the process. The scan
        // loads unknown files in a child process (see `catalog`).
        unsafe {
            let library = Library::open(path)?;
            let factory = library
                .factory()
                .and_then(|get_factory| {
                    ComPtr::from_raw(get_factory())
                        .ok_or_else(|| PluginError::Load("the plugin factory is missing".into()))
                })
                .inspect_err(|_| library.exit())?;
            tracing::debug!(classes = factory.countClasses(), "VST3 factory");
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
            unsafe { library.exit() };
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
