//! The check for unsaved changes: it compares the project file text with the text of the last save.

use std::path::Path;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use sounder_model::{ProjectFile, TransportFile};

use super::{TextMaker, transport_file};
use crate::controller::Controller;
use crate::controller::compare::saved::drop_equal;

/// The shortest time between two text compares while the project has changes.
const DIRTY_CHECK_INTERVAL: Duration = Duration::from_millis(500);

/// What the project file text depends on. The check for unsaved changes
/// compares this key and makes the text only when the key changed.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct DocumentKey {
    /// The revision of the project (see [`Project::revision`]).
    revision: u64,
    transport: TransportFile,
    /// A hash of the MIDI and key mappings and of the file path: the window
    /// asks for the key in each frame, and a hash needs no copy of them.
    mappings: u64,
    /// The number of changes of the notes.
    notes: u64,
}

/// The text compare of the check for unsaved changes on a worker thread.
pub(super) struct DirtyJob {
    /// The key of the project state of the text.
    key: DocumentKey,
    /// Gives `true` if the text differs from the saved text.
    done: Receiver<bool>,
}

impl Controller {
    /// Tell if the project has changes after the last save.
    ///
    /// The window asks each frame, so the check is fast and never waits:
    /// - The key of the saved text gives "no changes" (also after an undo
    ///   back to the saved state).
    /// - The key of the last text compare gives its result.
    /// - A project with changes stays "changed" for 500 ms without a compare,
    ///   so a fader drag does not make the text each frame.
    /// - Else a worker compares the project file text with the saved text.
    ///   Until it ends, the check gives "changed": the key is not the key of
    ///   the save, so a change is the likely answer.
    pub fn is_dirty(&mut self) -> bool {
        self.poll_dirty_job();
        let key = self.document_key();
        if self.file.saved_key.as_ref() == Some(&key) {
            return false;
        }
        if let Some((last, dirty, time)) = &self.file.dirty
            && (*last == key || (*dirty && time.elapsed() < DIRTY_CHECK_INTERVAL))
        {
            return *dirty;
        }
        if self.file.texts.dirty.is_none() {
            self.start_dirty_job(key);
            self.poll_dirty_job();
        }
        self.file
            .dirty
            .as_ref()
            .filter(|(last, ..)| *last == self.document_key())
            .is_none_or(|(_, dirty, _)| *dirty)
    }

    /// Start the text compare for unsaved changes of the state `key`.
    fn start_dirty_job(&mut self, key: DocumentKey) {
        #[cfg(test)]
        {
            self.file.text_checks += 1;
        }
        let make = self.text_maker(self.file.path.as_deref().and_then(Path::parent));
        let saved = Arc::clone(&self.file.saved_text);
        let wake = self.wake.clone();
        let (tx, rx) = mpsc::channel();
        let work = move || {
            let dirty = make().is_ok_and(|text| *text != *saved);
            let _ = tx.send(dirty);
            wake.wake();
        };
        if self.file.texts.inline {
            work();
        } else {
            thread::spawn(work);
        }
        self.file.texts.dirty = Some(DirtyJob { key, done: rx });
    }

    /// Take the result of a finished text compare for unsaved changes.
    fn poll_dirty_job(&mut self) {
        let Some(job) = &self.file.texts.dirty else {
            return;
        };
        match job.done.try_recv() {
            Ok(dirty) => {
                let Some(job) = self.file.texts.dirty.take() else {
                    return;
                };
                self.file.dirty = Some((job.key, dirty, Instant::now()));
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.file.texts.dirty = None,
        }
    }

    /// Give the project file text, for tests that check the saved values.
    #[cfg(test)]
    pub(crate) fn project_file_text(&self) -> String {
        self.document_text().unwrap()
    }

    /// Make the next check for unsaved changes compare the text.
    pub(in crate::controller) fn forget_dirty_check(&mut self) {
        self.file.dirty = None;
    }

    /// Make the work that gives the project file text of the current state
    /// for the project folder `base`. The window thread copies the project
    /// (the audio and the MIDI data are shared), the work runs on any thread.
    pub(super) fn text_maker(&self, base: Option<&Path>) -> TextMaker {
        let mut project = self.project_to_save();
        let transport = transport_file(&self.settings);
        let base = base.map(Path::to_owned);
        let midi_map = self.midi_map();
        let key_map = self.key_map();
        let (notes, last_edits) = self.notes.for_file();
        Box::new(move || {
            drop_equal(&mut project);
            let (mut file, _) = ProjectFile::new(&project, transport, base.as_deref());
            file.midi_map = midi_map;
            file.key_map = key_map;
            file.notes = notes;
            file.last_edits = last_edits;
            file.to_text().map_err(|e| e.to_string())
        })
    }

    /// Give the key of the current project file text.
    pub(super) fn document_key(&self) -> DocumentKey {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        self.learn.map.hash(&mut hasher);
        self.learn.keys.hash(&mut hasher);
        self.file.path.hash(&mut hasher);
        DocumentKey {
            revision: self.saved_project().revision(),
            transport: transport_file(&self.settings),
            mappings: hasher.finish(),
            notes: self.notes.revision(),
        }
    }
}
