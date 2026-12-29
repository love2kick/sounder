//! What goes into a packed project: the audio files, the missing files and the plugins.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use sounder_core::file_name;
use sounder_model::mapping::{KeyMapping, MidiMapping};
use sounder_model::notes::{LastEdits, ProjectNote};
use sounder_model::project_file::ProjectFile;
use sounder_model::{PluginRef, Project, TransportFile};

use super::AUDIO_FOLDER;
use super::private_paths::{PrivatePaths, has_private_path};

/// The synths of Sounder: each Sounder has them.
const OWN_PLUGINS: [&str; 6] = [
    sounder_sketch::ID,
    sounder_mono::ID,
    sounder_mdrc::ID,
    sounder_supernova::ID,
    sounder_fm6::ID,
    sounder_workstation::ID,
];

/// A copy of the open project for a worker thread.
#[derive(Debug, Clone)]
pub struct PackSource {
    /// The project. Its audio is shared with the open project.
    pub project: Project,
    /// The transport settings.
    pub transport: TransportFile,
    /// The MIDI learn connections.
    pub midi_map: Vec<MidiMapping>,
    /// The key mappings.
    pub key_map: Vec<KeyMapping>,
    /// The notes of the project.
    pub notes: Vec<ProjectNote>,
    /// The names of the last edits.
    pub last_edits: Option<LastEdits>,
    /// The folder of the project file, or `None` for a project without a file.
    pub folder: Option<PathBuf>,
    /// The home folder of the person, or `None`.
    pub home: Option<PathBuf>,
}

/// What a person must know before the project goes into one file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackFacts {
    /// The number of audio files that go into the file.
    pub files: usize,
    /// Their size in bytes.
    pub bytes: u64,
    /// The audio files that are not there. The packed project does not have them.
    pub missing: Vec<PathBuf>,
    /// The names of the plugins of other makers: they are not in the file.
    pub plugins: Vec<String>,
    /// The plugins of [`Self::plugins`] whose saved state has a path of this computer.
    pub plugins_with_paths: Vec<String>,
}

/// An audio file and its place in the packed project.
pub(super) struct PackedFile {
    pub(super) file: PathBuf,
    /// The name in the audio folder. Two files never differ only in upper and lower case.
    pub(super) name: String,
    /// The size in bytes, or `None` for a file that is not there.
    pub(super) size: Option<u64>,
}

impl PackSource {
    /// Look for the audio files on the disk and give the facts.
    pub fn facts(&self) -> PackFacts {
        self.facts_of(&self.files())
    }

    pub(super) fn facts_of(&self, files: &[PackedFile]) -> PackFacts {
        let mut plugins = self.project.plugins();
        plugins.retain(|plugin| !OWN_PLUGINS.contains(&plugin.id.as_str()));
        let private = plugins.iter().filter(|plugin| {
            let state = plugin.state.as_deref();
            state.is_some_and(|state| has_private_path(state, self.home.as_deref()))
        });
        let missing = files.iter().filter(|file| file.size.is_none());
        PackFacts {
            files: files.iter().filter(|file| file.size.is_some()).count(),
            bytes: files.iter().filter_map(|file| file.size).sum(),
            missing: missing.map(|file| file.file.clone()).collect(),
            plugins_with_paths: plugin_names(private.copied()),
            plugins: plugin_names(plugins),
        }
    }

    /// Give each audio file of the project with its name in the packed project.
    pub(super) fn files(&self) -> Vec<PackedFile> {
        let mut taken = HashSet::new();
        let files = self.project.files().into_iter().map(|file| {
            let data = std::fs::metadata(&file).ok();
            PackedFile {
                name: free_name(&file, &mut taken),
                size: data.filter(|data| data.is_file()).map(|data| data.len()),
                file,
            }
        });
        files.collect()
    }

    /// Give the text of the packed project file, and a message for each part that a project
    /// file cannot keep. The text has no ID and no path of this computer.
    pub(super) fn text(mut self, files: &[PackedFile]) -> Result<(String, Vec<String>), String> {
        let private = PrivatePaths::new(self.home.as_deref(), self.folders(files));
        // A folder that no computer needs to have: the paths in the text are relative to it.
        let base = std::path::absolute("/packed/project").map_err(|e| e.to_string())?;
        let paths: HashMap<&Path, PathBuf> = files
            .iter()
            .map(|file| {
                let packed = base.join(AUDIO_FOLDER).join(&file.name);
                (file.file.as_path(), packed)
            })
            .collect();
        self.project
            .change_files(&|file| paths.get(file).cloned().unwrap_or_default());
        let (mut file, warnings) =
            ProjectFile::new(&self.project, self.transport, Some(base.as_path()));
        // The ID of an old project comes from its path, and the two projects go apart now.
        file.id = None;
        file.midi_map = self.midi_map;
        file.key_map = self.key_map;
        file.notes = self.notes;
        file.last_edits = self.last_edits;
        let text = file.to_text().map_err(|e| e.to_string())?;
        Ok((private.remove_from(text), warnings))
    }

    /// Give the folders whose paths must not be in the file.
    fn folders(&self, files: &[PackedFile]) -> Vec<PathBuf> {
        let audio = files.iter().filter_map(|file| file.file.parent());
        audio
            .chain(self.folder.as_deref())
            .map(Path::to_owned)
            .collect()
    }
}

/// Give a name for `file` that each system accepts and that is not in `taken`: its own name, or
/// the name with `-2`, `-3` and so on.
fn free_name(file: &Path, taken: &mut HashSet<String>) -> String {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let name = match file_name::safe(&name, '_') {
        empty if empty.is_empty() => "file".to_owned(),
        name => name,
    };
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name.as_str(), String::new()),
    };
    let mut number = 1;
    loop {
        let name = match number {
            1 => name.clone(),
            number => format!("{stem}-{number}{extension}"),
        };
        if taken.insert(name.to_lowercase()) {
            return name;
        }
        number += 1;
    }
}

/// Give the names of `plugins` for people, each one time, in the order of the alphabet.
pub(super) fn plugin_names<'a>(plugins: impl IntoIterator<Item = &'a PluginRef>) -> Vec<String> {
    let names = plugins.into_iter().map(|plugin| {
        let format = plugin.format.label();
        match plugin.vendor.as_str() {
            "" => format!("{} ({format})", plugin.name),
            vendor => format!("{} ({vendor}, {format})", plugin.name),
        }
    });
    let mut names: Vec<String> = names.collect();
    names.sort();
    names.dedup();
    names
}

/// Give the names of the plugins of other makers in `project`.
pub(super) fn foreign_plugins(project: &Project) -> Vec<String> {
    let mut plugins = project.plugins();
    plugins.retain(|plugin| !OWN_PLUGINS.contains(&plugin.id.as_str()));
    plugin_names(plugins)
}
