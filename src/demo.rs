//! The demo project: CC0 loops and one-shots, arranged at 120 BPM.
//!
//! Sounder opens the demo at the start when the command line has no files.
//! The demo is a normal project file, `demo/demo.sounder`, with relative paths
//! to the audio files in `demo/audio`. `demo/SOURCES.md` gives the origin and
//! the license of each file.
//!
//! The demo opens as a template: after the load it has no file, so a save asks
//! for a new path and the demo folder does not change.

use std::path::PathBuf;

/// The project file of the demo in the demo folder.
pub const PROJECT_FILE: &str = "demo.sounder";

/// The name of the demo project for people.
pub const NAME: &str = "Demo";

/// Find the demo folder (see [`crate::program_folder::find`]). Gives `None`
/// if no folder has the demo project file.
pub fn find_dir() -> Option<PathBuf> {
    crate::program_folder::find("demo", |dir| dir.join(PROJECT_FILE).is_file())
}

#[cfg(test)]
mod tests;
