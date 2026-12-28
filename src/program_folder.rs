//! The folders that come with the program: `demo`, `presets`, `impulses` and `plugins`.

use std::path::{Component, Path, PathBuf};

/// The source tree of this build. `None` in a package, where `scripts/package.sh`
/// sets `SOUNDER_PACKAGE`: a package must not name a folder of the computer that built it.
const SOURCE_TREE: Option<&str> = match option_env!("SOUNDER_PACKAGE") {
    Some(_) => None,
    None => Some(env!("CARGO_MANIFEST_DIR")),
};

/// The folders with sounds and presets that a project or a preset can use.
const FOLDERS: [&str; 4] = ["demo", "impulses", "presets", "plugins"];

/// The file that `scripts/install-desktop.sh` puts into the folder of the installation.
/// The script deletes only a folder with this file.
const INSTALLED_MARK: &str = "INSTALLED_BY_SOUNDER.txt";

/// The link to the version in use next to the folder of each installed version
/// (`scripts/install-desktop.sh`).
const CURRENT_VERSION: &str = "current";

/// Find the folder `name` of the program for which `is_right` is true.
///
/// Sounder looks next to the program, in `Resources` of a macOS bundle, two
/// folders up from the program (`target/release` in the source tree), and in
/// the source tree of this build (not in a package). An installed program gives the path
/// through the link `current`: this path stays the same after an update.
pub fn find(name: &str, is_right: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let program = std::env::current_exe().ok();
    candidates(program.as_deref(), name)
        .into_iter()
        .find(|folder| is_right(folder))
}

/// Give the places of the folder `name` for the program file `program`, the best place first.
fn candidates(program: Option<&Path>, name: &str) -> Vec<PathBuf> {
    let mut places = Vec::new();
    if let Some(folder) = program.and_then(Path::parent) {
        places.extend(current_link(folder).map(|link| link.join(name)));
        places.push(folder.join(name));
        if let Some(contents) = folder.parent() {
            places.push(contents.join("Resources").join(name));
            places.extend(contents.parent().map(|root| root.join(name)));
        }
    }
    places.extend(SOURCE_TREE.map(|root| Path::new(root).join(name)));
    places
}

/// Give the link `current` next to the program folder `folder` if it leads to this folder.
/// After an update, a program that still runs has its own old folder, and the link leads to the new one.
fn current_link(folder: &Path) -> Option<PathBuf> {
    let link = folder.parent()?.join(CURRENT_VERSION);
    let real = link.canonicalize().ok()?;
    (real == folder.canonicalize().ok()?).then_some(link)
}

/// Give `file`, or the same file of this program if `file` is gone.
///
/// A project keeps the path of a factory sound. The folder of an old version can be gone, but
/// the end of the path tells the sound, for example `demo/audio/kick.wav`.
pub fn present(file: &Path) -> PathBuf {
    if file.exists() {
        return file.to_owned();
    }
    same_file(file).unwrap_or_else(|| file.to_owned())
}

/// Find the file of this program with the same end of the path as `file`.
fn same_file(file: &Path) -> Option<PathBuf> {
    let parts: Vec<Component> = file.components().collect();
    parts.iter().enumerate().find_map(|(index, part)| {
        let name = part.as_os_str().to_str()?;
        let rest = &parts[index + 1..];
        let plain =
            !rest.is_empty() && rest.iter().all(|part| matches!(part, Component::Normal(_)));
        if !plain || !FOLDERS.contains(&name) {
            return None;
        }
        let rest: PathBuf = rest.iter().collect();
        find(name, |folder| folder.join(&rest).is_file()).map(|folder| folder.join(rest))
    })
}

/// Tell if `path` is in the folder of an installation. An update removes the files in it.
pub fn is_installed(path: &Path) -> bool {
    std::path::absolute(path).is_ok_and(|path| {
        path.ancestors()
            .any(|dir| dir.join(INSTALLED_MARK).is_file())
    })
}

/// Check that a file of the user can be at `path`.
///
/// # Errors
///
/// Gives a message if `path` is in the folder of an installation.
pub fn check_save(path: &Path) -> Result<(), String> {
    if is_installed(path) {
        return Err(format!(
            "{} is in the folder of the program. An update removes this folder. Save into \
             another folder.",
            path.display()
        ));
    }
    Ok(())
}

/// Tell if the folder `plugins` has the sounds of Workstation. The synth itself knows its folder
/// only after its first use.
fn has_workstation_sounds(plugins: &Path) -> bool {
    plugins.join("Workstation.samples/map.txt").is_file()
}

/// Give a message if folders of the program are missing, else `None`.
pub fn missing_message() -> Option<String> {
    let missing = missing_parts(&[
        ("the demo", crate::demo::find_dir().is_some()),
        (
            "the factory presets",
            crate::presets::factory_root().is_some(),
        ),
        ("the impulses", crate::impulses::find_dir().is_some()),
        (
            "the sounds of Workstation",
            find("plugins", has_workstation_sounds).is_some()
                || sounder_workstation::samples::sample_folder().is_some(),
        ),
    ])?;
    let program = std::env::current_exe().unwrap_or_default();
    let folder = program.parent().unwrap_or(Path::new("")).display();
    Some(format!(
        "Sounder does not find {missing}. The folders demo, presets, impulses and plugins must be \
         next to the program in {folder}. Extract the package again and keep its folders together."
    ))
}

/// Give the names of the parts that are not there, or `None` if all are there.
fn missing_parts(parts: &[(&str, bool)]) -> Option<String> {
    let names: Vec<&str> = parts
        .iter()
        .filter(|(_, there)| !there)
        .map(|(name, _)| *name)
        .collect();
    (!names.is_empty()).then(|| names.join(", "))
}

#[cfg(test)]
mod tests;
