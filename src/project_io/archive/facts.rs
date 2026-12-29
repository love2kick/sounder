//! What a version tells about itself: the comment in the header of its file.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize, Serializer};
use sounder_model::project_file::ProjectId;

/// The most characters of the name of a version.
const MAX_NAME: usize = 80;

/// Why Sounder wrote a version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum Reason {
    /// A save of the project.
    Save,
    /// The end of the work: a close, "New" or "Open" of another project.
    Close,
    /// The open of the project: the state before the work.
    Open,
    /// The open of a file of an older format: the file as it was.
    OldFormat,
    /// Some minutes of work.
    Timer,
    /// Before "Replace the arrangement".
    BeforeReplace,
    /// Before the first of some deleted tracks.
    BeforeDelete,
    /// Before the first change of an agent task.
    BeforeAgent,
    /// A person asked for the version.
    ByHand,
    /// A reason of a newer Sounder.
    Other,
}

impl Reason {
    /// The reasons with their words in a file and for people.
    const WORDS: [(Self, &'static str, &'static str); 10] = [
        (Self::Save, "save", "Save"),
        (Self::Close, "close", "Close"),
        (Self::Open, "open", "Open"),
        (Self::OldFormat, "old_format", "Older file format"),
        (Self::Timer, "timer", "While you work"),
        (Self::BeforeReplace, "before_replace", "Before Replace"),
        (Self::BeforeDelete, "before_delete", "Before a track delete"),
        (Self::BeforeAgent, "before_agent", "Before an agent task"),
        (Self::ByHand, "by_hand", "By hand"),
        (Self::Other, "other", "Other"),
    ];

    /// The name for people.
    pub fn label(self) -> &'static str {
        let words = Self::WORDS.iter().find(|(reason, ..)| *reason == self);
        words.map_or("Other", |(.., label)| label)
    }

    /// The word in a file and for agents.
    pub fn word(self) -> &'static str {
        let words = Self::WORDS.iter().find(|(reason, ..)| *reason == self);
        words.map_or("other", |(_, word, _)| word)
    }
}

impl From<String> for Reason {
    fn from(word: String) -> Self {
        let words = Self::WORDS.iter().find(|(_, known, _)| *known == word);
        words.map_or(Self::Other, |(reason, ..)| *reason)
    }
}

impl From<Reason> for String {
    fn from(reason: Reason) -> Self {
        reason.word().to_owned()
    }
}

/// What a version tells about itself without a read of the project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Facts {
    /// The time in seconds since 1970-01-01 (UTC).
    pub time: u64,
    /// Why Sounder wrote it.
    pub reason: Reason,
    /// Tells that the project had changes that the person did not save.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unsaved: bool,
    /// The name that a person gave. A version with a name stays until a person deletes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The name of the project.
    pub project: String,
    /// The project file, or `None` for a project without a file. The paths in the text are
    /// relative to its folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "path_text")]
    pub file: Option<PathBuf>,
    /// The number of tracks.
    pub tracks: usize,
    /// The tempo in BPM.
    pub tempo: f64,
}

impl Facts {
    /// Give the facts as the text of a header.
    pub(super) fn to_text(&self) -> std::io::Result<String> {
        serde_json::to_string(self).map_err(std::io::Error::other)
    }

    /// Read the text of a header, or give `None` for another text.
    pub(super) fn parse(text: &[u8]) -> Option<Self> {
        serde_json::from_slice(text).ok()
    }

    /// Tell if the version is of the project file `file`.
    pub(super) fn is_of(&self, file: Option<&Path>) -> bool {
        let text = |path: &Path| path.to_string_lossy().into_owned();
        self.file.as_deref().map(text) == file.map(text)
    }
}

/// Write a path as a text. Linux can have a path that is no text: it gets marks in the place of
/// the wrong bytes, and the version is still written.
fn path_text<S: Serializer>(path: &Option<PathBuf>, writer: S) -> Result<S::Ok, S::Error> {
    let text = path.as_deref().map(Path::to_string_lossy);
    text.serialize(writer)
}

/// Give a name that a person typed without spaces at its ends and not too long. `None`: no name.
pub(super) fn clean_name(name: &str) -> Option<String> {
    let name: String = name.trim().chars().take(MAX_NAME).collect();
    (!name.is_empty()).then_some(name)
}

/// The start of the name of the folder of a project: its name, in a form for each system.
pub(super) fn folder_name(project: &str, id: ProjectId) -> String {
    let name = sounder_core::file_name::safe(project, '-');
    let name: String = name.chars().take(60).collect();
    let name = if name.is_empty() { "Project" } else { &name };
    format!("{name} {id}")
}

/// Give the time now in seconds since 1970-01-01 (UTC).
pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
