//! The candidates: the browser items that a person or an agent put aside, to decide
//! among a few sounds and not among all.
//!
//! The controller has the list, so the window, the console and the agents change the same
//! one. The settings file keeps it: the window writes it with its settings, and Sounder
//! without a window writes each change to the file at once (see [`Candidates::in_file`]).

use std::path::{Path, PathBuf};

use crate::settings::Settings;

/// The most candidates.
pub const MAX_CANDIDATES: usize = 32;

/// The keys of the candidates (see `BrowserItem::key`) in the order of the adds.
#[derive(Debug, Default)]
pub struct Candidates {
    keys: Vec<String>,
    /// The settings file that gets each change, or `None` if the window keeps the settings.
    file: Option<PathBuf>,
}

impl Candidates {
    /// Make the list of a window: the window keeps the changes in its settings.
    pub fn new(mut keys: Vec<String>) -> Self {
        keys.truncate(MAX_CANDIDATES);
        Self { keys, file: None }
    }

    /// Make the list of a run without a window: each change goes to the settings file.
    pub fn in_file(keys: Vec<String>, file: Option<PathBuf>) -> Self {
        Self {
            file,
            ..Self::new(keys)
        }
    }

    /// The keys in the order of the adds.
    pub fn keys(&self) -> &[String] {
        &self.keys
    }

    /// Tell if the item with this key is a candidate.
    pub fn has(&self, key: &str) -> bool {
        self.keys.iter().any(|k| k == key)
    }

    /// Put items at the end of the list: all of them or none. An item that is in the list
    /// keeps its place.
    ///
    /// # Errors
    ///
    /// Gives a message if the list has no room, or the settings file cannot be written.
    pub fn add(&mut self, new: Vec<String>) -> Result<(), String> {
        let mut keys = self.keys.clone();
        for key in new {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        if keys.len() > MAX_CANDIDATES {
            return Err(if self.keys.len() == MAX_CANDIDATES {
                format!("Candidates is full ({MAX_CANDIDATES}). Remove one first.")
            } else {
                format!(
                    "Candidates has {} of {MAX_CANDIDATES} items: {} more do not fit.",
                    self.keys.len(),
                    keys.len() - self.keys.len()
                )
            });
        }
        self.set(keys)
    }

    /// Remove an item. Tell if it was in the list.
    ///
    /// # Errors
    ///
    /// Gives a message if the settings file cannot be written.
    pub fn remove(&mut self, key: &str) -> Result<bool, String> {
        let mut keys = self.keys.clone();
        keys.retain(|k| k != key);
        let removed = keys.len() < self.keys.len();
        self.set(keys).map(|()| removed)
    }

    /// Remove all items. Give the old list for [`Self::restore`].
    ///
    /// # Errors
    ///
    /// Gives a message if the settings file cannot be written.
    pub fn clear(&mut self) -> Result<Vec<String>, String> {
        let old = self.keys.clone();
        self.set(Vec::new()).map(|()| old)
    }

    /// Put the list `old` back before the items that came after its removal. The newest
    /// items go if both lists have no room.
    ///
    /// # Errors
    ///
    /// Gives a message if the settings file cannot be written.
    pub fn restore(&mut self, mut old: Vec<String>) -> Result<(), String> {
        let new: Vec<String> = self
            .keys
            .iter()
            .filter(|k| !old.contains(k))
            .cloned()
            .collect();
        old.extend(new);
        old.truncate(MAX_CANDIDATES);
        self.set(old)
    }

    /// Take a changed list, and write it to the file of a run without a window.
    fn set(&mut self, keys: Vec<String>) -> Result<(), String> {
        if keys == self.keys {
            return Ok(());
        }
        if let Some(file) = &self.file {
            write(file, &keys)?;
        }
        self.keys = keys;
        Ok(())
    }
}

/// Change only the candidates in the settings file. A file with an error stays as it is.
fn write(file: &Path, keys: &[String]) -> Result<(), String> {
    let mut settings = Settings::load(file)?;
    settings.candidates = keys.to_vec();
    settings.save(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(range: std::ops::Range<usize>) -> Vec<String> {
        range.map(|n| format!("sample:/{n}.wav")).collect()
    }

    #[test]
    fn the_list_keeps_its_order_and_has_a_limit() {
        let mut list = Candidates::default();
        list.add(keys(0..31)).unwrap();
        list.add(keys(3..4)).unwrap();
        assert_eq!(list.keys(), keys(0..31));
        // All or none.
        let error = list.add(keys(31..33)).unwrap_err();
        assert!(error.contains("31 of 32 items: 2 more"), "{error}");
        assert_eq!(list.keys().len(), 31);
        list.add(keys(31..32)).unwrap();
        assert_eq!(
            list.add(keys(32..33)).unwrap_err(),
            "Candidates is full (32). Remove one first."
        );
        assert_eq!(list.remove("sample:/0.wav"), Ok(true));
        assert_eq!(list.remove("sample:/0.wav"), Ok(false));
        assert!(!list.has("sample:/0.wav") && list.has("sample:/1.wav"));
        assert_eq!(Candidates::new(keys(0..40)).keys().len(), MAX_CANDIDATES);
    }

    #[test]
    fn a_cleared_list_comes_back_before_the_new_items() {
        let mut list = Candidates::new(keys(0..3));
        let old = list.clear().unwrap();
        assert!(list.keys().is_empty());
        list.add(keys(2..5)).unwrap();
        list.restore(old).unwrap();
        assert_eq!(list.keys(), keys(0..5));
    }

    /// Without a window the file gets each change, and keeps its other settings. A file
    /// that Sounder cannot read is not lost.
    #[test]
    fn a_run_without_a_window_writes_the_settings_file() {
        let dir = std::env::temp_dir().join(format!("sounder-candidates-{}", std::process::id()));
        let file = dir.join("settings.ron");
        let mut settings = Settings::default();
        "kick".clone_into(&mut settings.browser_search);
        settings.save(&file).unwrap();
        let mut list = Candidates::in_file(Vec::new(), Some(file.clone()));
        list.add(keys(0..2)).unwrap();
        let read = Settings::load(&file).unwrap();
        assert_eq!(read.candidates, keys(0..2));
        assert_eq!(read.browser_search, "kick");
        std::fs::write(&file, "no settings").unwrap();
        assert!(list.clear().is_err());
        assert_eq!(list.keys(), keys(0..2));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "no settings");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
