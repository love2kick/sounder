//! The view of each project: the zoom, the scroll position, the view tab, the
//! selected track and the detail area at the last use of the window.
//!
//! The file `project_views.ron` in the state folder (see
//! [`crate::settings::state_dir`]) has one entry for each project path, the
//! newest first, at most [`MAX_VIEWS`]. The view is not in the project file: a
//! look at a song does not change it. A missing or damaged file gives no views,
//! and the next save writes it again.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sounder_model::TrackId;

use crate::settings::{DetailState, DetailTab, TabKind, ViewTab};

/// The name of the file in the state folder.
const FILE_NAME: &str = "project_views.ron";

/// The largest number of projects in the file.
pub const MAX_VIEWS: usize = 100;

/// The view of one project.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectView {
    /// The zoom of the Arrangement in points for one quarter note.
    pub zoom: f32,
    /// The left edge of the Arrangement in ticks.
    pub scroll: f64,
    /// The vertical scroll of the Arrangement in points.
    pub track_scroll: f32,
    /// The active tab of the view tab bar, or `None` for the tab of the start.
    pub tab: Option<ViewTab>,
    /// The selected track.
    pub track: Option<TrackId>,
    /// The tab of the detail area.
    pub detail: DetailTab,
    /// The height of the detail area in points. A view of a version before
    /// `detail_states` has only this height.
    pub detail_height: f32,
    /// The states of the detail area for the kinds of view tabs.
    pub detail_states: Vec<(TabKind, DetailState)>,
}

/// The view of the project at `path`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Entry {
    path: String,
    view: ProjectView,
}

/// The file with the views.
#[derive(Debug, Clone)]
pub struct ProjectViews {
    file: Option<PathBuf>,
}

impl ProjectViews {
    /// Use the file in the state folder. Without a state folder nothing is saved.
    pub fn new() -> Self {
        Self {
            file: crate::settings::state_dir().map(|dir| dir.join(FILE_NAME)),
        }
    }

    /// Use the file `file`.
    #[cfg(test)]
    pub fn at(file: PathBuf) -> Self {
        Self { file: Some(file) }
    }

    /// Give the saved view of the project at `path`, or `None`.
    pub fn get(&self, path: &Path) -> Option<ProjectView> {
        let key = key(path)?;
        self.read()
            .into_iter()
            .find(|entry| entry.path == key)
            .map(|entry| entry.view)
    }

    /// Save the view of the project at `path`. An error is not important: it
    /// only goes to the log.
    pub fn set(&self, path: &Path, view: ProjectView) {
        let (Some(file), Some(path)) = (&self.file, key(path)) else {
            return;
        };
        // Read again: another window can have saved its project.
        let mut entries = self.read();
        if entries
            .first()
            .is_some_and(|e| e.path == path && e.view == view)
        {
            return;
        }
        entries.retain(|entry| entry.path != path);
        entries.insert(0, Entry { path, view });
        entries.truncate(MAX_VIEWS);
        if let Err(error) = write(file, &entries) {
            tracing::warn!(%error, "Cannot write {}", file.display());
        }
    }

    /// Read all entries, the newest first.
    fn read(&self) -> Vec<Entry> {
        let Some(file) = &self.file else {
            return Vec::new();
        };
        let text = match fs::read_to_string(file) {
            Ok(text) => text,
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    tracing::warn!(%error, "Cannot read {}", file.display());
                }
                return Vec::new();
            }
        };
        ron::from_str(&text).unwrap_or_else(|error| {
            tracing::warn!(%error, "{} is damaged, no saved views", file.display());
            Vec::new()
        })
    }
}

/// Give the key of a project path: the absolute path as text, or `None` for a
/// path that is not Unicode.
fn key(path: &Path) -> Option<String> {
    let path = std::path::absolute(path).ok()?;
    path.to_str().map(str::to_owned)
}

fn write(file: &Path, entries: &[Entry]) -> io::Result<()> {
    let text = ron::ser::to_string_pretty(entries, ron::ser::PrettyConfig::default())
        .map_err(io::Error::other)?;
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    sounder_model::project_file::write_atomic(file, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn views(name: &str) -> (PathBuf, ProjectViews) {
        let dir =
            std::env::temp_dir().join(format!("sounder-test-views-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        (
            dir.clone(),
            ProjectViews::at(dir.join("state").join(FILE_NAME)),
        )
    }

    fn view(zoom: f32) -> ProjectView {
        ProjectView {
            zoom,
            tab: Some(ViewTab::Arrangement),
            track: Some(TrackId(3)),
            ..ProjectView::default()
        }
    }

    #[test]
    fn each_project_keeps_its_view_and_the_list_has_a_limit() {
        let (dir, views) = views("limit");
        assert_eq!(views.get(Path::new("/a.sounder")), None);
        views.set(Path::new("/a.sounder"), view(10.0));
        views.set(Path::new("/b.sounder"), view(20.0));
        views.set(Path::new("/a.sounder"), view(30.0));
        assert_eq!(views.get(Path::new("/a.sounder")), Some(view(30.0)));
        assert_eq!(views.get(Path::new("/b.sounder")), Some(view(20.0)));
        for index in 0..MAX_VIEWS - 1 {
            views.set(Path::new(&format!("/{index}.sounder")), view(1.0));
        }
        assert_eq!(views.read().len(), MAX_VIEWS);
        assert_eq!(views.get(Path::new("/b.sounder")), None, "the oldest goes");
        assert!(views.get(Path::new("/a.sounder")).is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_or_old_file_gives_defaults_and_the_next_save_repairs_it() {
        let (dir, views) = views("damaged");
        let file = views.file.clone().unwrap();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        for damaged in [&b"[(path: \"/a.soun"[..], b"\xff\xfe\x00", b""] {
            fs::write(&file, damaged).unwrap();
            assert_eq!(views.get(Path::new("/a.sounder")), None);
        }
        views.set(Path::new("/a.sounder"), view(10.0));
        assert_eq!(views.get(Path::new("/a.sounder")), Some(view(10.0)));
        // An entry of another version can have fewer values.
        let path = key(Path::new("/a.sounder")).unwrap();
        fs::write(&file, format!("[(path: {path:?}, view: (zoom: 12.0))]")).unwrap();
        let old = views.get(Path::new("/a.sounder")).unwrap();
        assert_eq!((old.zoom, old.tab, old.track), (12.0, None, None));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_tests_use_no_folder_of_the_user() {
        let file = ProjectViews::new().file.unwrap();
        assert!(file.starts_with(std::env::temp_dir()), "{file:?}");
    }
}
