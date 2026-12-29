//! The audio files of a project: the list, new paths and copies into one folder.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use sounder_core::file_name;
use sounder_model::Project;

/// Give the audio files of a project: the timeline clips (also of the take
/// lanes), the clip slots, the samples and the impulse files, each one time.
pub fn used_files(project: &Project) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    for file in project.impulse_files() {
        if !files.contains(&file) {
            files.push(file);
        }
    }
    for track in project.tracks() {
        let clips = track
            .clips
            .iter()
            .chain(track.takes.iter().flat_map(|take| &take.clips))
            .filter_map(|c| c.file.as_ref());
        let slots = track.slots.iter().flatten().filter_map(|s| s.file.as_ref());
        let samples = track
            .instrument
            .iter()
            .flat_map(|i| i.samples.iter().flatten())
            .filter_map(|s| s.file.as_ref());
        for file in clips.chain(slots).chain(samples) {
            if !files.contains(file) {
                files.push(file.clone());
            }
        }
    }
    files
}

/// Change the file paths in a project: each path that is a key of `paths` gets the value.
pub fn replace_files(project: &mut Project, paths: &HashMap<PathBuf, PathBuf>) {
    project.change_impulse_files(&|file| paths.get(file).cloned().unwrap_or(file.to_owned()));
    let replace = |file: &mut Option<PathBuf>| {
        if let Some(new) = file.as_ref().and_then(|f| paths.get(f)) {
            *file = Some(new.clone());
        }
    };
    let ids: Vec<_> = project.tracks().iter().map(|t| t.id).collect();
    for id in ids {
        let Some(track) = project.track_mut(id) else {
            continue;
        };
        track
            .clips
            .iter_mut()
            .chain(track.takes.iter_mut().flat_map(|take| &mut take.clips))
            .for_each(|c| replace(&mut c.file));
        track
            .slots
            .iter_mut()
            .flatten()
            .for_each(|s| replace(&mut s.file));
        for sample in track
            .instrument
            .iter_mut()
            .flat_map(|i| i.samples.iter_mut().flatten())
        {
            replace(&mut sample.file);
        }
    }
}

/// Copy files into `dir` with their file names, as names that each system accepts. A
/// name that is in use by another file gets a number. Gives the new path of each copied file and a
/// message for each file that cannot be copied. The sources do not change.
pub fn copy_files(files: &[PathBuf], dir: &Path) -> (HashMap<PathBuf, PathBuf>, Vec<String>) {
    let mut copied = HashMap::new();
    let mut errors = Vec::new();
    if let Err(error) = fs::create_dir_all(dir) {
        errors.push(format!("Cannot make {}: {error}", dir.display()));
        return (copied, errors);
    }
    let dir_abs = std::path::absolute(dir).unwrap_or_else(|_| dir.to_owned());
    let mut taken: Vec<PathBuf> = Vec::new();
    for file in files {
        let abs = std::path::absolute(file).unwrap_or_else(|_| file.clone());
        if abs.parent() == Some(dir_abs.as_path()) {
            // The file is in the folder already.
            taken.push(abs);
            continue;
        }
        let Some(target) = free_name(&dir_abs, &abs, &taken) else {
            errors.push(format!("{} has no file name.", file.display()));
            continue;
        };
        match fs::copy(file, &target) {
            Ok(_) => {
                taken.push(target.clone());
                copied.insert(file.clone(), target);
            }
            Err(error) => errors.push(format!("Cannot copy {}: {error}", file.display())),
        }
    }
    (copied, errors)
}

/// Give a path in `dir` for a copy of `file`: its own name, or the name with
/// `-2`, `-3` and so on if another file has the name.
pub(super) fn free_name(dir: &Path, file: &Path, taken: &[PathBuf]) -> Option<PathBuf> {
    let stem = match file_name::safe(&file.file_stem()?.to_string_lossy(), '_') {
        empty if empty.is_empty() => "file".to_owned(),
        stem => stem,
    };
    let extension = file
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (1..)
        .map(|n| match n {
            1 => dir.join(format!("{stem}{extension}")),
            n => dir.join(format!("{stem}-{n}{extension}")),
        })
        .find(|path| !taken.contains(path) && (!path.exists() || same_file(path, file)))
}

/// Tell if two files have the same content. An earlier collect can have made the copy.
fn same_file(a: &Path, b: &Path) -> bool {
    let size = |p: &Path| fs::metadata(p).map(|m| m.len()).ok();
    size(a).is_some() && size(a) == size(b) && fs::read(a).ok() == fs::read(b).ok()
}
