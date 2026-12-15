//! The demo project: CC0 loops and one-shots, arranged at 120 BPM.
//!
//! Sounder opens the demo at the start when the command line has no files.
//! The demo is a normal project file, `demo/demo.sounder`, with relative paths
//! to the audio files in `demo/audio`. `demo/SOURCES.md` gives the origin and
//! the license of each file.
//!
//! The demo opens as a template: after the load it has no file, so a save asks
//! for a new path and the demo folder does not change.

use std::path::{Path, PathBuf};

/// The project file of the demo in the demo folder.
pub const PROJECT_FILE: &str = "demo.sounder";

/// The name of the demo project for people.
pub const NAME: &str = "Demo";

/// Find the demo folder.
///
/// Sounder looks in `demo` next to the program, two folders up from the
/// program (`target/release` in the source tree), and in the source tree of
/// this build. Gives `None` if no folder has the demo project file.
pub fn find_dir() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let mut candidates = Vec::new();
    if let Some(dir) = &exe_dir {
        candidates.push(dir.join("demo"));
        if let Some(root) = dir.parent().and_then(Path::parent) {
            candidates.push(root.join("demo"));
        }
    }
    candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("demo"));
    candidates
        .into_iter()
        .find(|dir| dir.join(PROJECT_FILE).is_file())
}

#[cfg(test)]
mod tests {
    use sounder_io::import::{ImportOptions, import_audio_file};
    use sounder_model::{AutomationTarget, InstrumentKind, LoadedProject, TimelineContent};

    use super::*;
    use crate::controller::read_project;

    fn source_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("demo")
    }

    fn demo() -> LoadedProject {
        read_project(&source_dir().join(PROJECT_FILE)).unwrap()
    }

    #[test]
    fn source_tree_has_demo_project_and_sources() {
        assert!(source_dir().join(PROJECT_FILE).is_file());
        assert!(source_dir().join("SOURCES.md").is_file());
    }

    #[test]
    fn all_demo_files_exist_in_demo_folder() {
        let loaded = demo();
        assert!(!loaded.files.is_empty());
        for file in &loaded.files {
            assert!(file.is_file(), "missing {}", file.display());
            assert!(
                file.starts_with(source_dir().join("audio")),
                "{}",
                file.display()
            );
        }
    }

    #[test]
    fn demo_has_tracks_scenes_effects_and_automation() {
        let loaded = demo();
        let project = &loaded.project;
        assert_eq!(loaded.transport.tempo, 120.0);
        assert!(loaded.transport.loop_enabled);
        assert_eq!(project.tracks().len(), 11);
        assert_eq!(project.scenes().len(), 3);
        assert_eq!(project.returns()[0].devices.len(), 2);
        // Each scene has at least one clip.
        for scene in 0..project.scenes().len() {
            assert!(project.tracks().iter().any(|t| t.slots[scene].is_some()));
        }
        let chords = project.tracks().iter().find(|t| t.is_midi()).unwrap();
        assert!(chords.armed);
        assert!(
            chords
                .automation
                .iter()
                .any(|lane| matches!(lane.target, AutomationTarget::Instrument(_)))
        );
        let drums = project
            .tracks()
            .iter()
            .find_map(|t| {
                t.instrument
                    .as_ref()
                    .filter(|i| i.kind == InstrumentKind::Drums)
            })
            .unwrap();
        assert_eq!(drums.params.len(), sounder_dsp::drums::PARAM_COUNT);
        assert!(drums.samples.iter().flatten().count() >= 8);
        // The arrangement ends in the transport loop.
        assert!(project.arrangement_end(120.0) <= loaded.transport.loop_end);
    }

    #[test]
    fn loops_are_whole_bars_at_demo_tempo() {
        let loaded = demo();
        let options = ImportOptions {
            sample_rate: 44_100,
            cache_dir: std::env::temp_dir().join("sounder-test-demo"),
            stream_threshold: u64::MAX,
        };
        // One bar of 4/4 at 120 BPM is 2 seconds.
        let frames_per_bar = 2 * 44_100;
        let looped: Vec<_> = loaded
            .project
            .tracks()
            .iter()
            .flat_map(|t| &t.clips)
            .filter(|c| matches!(&c.content, TimelineContent::Audio(a) if a.clip.params.looped))
            .filter_map(|c| c.file.clone())
            .collect();
        assert!(!looped.is_empty());
        for file in looped {
            let audio = import_audio_file(&file, &options).unwrap();
            assert_eq!(audio.frames % frames_per_bar, 0, "{}", file.display());
        }
    }
}
