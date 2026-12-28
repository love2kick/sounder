//! The files that an agent can use: its folders, and the browser entries of them.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::browser::{self, BrowserItem, Catalog, ScanInput};
use crate::controller::Controller;
use crate::mcp::paths::{AgentPath, Roots};

/// The folders that an agent can use, and the browser entries that it sees.
pub(in crate::mcp) struct Files {
    roots: Roots,
    /// The browser entries, read at the first use.
    catalog: Option<Catalog>,
}

impl Files {
    /// Give the files of the allowed folders `roots`.
    pub(super) fn new(roots: Roots) -> Self {
        Self {
            roots,
            catalog: None,
        }
    }

    /// Set the folders that the user allows.
    pub(super) fn set_allowed(&mut self, allowed: Vec<PathBuf>) {
        self.roots.allowed = allowed;
        self.catalog = None;
    }

    /// The folders that the user allows, next to the project folder and the data folder.
    pub(super) fn allowed(&self) -> &[PathBuf] {
        &self.roots.allowed
    }

    /// Check a path of the input and give the full path.
    ///
    /// # Errors
    ///
    /// Gives a message for a path outside the allowed folders.
    pub(in crate::mcp) fn path(&self, c: &Controller, path: &AgentPath) -> Result<PathBuf, String> {
        self.roots.check(path, c.project_path())
    }

    /// Check a path of the input that the agent can leave out.
    ///
    /// # Errors
    ///
    /// Gives a message for a path outside the allowed folders.
    pub(in crate::mcp) fn optional_path(
        &self,
        c: &Controller,
        path: Option<&AgentPath>,
    ) -> Result<Option<PathBuf>, String> {
        path.map(|path| self.path(c, path)).transpose()
    }

    /// Check the files of the sample zones of a synth patch (`zones[*].file`)
    /// and put their full paths in place: only files in the allowed folders.
    ///
    /// # Errors
    ///
    /// Gives a message for a file outside the allowed folders.
    pub(in crate::mcp) fn check_zones(
        &self,
        c: &Controller,
        patch: &mut Value,
    ) -> Result<(), String> {
        let Some(zones) = patch.get_mut("zones").and_then(Value::as_array_mut) else {
            return Ok(());
        };
        for zone in zones {
            if let Some(file) = zone.get_mut("file")
                && let Some(path) = file.as_str()
            {
                let checked = self.path(c, &path.into())?;
                *file = Value::String(checked.to_string_lossy().into_owned());
            }
        }
        Ok(())
    }

    /// Give the browser entries.
    pub(in crate::mcp) fn catalog(&mut self, c: &Controller) -> &Catalog {
        self.catalog
            .get_or_insert_with(|| browser::scan(&ScanInput::new(c, self.roots.allowed.clone())))
    }

    /// Read the folders again and give the browser entries: an agent can save presets.
    pub(in crate::mcp) fn new_catalog(&mut self, c: &Controller) -> &Catalog {
        self.catalog = None;
        self.catalog(c)
    }

    /// Give the file of a preset from its browser key.
    ///
    /// # Errors
    ///
    /// Gives a message for a key that is not a preset of the browser.
    pub(in crate::mcp) fn preset_path(
        &mut self,
        c: &Controller,
        key: &str,
    ) -> Result<PathBuf, String> {
        match self.catalog(c).find(key).map(|e| &e.item) {
            Some(BrowserItem::Preset { path, .. }) => Ok(path.clone()),
            Some(_) => Err(format!(
                "`{key}` is not a preset. Use browser_search with the category presets."
            )),
            None => Err(format!(
                "No browser entry has the key `{key}`. Use browser_search."
            )),
        }
    }

    /// Give the browser key of a file that the agent can use.
    ///
    /// # Errors
    ///
    /// Gives a message for a path outside the allowed folders, or a file that the browser
    /// does not show.
    pub(in crate::mcp) fn file_key(
        &self,
        c: &Controller,
        path: &AgentPath,
    ) -> Result<String, String> {
        let path = self.plain_path(c, path)?;
        if !path.is_file() {
            return Err(format!("There is no file {}.", path.display()));
        }
        let item = browser::file_item(&path);
        item.map(|item| item.key()).ok_or_else(|| {
            format!(
                "{} is not an audio file, a MIDI file, a kit or a preset.",
                path.display()
            )
        })
    }

    /// Check a path and give it in the form of the browser keys: without `.` and double slashes.
    ///
    /// # Errors
    ///
    /// Gives a message for a path outside the allowed folders.
    pub(in crate::mcp) fn plain_path(
        &self,
        c: &Controller,
        path: &AgentPath,
    ) -> Result<PathBuf, String> {
        Ok(Path::new(&self.path(c, path)?).components().collect())
    }
}
