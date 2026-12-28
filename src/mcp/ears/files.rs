//! The files of agents in the project folder: renders and pictures.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::Pictures;
use crate::controller::Controller;
use crate::mcp::Answer;
use crate::mcp::paths::{agent_dir, unix_seconds};

/// The folder for the files of agents in the project folder: renders,
/// images and previews stay apart from the files of the person.
pub const AGENT_FOLDER: &str = "Agent";

/// The folder for renders in the agent folder.
pub(in crate::mcp) const RENDER_FOLDER: &str = "Renders";

/// The age of a file from which [`remove_old_files`] can remove it.
pub(in crate::mcp) const FRESH: Duration = Duration::from_secs(60);

/// The most render files that stay in a render folder. Before a render,
/// Sounder removes the oldest files of earlier renders.
pub(super) const MAX_RENDER_FILES: usize = 20;

/// Remove the oldest files of `dir` whose names start with `prefix` and end
/// with `suffix`, so that at most `keep` of them stay. Files of the last minute
/// ([`FRESH`]) and other files do not change.
pub(in crate::mcp) fn remove_old_files(dir: &Path, prefix: &str, suffix: &str, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut renders: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with(prefix) && name.ends_with(suffix)
        })
        .filter_map(|entry| {
            let meta = entry.metadata().ok()?;
            meta.is_file()
                .then(|| (meta.modified().unwrap_or(UNIX_EPOCH), entry.path()))
        })
        .collect();
    if renders.len() <= keep {
        return;
    }
    // The newest first, by time and then by name for files of the same second.
    renders.sort_by(|a, b| b.cmp(a));
    for (time, path) in renders.drain(keep..) {
        // Another render can use the same folder now: it still reads its files.
        if time.elapsed().is_ok_and(|age| age < FRESH) {
            continue;
        }
        if let Err(e) = std::fs::remove_file(&path) {
            tracing::warn!("Cannot remove the old file {}: {e}", path.display());
        }
    }
}

/// The folder for the pictures in the agent folder.
const PICTURE_FOLDER: &str = "Pictures";

/// The most pictures that stay in the picture folder.
const MAX_PICTURES: usize = 20;

/// Give a new number for the files of one call.
pub(in crate::mcp) fn next_call() -> usize {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    CALLS.fetch_add(1, Ordering::Relaxed) + 1
}

/// Give the agent folder of the project (or of Sounder for a new project).
pub fn agent_folder(c: &Controller) -> PathBuf {
    match c.project_path().and_then(Path::parent) {
        Some(folder) => folder.join(AGENT_FOLDER),
        None => agent_dir(),
    }
}

/// Give a folder in the agent folder, made if it is missing.
pub(in crate::mcp) fn folder(c: &Controller, name: &str) -> Result<PathBuf, String> {
    let dir = agent_folder(c).join(name);
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot make {}: {e}", dir.display()))?;
    Ok(dir)
}

/// Make the answer of a worker tool: write the pictures into the picture
/// folder `dir`, add their files to the JSON, and attach them.
pub fn finish(result: Result<(Value, Pictures), String>, dir: &Path) -> Answer {
    let (mut value, pictures) = match result {
        Ok(done) => done,
        Err(message) => return Answer::Error(message),
    };
    if pictures.is_empty() {
        return Answer::Json(value);
    }
    let mut files = Vec::new();
    if std::fs::create_dir_all(dir).is_ok() {
        remove_old_files(
            dir,
            "picture-",
            ".png",
            MAX_PICTURES.saturating_sub(pictures.len()),
        );
        // The call number keeps apart the pictures of two answers in one second.
        let (time, call) = (unix_seconds(), next_call());
        for (k, (name, png)) in pictures.iter().enumerate() {
            let path = dir.join(format!("picture-{time}-{call}-{k}-{name}.png"));
            match std::fs::write(&path, png) {
                Ok(()) => files.push(json!({ "name": name, "file": path })),
                Err(e) => tracing::warn!("Cannot write {}: {e}", path.display()),
            }
        }
    }
    if let Value::Object(map) = &mut value {
        map.insert("pictures".into(), json!(files));
    }
    Answer::Pictures(value, pictures.into_iter().map(|(_, png)| png).collect())
}

/// Give the picture folder of the project.
pub fn picture_folder(c: &Controller) -> PathBuf {
    agent_folder(c).join(PICTURE_FOLDER)
}
