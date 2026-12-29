//! The folders that an agent can read and write.
//!
//! A path in the input of a tool must be inside one of these folders:
//!
//! - the folder of the project file,
//! - the data folder of Sounder (presets, templates, agent projects and renders),
//! - the folders that the user allows in the settings or with `--allow-path`.
//!
//! The archive of versions in the data folder is closed for agents: they use its tools.
//!
//! A path with `..` is refused before any check, so a path cannot leave a
//! folder by name. Links are followed: the real path of the nearest folder
//! that exists must be inside an allowed folder.

use std::borrow::Cow;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Serialize};

/// Give the seconds since 1970 for file names.
pub(super) fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The folder in the data folder for the projects and renders of agents.
pub const AGENT_FOLDER: &str = "agent";

/// A path in the input of a tool. Only [`Roots::check`] reads its text, so a tool cannot use
/// a file without the check of its folder. An answer can give the path back to the agent.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(transparent)]
pub struct AgentPath(String);

impl From<&str> for AgentPath {
    fn from(path: &str) -> Self {
        Self(path.to_owned())
    }
}

/// Agents see a text.
impl JsonSchema for AgentPath {
    fn inline_schema() -> bool {
        String::inline_schema()
    }

    fn schema_name() -> Cow<'static, str> {
        String::schema_name()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        String::json_schema(generator)
    }
}

/// The folders that an agent can use.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Roots {
    /// The folders that the user allows, in addition to the project and data folders.
    pub allowed: Vec<PathBuf>,
}

impl Roots {
    /// Give the allowed folders for a project file `project` (or `None` for a new project).
    ///
    /// The folder of a relative project path is made absolute. An allowed
    /// folder that is empty or relative is left out: every path starts with
    /// the empty path.
    pub fn folders(&self, project: Option<&Path>) -> Vec<PathBuf> {
        let mut folders = vec![crate::project_io::data_dir()];
        folders.extend(project_dir(project));
        folders.extend(self.allowed.iter().cloned());
        folders.retain(|folder| folder.is_absolute());
        folders
    }

    /// Check that an agent can use `path`. Give the path with the folder of
    /// the agent before a relative path.
    ///
    /// # Errors
    ///
    /// Gives a message if the path has `..` or is outside the allowed folders.
    pub fn check(&self, path: &AgentPath, project: Option<&Path>) -> Result<PathBuf, String> {
        let path = Path::new(path.0.trim());
        if path.as_os_str().is_empty() {
            return Err("The path is empty.".into());
        }
        if path.components().any(|c| c == Component::ParentDir) {
            return Err(format!(
                "The path {} has `..`. Give a full path.",
                path.display()
            ));
        }
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            project_dir(project).unwrap_or_else(agent_dir).join(path)
        };
        let real = real_path(&path);
        if real.starts_with(real_path(&crate::project_io::archive_dir())) {
            return Err(
                "Agents do not use the files of the archive. Use versions_list and version_open."
                    .into(),
            );
        }
        let inside = self
            .folders(project)
            .iter()
            .any(|folder| real.starts_with(real_path(folder)));
        if inside {
            Ok(path)
        } else {
            Err(format!(
                "Sounder does not let agents use {}. Allowed folders: {}. The user can allow more folders in Settings → Agents.",
                path.display(),
                self.folders(project)
                    .iter()
                    .map(|f| f.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        }
    }
}

/// Give the folder for the projects and renders of agents.
pub fn agent_dir() -> PathBuf {
    crate::project_io::data_dir().join(AGENT_FOLDER)
}

/// Give the absolute folder of the project file, or `None` for a new project.
fn project_dir(project: Option<&Path>) -> Option<PathBuf> {
    let project = std::path::absolute(project?).ok()?;
    project.parent().map(Path::to_path_buf)
}

/// Give the real path: the real path of the nearest folder that exists, and
/// the rest of the path after it.
fn real_path(path: &Path) -> PathBuf {
    let mut existing = path;
    let mut rest = Vec::new();
    loop {
        if let Ok(real) = existing.canonicalize() {
            return rest.iter().rev().fold(real, |p, part| p.join(part));
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                existing = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> sounder_test_dir::TestDir {
        sounder_test_dir::TestDir::new(&format!("paths-{name}"))
    }

    #[test]
    fn project_folder_and_allowed_folders_pass() {
        let dir = temp("pass");
        let project = dir.join("song.sounder");
        let roots = Roots::default();
        let inside = dir.join("renders").join("mix.wav");
        assert_eq!(
            roots.check(&inside.to_str().unwrap().into(), Some(&project)),
            Ok(inside)
        );
        assert_eq!(
            roots.check(&"loop.wav".into(), Some(&project)),
            Ok(dir.join("loop.wav"))
        );
        let other = temp("pass-other");
        assert!(
            roots
                .check(
                    &other.join("a.wav").to_str().unwrap().into(),
                    Some(&project)
                )
                .is_err()
        );
        let roots = Roots {
            allowed: vec![other.to_path_buf()],
        };
        assert!(
            roots
                .check(
                    &other.join("a.wav").to_str().unwrap().into(),
                    Some(&project)
                )
                .is_ok()
        );
    }

    #[test]
    fn parent_folders_and_outside_paths_fail() {
        let dir = temp("fail");
        let project = dir.join("song.sounder");
        let roots = Roots::default();
        let up = format!("{}/../x.wav", dir.display());
        assert!(
            roots
                .check(&up.as_str().into(), Some(&project))
                .unwrap_err()
                .contains("..")
        );
        assert!(roots.check(&"/etc/passwd".into(), Some(&project)).is_err());
        assert!(roots.check(&"".into(), Some(&project)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn link_out_of_a_folder_fails() {
        let dir = temp("link");
        let project = dir.join("song.sounder");
        std::os::unix::fs::symlink("/etc", dir.join("etc")).unwrap();
        let roots = Roots::default();
        assert!(
            roots
                .check(
                    &dir.join("etc/passwd").to_str().unwrap().into(),
                    Some(&project)
                )
                .is_err()
        );
    }

    #[test]
    fn relative_project_path_refuses_other_files() {
        // A project opened as `song.sounder` has the parent "". Every path
        // starts with "", so the check must not use that folder as it is.
        let roots = Roots::default();
        let project = Path::new("song.sounder");
        assert!(roots.check(&"/etc/passwd".into(), Some(project)).is_err());
    }

    #[test]
    fn empty_allow_path_refuses() {
        let roots = Roots {
            allowed: vec![PathBuf::new(), PathBuf::from("music")],
        };
        let dir = temp("empty-allow");
        let project = dir.join("song.sounder");
        assert!(roots.check(&"/etc/passwd".into(), Some(&project)).is_err());
    }
}
