//! The folders that come with the program: `demo`, `presets`, `impulses` and `plugins`.

use std::path::{Path, PathBuf};

/// The source tree of this build. `None` in a package, where `scripts/package.sh`
/// sets `SOUNDER_PACKAGE`: a package must not name a folder of the computer that built it.
const SOURCE_TREE: Option<&str> = match option_env!("SOUNDER_PACKAGE") {
    Some(_) => None,
    None => Some(env!("CARGO_MANIFEST_DIR")),
};

/// Find the folder `name` of the program for which `is_right` is true.
///
/// Sounder looks next to the program, in `Resources` of a macOS bundle, two
/// folders up from the program (`target/release` in the source tree), and in
/// the source tree of this build (not in a package).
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
        places.push(folder.join(name));
        if let Some(contents) = folder.parent() {
            places.push(contents.join("Resources").join(name));
            places.extend(contents.parent().map(|root| root.join(name)));
        }
    }
    places.extend(SOURCE_TREE.map(|root| Path::new(root).join(name)));
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folders_are_next_to_the_program_in_the_bundle_or_in_the_source_tree() {
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo");
        let bundle = Path::new("/Applications/Sounder.app/Contents");
        assert_eq!(
            candidates(Some(&bundle.join("MacOS/sounder")), "demo"),
            [
                bundle.join("MacOS/demo"),
                bundle.join("Resources/demo"),
                PathBuf::from("/Applications/Sounder.app/demo"),
                source.clone(),
            ]
        );
        assert_eq!(candidates(None, "demo"), [source]);
        assert_eq!(find("no such folder", Path::is_dir), None);
        assert!(find("demo", Path::is_dir).is_some());
    }
}
