//! Device presets: one file for each preset, in a folder for each device.
//!
//! - Factory presets come with Sounder: `presets/<ID>/` next to the
//!   program (the package) or in the source tree (see [`factory_root`]).
//! - User presets are in `presets/<ID>/` in the data folder.
//!
//! A preset file is a [`PluginPreset`] in RON. The ID of a plugin is its
//! plugin ID, and the state is the plugin state of the CLAP state extension.
//! A built-in device has the ID `builtin.<label>` (see [`builtin_id`]), and
//! its state is a text with one line `<parameter name> = <value>` for each
//! parameter (see [`encode_values`]).

use std::fs;
use std::path::{Path, PathBuf};

use sounder_core::file_name;
use sounder_dsp::effects::eq;
use sounder_dsp::param::ParamInfo;
use sounder_model::project_file::{change_rack_files, relative_path, resolve_path};
use sounder_model::{PRESET_EXTENSION, PluginPreset, TRACK_PRESET_EXTENSION};

/// The name of the preset folder.
const FOLDER: &str = "presets";

/// One preset in a preset list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetEntry {
    /// The preset name for people.
    pub name: String,
    /// The preset file.
    pub path: PathBuf,
    /// Tells if the preset comes with Sounder.
    pub factory: bool,
}

/// Give the folder of the user presets.
pub fn user_root() -> Option<PathBuf> {
    crate::settings::data_dir().map(|dir| dir.join(FOLDER))
}

/// Give the folder of the factory presets (see [`crate::program_folder::find`]).
pub fn factory_root() -> Option<PathBuf> {
    crate::program_folder::find(FOLDER, Path::is_dir)
}

/// The start of the preset ID of a built-in device.
const BUILTIN_PREFIX: &str = "builtin.";

/// Give the preset ID of a built-in device: `builtin.` and the label of its kind.
pub fn builtin_id(label: &str) -> String {
    format!("{BUILTIN_PREFIX}{label}")
}

/// Give the label of a built-in device from its preset ID, or `None` for a plugin ID.
pub fn builtin_label(id: &str) -> Option<&str> {
    id.strip_prefix(BUILTIN_PREFIX)
}

/// Make the state text of a built-in device: one line `<name> = <value>` for each parameter.
pub fn encode_values(params: &[ParamInfo], values: &[f32]) -> Vec<u8> {
    params
        .iter()
        .zip(values)
        .map(|(info, value)| format!("{} = {value}\n", info.name))
        .collect::<String>()
        .into_bytes()
}

/// The wavetable line of a Synth v2 preset is the line of the plugin states.
pub use sounder_synths::waves::{WAVES_WORD, decode_waves, encode_waves};

/// The first word of the state line of the voice route of a Synth v2 preset.
const ROUTE_WORD: &str = "route";

/// The version of the route line. A load ignores a line of another version.
const ROUTE_VERSION: u32 = 1;

/// Give the state line of the voice route `route` with its line end, or an
/// empty text for an empty route (the fixed flow).
pub fn encode_route(route: &sounder_core::route::RoutePatch) -> String {
    if route.is_empty() {
        return String::new();
    }
    // A route has only names and numbers: the RON text does not fail.
    let text = ron::to_string(route).unwrap_or_default();
    format!("{ROUTE_WORD} {ROUTE_VERSION} {text}\n")
}

/// Read the route line of a state text. A state without a line, with a
/// line of another version or with a bad line gives the fixed flow.
pub fn decode_route(state: &str) -> sounder_core::route::RoutePatch {
    state
        .lines()
        .find_map(|line| {
            let rest = line.strip_prefix(ROUTE_WORD)?.strip_prefix(' ')?;
            let (version, text) = rest.split_once(' ')?;
            (version.parse() == Ok(ROUTE_VERSION)).then_some(text)
        })
        .and_then(|text| ron::from_str::<sounder_core::route::RoutePatch>(text).ok())
        .map(sounder_core::route::RoutePatch::normalized)
        .unwrap_or_default()
}

/// The first word of the state line of the patch of a Sounder Patch preset.
const PATCH_WORD: &str = "patch";

/// The version of the patch line. A load ignores a line of another version.
/// The patch has its own format version inside.
const PATCH_VERSION: u32 = 1;

/// Give the state line of the patch `patch` with its line end.
pub fn encode_patch(patch: &sounder_patch::Patch) -> String {
    // A patch has only names, code text and numbers: the RON text does not fail.
    let text = ron::to_string(patch).unwrap_or_default();
    format!("{PATCH_WORD} {PATCH_VERSION} {text}\n")
}

/// Read the patch line of a state text, or `None` for a state without a
/// line, with a line of another version, with a bad line or with a patch of
/// a newer format.
pub fn decode_patch(state: &str) -> Option<sounder_patch::Patch> {
    state
        .lines()
        .find_map(|line| {
            let rest = line.strip_prefix(PATCH_WORD)?.strip_prefix(' ')?;
            let (version, text) = rest.split_once(' ')?;
            (version.parse() == Ok(PATCH_VERSION)).then_some(text)
        })
        .and_then(|text| sounder_patch::file::from_text(text).ok())
}

/// Read the state text of a built-in device into a full list of values.
///
/// A parameter that the text does not name gets its default value, so a
/// preset can list only the values that differ. Unknown names are skipped
/// (an older or newer Sounder can have other parameters). Each value is
/// clamped into its range.
///
/// # Errors
///
/// Gives a message if the text is not UTF-8 or a line has no number.
pub fn decode_values(params: &[ParamInfo], state: &[u8]) -> Result<Vec<f32>, String> {
    let defaults: Vec<f32> = params.iter().map(|info| info.default).collect();
    decode_values_over(params, &defaults, state)
}

/// Give the values of a preset state as [`decode_values`], but start from
/// `base` (a value of `base` that is missing gets the default).
///
/// # Errors
///
/// Gives a message if the text is not UTF-8 or a line has no number.
pub fn decode_values_over(
    params: &[ParamInfo],
    base: &[f32],
    state: &[u8],
) -> Result<Vec<f32>, String> {
    let text = std::str::from_utf8(state).map_err(|_| "The preset is not text.".to_owned())?;
    let mut values: Vec<f32> = params
        .iter()
        .enumerate()
        .map(|(index, info)| info.clamp(base.get(index).copied().unwrap_or(info.default)))
        .collect();
    // The kit line of a synth preset has the routes (see [`sounder_synths::kit`]),
    // the wavetable line has the tables (see [`encode_waves`]), the route
    // line the voice route (see [`encode_route`]), the patch line the patch
    // of a Sounder Patch (see [`encode_patch`]), the drum kit lines the kit
    // file or the samples of a drum machine (see [`crate::kit::preset_kit`]).
    let values_only = |line: &&str| {
        !line.is_empty()
            && !crate::kit::is_preset_kit_line(line)
            && !line.starts_with(sounder_synths::kit::KIT_WORD)
            && !line.starts_with(WAVES_WORD)
            && !line.starts_with(&format!("{ROUTE_WORD} "))
            && !line.starts_with(&format!("{PATCH_WORD} "))
    };
    for line in text.lines().map(str::trim).filter(values_only) {
        let (name, value) = line
            .rsplit_once('=')
            .ok_or_else(|| format!("The preset line `{line}` has no `=`."))?;
        let value: f32 = value
            .trim()
            .parse()
            .map_err(|_| format!("The preset line `{line}` has no number."))?;
        let name = name.trim();
        let index = params.iter().position(|info| info.name == name);
        if let Some(index) = index.or_else(|| eq::old_name(params, name)) {
            values[index] = params[index].clamp(value);
        }
    }
    Ok(values)
}

/// Give a folder name for a plugin ID: characters other than letters,
/// digits, `.`, `-` and `_` become `_`.
fn folder_name(plugin_id: &str) -> String {
    plugin_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// The folder of the track presets in a preset folder.
pub const TRACKS_FOLDER: &str = "tracks";

/// List the presets of a plugin: factory presets first, then user presets, each sorted by name.
pub fn list(plugin_id: &str, factory: Option<&Path>, user: Option<&Path>) -> Vec<PresetEntry> {
    list_folder(&folder_name(plugin_id), PRESET_EXTENSION, factory, user)
}

/// List the track presets: factory presets first, then user presets, each sorted by name.
pub fn list_tracks(factory: Option<&Path>, user: Option<&Path>) -> Vec<PresetEntry> {
    list_folder(TRACKS_FOLDER, TRACK_PRESET_EXTENSION, factory, user)
}

/// List the files with `extension` in `folder` of the two preset roots.
fn list_folder(
    folder: &str,
    extension: &str,
    factory: Option<&Path>,
    user: Option<&Path>,
) -> Vec<PresetEntry> {
    let mut entries = Vec::new();
    let roots = factory
        .map(|root| (root, true))
        .into_iter()
        .chain(user.map(|root| (root, false)));
    for (root, is_factory) in roots {
        let Ok(files) = fs::read_dir(root.join(folder)) else {
            continue;
        };
        let mut found: Vec<PresetEntry> = files
            .flatten()
            .map(|file| file.path())
            .filter(|path| path.extension().is_some_and(|e| e == extension))
            .filter_map(|path| {
                let name = path.file_stem()?.to_string_lossy().into_owned();
                Some(PresetEntry {
                    name,
                    path,
                    factory: is_factory,
                })
            })
            .collect();
        found.sort_by_key(|entry| entry.name.to_lowercase());
        entries.extend(found);
    }
    entries
}

/// Read a preset file.
///
/// # Errors
///
/// Gives a message if the file cannot be read or is not a preset.
///
/// The sample files of the state (the zones of Workstation) get full paths:
/// a relative path is in the folder of the preset file.
pub fn read(path: &Path) -> Result<PluginPreset, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("Cannot read the preset {}: {e}.", path.display()))?;
    let mut preset = PluginPreset::from_ron(&text)
        .map_err(|e| format!("The file {} is not a preset: {e}.", path.display()))?;
    let folder = path.parent();
    // A sound of an old installation can be gone: this program has the same sound.
    let find = |file: &Path| crate::program_folder::present(&resolve_path(file, folder));
    preset.state = preset_paths(preset.state, find);
    if let Some(rack) = &mut preset.rack {
        change_rack_files(rack, &find);
    }
    Ok(preset)
}

/// Give `state` with its sample file paths changed by `change`: the zones
/// (see [`sounder_core::zones::map_state_paths`]) and the drum kit lines
/// (see [`crate::kit::map_preset_kit_paths`]).
fn preset_paths(state: Option<Vec<u8>>, change: impl Fn(&Path) -> PathBuf) -> Option<Vec<u8>> {
    let state = state?;
    let state = sounder_core::zones::map_state_paths(&state, &change).unwrap_or(state);
    let kit = std::str::from_utf8(&state)
        .ok()
        .and_then(|text| crate::kit::map_preset_kit_paths(text, &change));
    Some(kit.map_or(state, String::into_bytes))
}

/// Write a preset into the user folder `root`. A preset with the same name is replaced.
///
/// # Errors
///
/// Gives a message if the name is empty or the file cannot be written.
pub fn save(root: &Path, preset: &PluginPreset) -> Result<PathBuf, String> {
    let name = preset.name.trim();
    if name.is_empty() || name.contains(['/', '\\']) {
        return Err("Give the preset a name without / and \\.".into());
    }
    file_name::check(name, cfg!(windows))?;
    let folder = root.join(folder_name(&preset.plugin_id));
    fs::create_dir_all(&folder)
        .map_err(|e| format!("Cannot make the folder {}: {e}.", folder.display()))?;
    let path = folder.join(format!("{name}.{PRESET_EXTENSION}"));
    // The sample files of the state get paths relative to the preset folder (D96).
    let preset = PluginPreset {
        state: preset_paths(preset.state.clone(), |file| {
            relative_path(file, Some(&folder))
        }),
        ..preset.clone()
    };
    let text = preset
        .to_ron()
        .map_err(|e| format!("Cannot write the preset: {e}."))?;
    fs::write(&path, text).map_err(|e| format!("Cannot write {}: {e}.", path.display()))?;
    Ok(path)
}

/// The file of the descriptions of the factory presets in the factory folder.
pub const DESCRIPTIONS_FILE: &str = "descriptions.json";

/// The description and the extra tags of one factory preset.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Described {
    /// The sound or the effect in one or two sentences.
    pub description: String,
    /// Words for the search, in addition to the tags of the preset file.
    #[serde(default)]
    pub tags: Vec<String>,
}

/// The descriptions of the factory presets: the key is `<folder>/<name>`,
/// for example `builtin.synth2/Kick` (see [`description_key`]).
pub type Descriptions = std::collections::BTreeMap<String, Described>;

/// Give the key of a preset file in [`Descriptions`]: the folder name and the file name.
pub fn description_key(path: &Path) -> Option<String> {
    let name = path.file_stem()?.to_string_lossy();
    let folder = path.parent()?.file_name()?.to_string_lossy();
    Some(format!("{folder}/{name}"))
}

/// Give the descriptions of the factory presets, read one time from the
/// factory folder. A missing or broken file gives no descriptions.
pub fn descriptions() -> &'static Descriptions {
    static DESCRIPTIONS: std::sync::OnceLock<Descriptions> = std::sync::OnceLock::new();
    DESCRIPTIONS.get_or_init(|| {
        factory_root()
            .and_then(|root| fs::read_to_string(root.join(DESCRIPTIONS_FILE)).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    })
}

/// Give the description of a factory preset file, or `None`.
pub fn description(path: &Path) -> Option<String> {
    let key = description_key(path)?;
    descriptions()
        .get(&key)
        .map(|d| d.description.clone())
        .filter(|d| !d.is_empty())
}

/// The categories of the synth presets, in the order of the preset menus.
pub const CATEGORIES: [&str; 13] = [
    "init", "bass", "lead", "pad", "keys", "pluck", "arp", "bell", "brass", "strings", "drone",
    "fx", "drums",
];

/// Give the category of a preset: the first of its tags (see [`all_tags`])
/// that is one of [`CATEGORIES`], or `None`.
pub fn category(tags: &[String]) -> Option<&'static str> {
    tags.iter()
        .find_map(|tag| CATEGORIES.iter().find(|c| **c == tag.as_str()))
        .copied()
}

/// Give the tags of a preset: the tags of the file, then the extra tags of
/// its description that the file does not have.
pub fn all_tags(path: &Path, file_tags: Vec<String>) -> Vec<String> {
    let mut tags = file_tags;
    if let Some(described) = description_key(path).and_then(|key| descriptions().get(&key)) {
        for tag in &described.tags {
            if !tags.contains(tag) {
                tags.push(tag.clone());
            }
        }
    }
    tags
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> sounder_test_dir::TestDir {
        sounder_test_dir::TestDir::new(&format!("presets-{name}"))
    }

    fn preset(name: &str) -> PluginPreset {
        PluginPreset {
            plugin_id: "org.example/synth".into(),
            name: name.into(),
            state: Some(name.as_bytes().to_vec()),
            rack: None,
            tags: Vec::new(),
        }
    }

    #[test]
    fn save_list_and_read() {
        let user = temp_root("user");
        let factory = temp_root("factory");
        save(&factory, &preset("Bass")).unwrap();
        save(&user, &preset("b mine")).unwrap();
        let path = save(&user, &preset("A mine")).unwrap();
        assert!(path.starts_with(user.join("org.example_synth")));
        let list = list("org.example/synth", Some(&factory), Some(&user));
        let names: Vec<(&str, bool)> = list.iter().map(|e| (e.name.as_str(), e.factory)).collect();
        assert_eq!(
            names,
            [("Bass", true), ("A mine", false), ("b mine", false)]
        );
        assert_eq!(read(&list[1].path).unwrap(), preset("A mine"));
        assert!(super::list("other", Some(&factory), Some(&user)).is_empty());
    }

    #[test]
    fn a_rack_preset_finds_the_impulse_of_a_deleted_installation() {
        let user = temp_root("old-impulse");
        let device = sounder_model::DeviceModel {
            old_ranges: false,
            modulation: Vec::new(),
            modulator: None,
            sidechain: None,
            id: sounder_model::DeviceId(1),
            kind: sounder_model::DeviceKind::Convolution,
            params: Vec::new(),
            bypass: false,
            plugin: None,
            rack: None,
            impulse: Some(user.join("sounder-0.6.2/impulses/Hall.wav")),
            patch: None,
        };
        let mut chain = sounder_model::RackChain::new("space");
        chain.devices.push(device);
        let rack = sounder_model::RackModel {
            chains: vec![chain],
            ..Default::default()
        };
        let old = PluginPreset {
            rack: Some(rack),
            ..preset("Space")
        };
        let read = read(&save(&user, &old).unwrap()).unwrap();
        let found = read.rack.unwrap().chains[0].devices[0].impulse.clone();
        assert_eq!(
            found,
            crate::impulses::find_dir().map(|dir| dir.join("Hall.wav"))
        );
    }

    #[test]
    fn bad_names_and_files() {
        let user = temp_root("bad");
        assert!(save(&user, &preset("  ")).is_err());
        assert!(save(&user, &preset("a/b")).is_err());
        fs::create_dir_all(&user).unwrap();
        let file = user.join("broken.sounderpreset");
        fs::write(&file, "not ron").unwrap();
        assert!(read(&file).is_err());
    }

    #[test]
    fn values_round_trip_and_missing_names_get_defaults() {
        let params = sounder_dsp::effects::reverb::PARAMS;
        let values: Vec<f32> = params.iter().map(|info| info.max).collect();
        let text = encode_values(&params, &values);
        assert_eq!(decode_values(&params, &text).unwrap(), values);
        let partial = decode_values(&params, b"Size = 0.25\nUnknown = 3\nMix = 9\n").unwrap();
        assert_eq!(partial[0], 0.25);
        assert_eq!(partial[1], params[1].default);
        // Clamped into the range.
        assert_eq!(partial[4], params[4].max);
        assert!(decode_values(&params, b"Size 0.25").is_err());
        assert!(decode_values(&params, b"Size = loud").is_err());
        assert_eq!(builtin_label(&builtin_id("eq")), Some("eq"));
        assert_eq!(builtin_label("org.sounder.mono"), None);
    }

    /// A preset of an EQ from before the free points loads with its old names
    /// and gets the four points of the old bands.
    #[test]
    fn an_old_eq_preset_loads_with_the_old_names() {
        let old = b"Low gain = -12\nHigh gain = 3\nMid 1 Q = 2\nHigh freq = 10000\n";
        let values = decode_values(&eq::PARAMS, old).unwrap();
        let mut expected = sounder_dsp::param::defaults(&eq::PARAMS);
        expected[eq::POINT[0].gain] = -12.0;
        expected[eq::POINT[1].q] = 2.0;
        expected[eq::POINT[3].freq] = 10_000.0;
        expected[eq::POINT[3].gain] = 3.0;
        assert_eq!(values, expected);
    }

    #[test]
    fn source_tree_has_factory_presets_of_sketch() {
        let root = factory_root();
        assert!(!list("org.sounder.sketch", root.as_deref(), None).is_empty());
    }
}
