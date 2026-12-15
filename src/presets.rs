//! Plugin presets: one file for each preset, in a folder for each plugin ID.
//!
//! - Factory presets come with Sounder: `presets/<plugin ID>/` next to the
//!   program (the package) or in the source tree (see [`factory_root`]).
//! - User presets are in `presets/<plugin ID>/` in the data folder.
//!
//! A preset file is a [`PluginPreset`] in RON. The state is the plugin state
//! of the CLAP state extension, so presets work for all plugins with that extension.

use std::fs;
use std::path::{Path, PathBuf};

use sounder_model::{PRESET_EXTENSION, PluginPreset};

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

/// Give the folder of the factory presets: the first that exists of
/// `presets` next to the program, two folders up from the program
/// (`target/release`) and in the source tree of this build.
pub fn factory_root() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        candidates.push(dir.join(FOLDER));
        if let Some(root) = dir.parent().and_then(Path::parent) {
            candidates.push(root.join(FOLDER));
        }
    }
    candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join(FOLDER));
    candidates.into_iter().find(|dir| dir.is_dir())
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

/// List the presets of a plugin: factory presets first, then user presets, each sorted by name.
pub fn list(plugin_id: &str, factory: Option<&Path>, user: Option<&Path>) -> Vec<PresetEntry> {
    let folder = folder_name(plugin_id);
    let mut entries = Vec::new();
    let roots = factory
        .map(|root| (root, true))
        .into_iter()
        .chain(user.map(|root| (root, false)));
    for (root, is_factory) in roots {
        let Ok(files) = fs::read_dir(root.join(&folder)) else {
            continue;
        };
        let mut found: Vec<PresetEntry> = files
            .flatten()
            .map(|file| file.path())
            .filter(|path| path.extension().is_some_and(|e| e == PRESET_EXTENSION))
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
pub fn read(path: &Path) -> Result<PluginPreset, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("Cannot read the preset {}: {e}.", path.display()))?;
    PluginPreset::from_ron(&text)
        .map_err(|e| format!("The file {} is not a preset: {e}.", path.display()))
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
    let folder = root.join(folder_name(&preset.plugin_id));
    fs::create_dir_all(&folder)
        .map_err(|e| format!("Cannot make the folder {}: {e}.", folder.display()))?;
    let path = folder.join(format!("{name}.{PRESET_EXTENSION}"));
    let text = preset
        .to_ron()
        .map_err(|e| format!("Cannot write the preset: {e}."))?;
    fs::write(&path, text).map_err(|e| format!("Cannot write {}: {e}.", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("sounder-test-presets-{name}"));
        let _ = fs::remove_dir_all(&root);
        root
    }

    fn preset(name: &str) -> PluginPreset {
        PluginPreset {
            plugin_id: "org.example/synth".into(),
            name: name.into(),
            state: Some(name.as_bytes().to_vec()),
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
    fn source_tree_has_factory_presets_of_sketch() {
        let root = factory_root();
        assert!(!list("org.sounder.sketch", root.as_deref(), None).is_empty());
    }
}
