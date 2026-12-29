//! The audio files of the project: their load after an open, missing files, relink and collect.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sounder_core::file_name;
use sounder_engine::TrackId;
use sounder_model::{ClipModel, SlotClip, TimelineContent};

use crate::controller::{Controller, ImportKind, NoticeKind};
use crate::project_io;

/// The audio files of an opened project that are not there yet.
#[derive(Default)]
pub(super) struct AudioFiles {
    /// The files that a load did not find.
    missing: Vec<PathBuf>,
    /// The files that wait for a running output.
    waiting: Vec<(PathBuf, ImportKind)>,
    /// Tells if the user got the notice about warped clips that stream from
    /// disk after the last load.
    stream_warp_told: bool,
}

impl Controller {
    /// The audio files that the last load did not find.
    pub fn missing_files(&self) -> &[PathBuf] {
        &self.file.audio.missing
    }

    /// Copy all audio files of the project (see [`sounder_model::Project::files`]) into the `audio`
    /// folder next to `path`, then save the project to `path`. The source files do not change.
    ///
    /// # Errors
    ///
    /// Gives a message if the save fails. A file that cannot be copied gives a notice.
    pub fn collect_and_save(&mut self, path: PathBuf) -> Result<PathBuf, String> {
        self.stop_try();
        let path = project_io::with_project_extension(path);
        file_name::check_path(&path)?;
        let folder = path.parent().unwrap_or(Path::new(".")).join("audio");
        // The sample zones of a running plugin can be newer than those of the project.
        self.store_plugin_states();
        let files = self.project.files();
        let (copied, errors) = project_io::copy_files(&files, &folder);
        for error in errors {
            self.notice(NoticeKind::Error, error);
        }
        let count = copied.len();
        self.copy_impulse_audio(&copied);
        self.apply_everywhere(|project| project_io::replace_files(project, &copied));
        // The save takes the paths of the zones from the plugins that run.
        self.sync_plugin_zones();
        let saved = self.save_project(Some(path))?;
        self.notice(
            NoticeKind::Info,
            format!("Copied {count} file(s) into {}.", folder.display()),
        );
        Ok(saved)
    }

    /// Use the file `new` for all clips and samples of the file `old`, and load it.
    ///
    /// # Errors
    ///
    /// Gives a message if the audio output does not run.
    pub fn relink(&mut self, old: &Path, new: PathBuf) -> Result<(), String> {
        let paths = HashMap::from([(old.to_owned(), new.clone())]);
        self.store_plugin_states();
        self.apply_everywhere(|project| project_io::replace_files(project, &paths));
        self.sync_plugin_zones();
        self.file.audio.missing.retain(|f| f != old);
        let samples = self.samples_of(&new);
        self.start_project_import(new.clone(), ImportKind::Open)?;
        for (track, index) in samples {
            self.start_project_import(new.clone(), ImportKind::ReloadSample(track, index))?;
        }
        if self.project.impulse_files().contains(&new) {
            // The new graph loads the impulse.
            self.rebuild_graph();
        }
        Ok(())
    }

    /// Give the samples of the file `file`: the track and the index of the sample.
    fn samples_of(&self, file: &Path) -> Vec<(TrackId, usize)> {
        let mut found = Vec::new();
        for track in self.project.tracks() {
            let samples = track.instrument.iter().flat_map(|i| i.samples.iter());
            for (index, sample) in samples.enumerate() {
                if sample.as_ref().and_then(|s| s.file.as_deref()) == Some(file) {
                    found.push((track.id, index));
                }
            }
        }
        found
    }

    /// Forget the list of missing files. Their clips stay silent and keep their paths.
    pub fn skip_missing(&mut self) {
        self.file.audio.missing.clear();
    }

    /// Start an import for a project load, or keep it for the next audio start.
    pub(in crate::controller) fn start_project_import(
        &mut self,
        file: PathBuf,
        kind: ImportKind,
    ) -> Result<(), String> {
        match self.sample_rate() {
            Some(rate) => {
                self.importer.start(file, kind, rate);
                Ok(())
            }
            None => {
                self.file.audio.waiting.push((file, kind));
                Err("The audio output does not run. The file loads when it starts.".into())
            }
        }
    }

    /// Start the imports that wait for the audio output. `start_audio` calls this.
    pub(crate) fn start_waiting_imports(&mut self, rate: u32) {
        for (file, kind) in std::mem::take(&mut self.file.audio.waiting) {
            self.importer.start(file, kind, rate);
        }
    }

    /// Put the audio of a project load into all clips and slots of the file.
    ///
    /// The frame values change by the rate ratio. Gives `true` if a clip changed.
    pub(in crate::controller) fn fill_opened_audio(
        &mut self,
        path: &Path,
        clip: &ClipModel,
        frames: u64,
    ) -> bool {
        let mut changed = false;
        let mut warped = false;
        let rescaled = |old: &ClipModel| {
            let ratio = f64::from(clip.sample_rate) / f64::from(old.sample_rate);
            ClipModel {
                params: old.params.rescaled(ratio, frames),
                ..clip.clone()
            }
        };
        self.apply_everywhere(|project| {
            for timeline_clip in project.clips_mut() {
                if timeline_clip.file.as_deref() != Some(path) {
                    continue;
                }
                if let TimelineContent::Audio(audio) = &mut timeline_clip.content {
                    audio.clip = rescaled(&audio.clip);
                    audio.stretched = None;
                    warped |= audio.warp.is_some();
                    changed = true;
                }
            }
            let ids: Vec<_> = project.tracks().iter().map(|t| t.id).collect();
            for id in ids {
                let Some(track) = project.track_mut(id) else {
                    continue;
                };
                for slot in track.slots.iter_mut().flatten() {
                    if slot.file.as_deref() == Some(path)
                        && let SlotClip::Audio(old) = &mut slot.clip
                    {
                        old.clip = rescaled(&old.clip);
                        old.stretched = None;
                        warped |= old.warp.is_some();
                        changed = true;
                    }
                }
            }
        });
        if warped
            && matches!(clip.source, sounder_model::ClipSource::Stream(_))
            && !self.file.audio.stream_warp_told
        {
            self.file.audio.stream_warp_told = true;
            self.notice(
                NoticeKind::Info,
                "A warped clip streams from disk: it follows the tempo with a real-time \
                 stretch of less quality. For the best sound, set a higher \
                 \"Stream from disk above\" length in Settings and open the project again."
                    .into(),
            );
        }
        changed
    }

    /// Remember a file of a project load that did not load.
    pub(in crate::controller) fn add_missing(&mut self, path: PathBuf) {
        if !self.file.audio.missing.contains(&path) {
            self.file.audio.missing.push(path);
        }
    }
}
