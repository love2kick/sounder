//! The plugin folders: the lists of the user, the standard folders of the
//! system and the search for plugin files in one folder.
//!
//! Each format has its own list. A folder of the user gives only the files of
//! its list. A standard folder gives the files of both formats, as in the
//! versions before the lists.

use std::collections::{HashSet, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use sounder_model::PluginFormat;

use crate::vst3;

/// The most files and folders that the search looks at in one plugin folder.
/// The search stops there, so a wrong choice (the root folder of the disk)
/// does not run for minutes.
pub const MAX_ENTRIES: usize = 200_000;

/// The file extension of VST2 plugins on this system.
pub const VST2_EXTENSION: &str = if cfg!(target_os = "macos") {
    "vst"
} else if cfg!(windows) {
    "dll"
} else {
    "so"
};

/// The folders of one plugin format in the settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FormatFolders {
    /// The folders that the user added.
    pub own: Vec<PathBuf>,
    /// The standard folders that the user turned off.
    pub off: Vec<PathBuf>,
}

/// The plugin folders in the settings. The default has only the standard folders.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PluginFolders {
    /// The folders of the VST3 list.
    pub vst3: FormatFolders,
    /// The folders of the CLAP list.
    pub clap: FormatFolders,
}

impl PluginFolders {
    /// The list of `format`.
    pub fn of(&self, format: PluginFormat) -> &FormatFolders {
        match format {
            PluginFormat::Clap => &self.clap,
            PluginFormat::Vst3 => &self.vst3,
        }
    }

    /// The list of `format`, for a change.
    pub fn of_mut(&mut self, format: PluginFormat) -> &mut FormatFolders {
        match format {
            PluginFormat::Clap => &mut self.clap,
            PluginFormat::Vst3 => &mut self.vst3,
        }
    }

    /// Give the folders to search: the `standard` folders that are on, then
    /// the folders of the user.
    pub fn search_list(&self, standard: &StandardFolders) -> Vec<SearchFolder> {
        let mut list = Vec::new();
        for format in [PluginFormat::Clap, PluginFormat::Vst3] {
            let folders = self.of(format);
            let on = standard
                .of(format)
                .iter()
                .filter(|p| !folders.off.contains(p));
            list.extend(on.map(|path| SearchFolder::standard(path.clone(), format)));
            let own = folders.own.iter();
            list.extend(own.map(|path| SearchFolder::own(path.clone(), format)));
        }
        list
    }
}

/// The folders that Sounder searches without a setting.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StandardFolders {
    /// The folders in `CLAP_PATH`, then the CLAP folders of the system.
    pub clap: Vec<PathBuf>,
    /// The folders in `VST3_PATH`, then the VST3 folders of the system.
    pub vst3: Vec<PathBuf>,
}

impl StandardFolders {
    /// Give the standard folders of this system and of the environment.
    pub fn of_system() -> Self {
        Self {
            clap: standard_folders("CLAP_PATH", "CLAP", "clap"),
            vst3: standard_folders("VST3_PATH", "VST3", "vst3"),
        }
    }

    /// The folders of `format`.
    pub fn of(&self, format: PluginFormat) -> &[PathBuf] {
        match format {
            PluginFormat::Clap => &self.clap,
            PluginFormat::Vst3 => &self.vst3,
        }
    }
}

/// Give the folders in the variable `variable`, then the standard folders of
/// a format: `name` is its folder name on macOS and Windows, `unix` on Linux.
fn standard_folders(variable: &str, name: &str, unix: &str) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = std::env::var_os(variable)
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default();
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    if cfg!(target_os = "macos") {
        let sub = Path::new("Library/Audio/Plug-Ins").join(name);
        folders.extend(home.map(|home| home.join(&sub)));
        folders.push(Path::new("/").join(sub));
    } else if cfg!(windows) {
        let common = std::env::var_os("COMMONPROGRAMFILES").map(PathBuf::from);
        folders.extend(common.map(|dir| dir.join(name)));
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        folders.extend(local.map(|dir| dir.join("Programs/Common").join(name)));
    } else {
        folders.extend(home.map(|home| home.join(format!(".{unix}"))));
        folders.push(Path::new("/usr/lib").join(unix));
        folders.push(Path::new("/usr/local/lib").join(unix));
    }
    let mut seen = HashSet::new();
    folders.retain(|path| !path.as_os_str().is_empty() && seen.insert(path.clone()));
    folders
}

/// One folder of a scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchFolder {
    /// The folder.
    pub path: PathBuf,
    /// The list of the folder.
    pub format: PluginFormat,
    /// Tells if the folder gives the files of both formats (a standard folder).
    both: bool,
}

impl SearchFolder {
    /// Make a folder of the user: it gives only the files of `format`.
    pub fn own(path: PathBuf, format: PluginFormat) -> Self {
        Self {
            path,
            format,
            both: false,
        }
    }

    /// Make a standard folder in the list of `format`: it gives the files of both formats.
    pub fn standard(path: PathBuf, format: PluginFormat) -> Self {
        Self {
            path,
            format,
            both: true,
        }
    }

    /// Tell if the folder gives the plugin file at `path` when the file exists.
    pub fn covers(&self, path: &Path) -> bool {
        path.starts_with(&self.path) && format_of(path).is_some_and(|format| self.takes(format))
    }

    /// Tell if the folder gives files of `format`.
    fn takes(&self, format: PluginFormat) -> bool {
        self.both || self.format == format
    }

    /// Search the folder and its sub-folders for plugin files. A link that
    /// goes back to a folder of the search is not followed again.
    ///
    /// Gives `None` if `cancel` stops the search.
    pub fn search(&self, cancel: &AtomicBool) -> Option<FolderContent> {
        self.search_up_to(MAX_ENTRIES, cancel)
    }

    /// Search like [`SearchFolder::search`], but look at `most` entries only.
    fn search_up_to(&self, most: usize, cancel: &AtomicBool) -> Option<FolderContent> {
        let mut content = FolderContent {
            state: folder_state(&self.path),
            ..FolderContent::default()
        };
        if content.state != FolderState::Ok {
            return Some(content);
        }
        // The folder dialog can select a bundle itself.
        if self.path.join("Contents").is_dir()
            && let Some(format) = format_of(&self.path)
        {
            content.add(self, self.path.clone(), format);
            return Some(content);
        }
        let mut entries = 0;
        let mut visited = HashSet::new();
        // The near folders first: a search that stops early has the likely files.
        let mut waiting = VecDeque::from([self.path.clone()]);
        while let Some(folder) = waiting.pop_front() {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let real = folder.canonicalize().unwrap_or_else(|_| folder.clone());
            if !visited.insert(real) {
                continue;
            }
            let list = match fs::read_dir(&folder) {
                Ok(list) => list,
                Err(error) => {
                    // The root was readable, so this is a closed sub-folder.
                    tracing::debug!(%error, folder = %folder.display(), "Cannot read a plugin folder");
                    continue;
                }
            };
            for entry in list.flatten() {
                entries += 1;
                if entries > most {
                    content.state = FolderState::TooLarge;
                    content.files.sort();
                    return Some(content);
                }
                let path = entry.path();
                if let Some(format) = format_of(&path) {
                    content.add(self, path, format);
                } else if has_extension(&path, VST2_EXTENSION) {
                    content.vst2 += 1;
                } else if is_folder(&entry) {
                    waiting.push_back(path);
                }
            }
        }
        content.files.sort();
        Some(content)
    }
}

/// Tell if `entry` is a folder or a link to a folder.
fn is_folder(entry: &fs::DirEntry) -> bool {
    match entry.file_type() {
        Ok(kind) if kind.is_symlink() => entry.path().is_dir(),
        Ok(kind) => kind.is_dir(),
        Err(_) => false,
    }
}

/// Tell if `path` has the file extension `extension` in any case.
fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

/// Give the plugin format of a file by its extension, or `None` for another file.
fn format_of(path: &Path) -> Option<PluginFormat> {
    if vst3::is_vst3(path) {
        Some(PluginFormat::Vst3)
    } else {
        has_extension(path, "clap").then_some(PluginFormat::Clap)
    }
}

/// Look if the folder at `path` can be read.
fn folder_state(path: &Path) -> FolderState {
    match fs::read_dir(path) {
        Ok(_) => FolderState::Ok,
        Err(error) if error.kind() == io::ErrorKind::NotFound => FolderState::Missing,
        Err(error) => FolderState::Unreadable(error.to_string()),
    }
}

/// What the search tells about a folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum FolderState {
    /// The search read the folder.
    #[default]
    Ok,
    /// The folder does not exist.
    Missing,
    /// The folder cannot be read. The text is the message of the system.
    Unreadable(String),
    /// The folder has more than [`MAX_ENTRIES`] entries: the search stopped there.
    TooLarge,
}

/// The files that a search found in one folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderContent {
    /// Tells if the search read the folder.
    pub state: FolderState,
    /// The plugin files that the folder gives, sorted.
    pub files: Vec<PathBuf>,
    /// The number of plugin files of the other format, which the folder does not give.
    pub other: usize,
    /// The number of files with the VST2 extension outside the bundles.
    pub vst2: usize,
}

impl FolderContent {
    /// Add the plugin file `path` of `format` that is in `folder`.
    fn add(&mut self, folder: &SearchFolder, path: PathBuf, format: PluginFormat) {
        if folder.takes(format) {
            self.files.push(path);
        } else {
            self.other += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Make an empty folder for a test.
    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "sounder-test-folders-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Search `folder` without a stop.
    fn search(folder: &SearchFolder) -> FolderContent {
        folder.search(&AtomicBool::new(false)).unwrap()
    }

    #[test]
    fn each_list_gives_its_own_format_and_counts_the_other_files() {
        let dir = test_dir("formats");
        fs::create_dir_all(dir.join("sub/Verb.vst3/Contents/x86_64-linux")).unwrap();
        fs::write(dir.join("sub/Verb.vst3/Contents/x86_64-linux/Verb.so"), "x").unwrap();
        fs::write(dir.join("a.clap"), "x").unwrap();
        fs::write(dir.join("b.CLAP"), "x").unwrap();
        fs::write(dir.join(format!("old.{VST2_EXTENSION}")), "x").unwrap();
        let clap = search(&SearchFolder::own(dir.clone(), PluginFormat::Clap));
        assert_eq!(clap.files, [dir.join("a.clap"), dir.join("b.CLAP")]);
        // The library in the VST3 bundle is not a VST2 file.
        assert_eq!((clap.other, clap.vst2), (1, 1));
        let vst3 = search(&SearchFolder::own(dir.clone(), PluginFormat::Vst3));
        assert_eq!(vst3.files, [dir.join("sub/Verb.vst3")]);
        assert_eq!(vst3.other, 2);
        // A standard folder gives both, as before the lists.
        let both = search(&SearchFolder::standard(dir.clone(), PluginFormat::Clap));
        assert_eq!((both.files.len(), both.other), (3, 0));
        // The dialog can select the bundle itself.
        let bundle = SearchFolder::own(dir.join("sub/Verb.vst3"), PluginFormat::Vst3);
        assert_eq!(search(&bundle).files, [dir.join("sub/Verb.vst3")]);
        assert!(bundle.covers(&dir.join("sub/Verb.vst3")));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_a_closed_and_a_wrong_path_have_their_state() {
        let dir = test_dir("states");
        let state = |path: PathBuf| search(&SearchFolder::own(path, PluginFormat::Clap)).state;
        assert_eq!(state(dir.join("none")), FolderState::Missing);
        fs::write(dir.join("file"), "x").unwrap();
        assert!(matches!(
            state(dir.join("file")),
            FolderState::Unreadable(_)
        ));
        assert_eq!(state(dir.clone()), FolderState::Ok);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let closed = dir.join("closed");
            fs::create_dir(&closed).unwrap();
            fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
            // The administrator can read each folder: nothing to check then.
            if fs::read_dir(&closed).is_err() {
                assert!(matches!(state(closed.clone()), FolderState::Unreadable(_)));
            }
            fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_loop_ends_and_a_linked_folder_is_searched() {
        let dir = test_dir("loop");
        let outside = test_dir("loop-outside");
        fs::write(outside.join("linked.clap"), "x").unwrap();
        fs::write(dir.join("a.clap"), "x").unwrap();
        // Many loops: without the check, each level multiplies the work.
        for name in ["one", "two", "three", "four"] {
            std::os::unix::fs::symlink(&dir, dir.join(name)).unwrap();
        }
        std::os::unix::fs::symlink(&outside, dir.join("vendor")).unwrap();
        let content = search(&SearchFolder::own(dir.clone(), PluginFormat::Clap));
        assert_eq!(
            content.files,
            [dir.join("a.clap"), dir.join("vendor/linked.clap")]
        );
        let _ = fs::remove_dir_all(dir);
        let _ = fs::remove_dir_all(outside);
    }

    #[test]
    fn a_large_folder_stops_the_search_and_a_cancel_ends_it() {
        let dir = test_dir("large");
        for index in 0..30 {
            fs::write(dir.join(format!("{index}.txt")), "x").unwrap();
        }
        let folder = SearchFolder::own(dir.clone(), PluginFormat::Clap);
        let go = AtomicBool::new(false);
        let content = folder.search_up_to(20, &go).unwrap();
        assert_eq!(content.state, FolderState::TooLarge);
        assert_eq!(folder.search_up_to(30, &go).unwrap().state, FolderState::Ok);
        assert_eq!(folder.search(&AtomicBool::new(true)), None);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_search_list_has_the_standard_folders_that_are_on_and_the_own_folders() {
        let standard = StandardFolders {
            clap: vec!["/std/clap".into(), "/env/clap".into()],
            vst3: vec!["/std/vst3".into()],
        };
        let mut folders = PluginFolders::default();
        // The default: the folders of the versions before the lists.
        let paths = |folders: &PluginFolders| -> Vec<PathBuf> {
            let list = folders.search_list(&standard);
            list.into_iter().map(|f| f.path).collect()
        };
        assert_eq!(
            paths(&folders),
            ["/std/clap", "/env/clap", "/std/vst3"].map(PathBuf::from)
        );
        folders.of_mut(PluginFormat::Clap).off = vec!["/std/clap".into()];
        folders.of_mut(PluginFormat::Vst3).own = vec!["/mine".into()];
        assert_eq!(
            paths(&folders),
            ["/env/clap", "/std/vst3", "/mine"].map(PathBuf::from)
        );
        let list = folders.search_list(&standard);
        assert!(list[0].covers(Path::new("/env/clap/x/a.vst3")));
        assert!(!list[2].covers(Path::new("/mine/a.clap")));
        assert!(!list[2].covers(Path::new("/other/a.vst3")));
    }

    #[test]
    fn the_standard_folders_have_no_empty_and_no_double_path() {
        let folders = StandardFolders::of_system();
        for list in [&folders.clap, &folders.vst3] {
            assert!(!list.is_empty());
            let unique: HashSet<_> = list.iter().collect();
            assert_eq!(unique.len(), list.len());
            assert!(list.iter().all(|p| !p.as_os_str().is_empty()));
        }
    }
}
