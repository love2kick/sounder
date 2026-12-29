//! The check for unsaved changes: it compares the project file text with the text of the last save.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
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
    /// The revision of the project (see [`sounder_model::Project::revision`]).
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

/// The text of the last save, and the last answer of the check for unsaved changes.
pub(super) struct Unsaved {
    /// The project file text at the last save or open.
    saved_text: Arc<str>,
    /// The key of the saved text, or `None` when no save gave the saved text.
    saved_key: Option<DocumentKey>,
    /// The key, the result and the time of the last text compare, or `None` when the next
    /// check must compare the text.
    last: Option<(DocumentKey, bool, Instant)>,
    job: Option<DirtyJob>,
    /// The number of text compares.
    #[cfg(test)]
    checks: usize,
}

impl Default for Unsaved {
    fn default() -> Self {
        Self {
            saved_text: Arc::from(""),
            saved_key: None,
            last: None,
            job: None,
            #[cfg(test)]
            checks: 0,
        }
    }
}

impl Unsaved {
    /// The project file text at the last save or open.
    pub(super) fn saved_text(&self) -> &Arc<str> {
        &self.saved_text
    }

    /// Take `text` with the key `key` as the saved state.
    fn set_saved(&mut self, text: Arc<str>, key: DocumentKey) {
        self.saved_text = text;
        self.saved_key = Some(key);
        self.last = None;
        self.job = None;
    }

    /// Take a text that no save gives as the saved state: the project shows unsaved changes.
    pub(super) fn forget_saved(&mut self) {
        self.saved_text = Arc::from("");
        self.saved_key = None;
        self.last = None;
    }

    /// Give the answer for the project state `key` without a text compare, or `None`.
    fn known(&self, key: &DocumentKey) -> Option<bool> {
        if self.saved_key.as_ref() == Some(key) {
            return Some(false);
        }
        let (last, dirty, time) = self.last.as_ref()?;
        (last == key || (*dirty && time.elapsed() < DIRTY_CHECK_INTERVAL)).then_some(*dirty)
    }

    /// Take the result of a finished text compare.
    fn poll(&mut self) {
        let Some(job) = &self.job else {
            return;
        };
        match job.done.try_recv() {
            Ok(dirty) => {
                let Some(job) = self.job.take() else {
                    return;
                };
                self.last = Some((job.key, dirty, Instant::now()));
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => self.job = None,
        }
    }
}

/// What the tests ask.
#[cfg(test)]
impl Unsaved {
    /// The number of text compares.
    pub(super) fn checks(&self) -> usize {
        self.checks
    }

    /// Tell if a worker compares the text.
    pub(super) fn is_checking(&self) -> bool {
        self.job.is_some()
    }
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
        self.file.unsaved.poll();
        let key = self.document_key();
        if let Some(dirty) = self.file.unsaved.known(&key) {
            return dirty;
        }
        if self.file.unsaved.job.is_none() {
            self.start_dirty_job(key.clone());
            self.file.unsaved.poll();
        }
        self.file
            .unsaved
            .last
            .as_ref()
            .filter(|(last, ..)| *last == key)
            .is_none_or(|(_, dirty, _)| *dirty)
    }

    /// Start the text compare for unsaved changes of the state `key`.
    fn start_dirty_job(&mut self, key: DocumentKey) {
        #[cfg(test)]
        {
            self.file.unsaved.checks += 1;
        }
        let make = self.text_maker(self.file.path.as_deref().and_then(Path::parent));
        let saved = Arc::clone(&self.file.unsaved.saved_text);
        let wake = self.wake.clone();
        let (tx, rx) = mpsc::channel();
        let work = move || {
            let dirty = make().is_ok_and(|text| *text != *saved);
            let _ = tx.send(dirty);
            wake.wake();
        };
        self.file.run_text_job(work);
        self.file.unsaved.job = Some(DirtyJob { key, done: rx });
    }

    /// Take `text`, the project file text of the current state, as the saved state.
    pub(super) fn set_saved_text(&mut self, text: Arc<str>) {
        let key = self.document_key();
        self.file.unsaved.set_saved(text, key);
    }

    /// Give the project file text, for tests that check the saved values.
    #[cfg(test)]
    pub(crate) fn project_file_text(&self) -> String {
        self.document_text().unwrap()
    }

    /// Make the next check for unsaved changes compare the text.
    pub(in crate::controller) fn forget_dirty_check(&mut self) {
        self.file.unsaved.last = None;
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
        let id = self.file.id;
        Box::new(move || {
            drop_equal(&mut project);
            let (mut file, _) = ProjectFile::new(&project, transport, base.as_deref());
            file.id = Some(id);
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
        // The mappings of the program buttons are not in the file.
        let midi = self.learn.map.iter().filter(|(_, t)| !t.is_program());
        midi.for_each(|mapping| mapping.hash(&mut hasher));
        let keys = self.learn.keys.iter().filter(|(_, t)| !t.is_program());
        keys.for_each(|mapping| mapping.hash(&mut hasher));
        self.file.path.hash(&mut hasher);
        DocumentKey {
            revision: self.saved_project().revision(),
            transport: transport_file(&self.settings),
            mappings: hasher.finish(),
            notes: self.notes.revision(),
        }
    }
}
