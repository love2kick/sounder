//! The paths and the browser keys of an agent: only files that it can use.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::Agent;
use crate::browser::{self, Catalog, ScanInput};
use crate::controller::Controller;

impl Agent {
    /// Check a path of the input.
    pub(in crate::mcp) fn path(&self, c: &Controller, path: &str) -> Result<PathBuf, String> {
        self.roots.check(path, c.project_path())
    }

    /// Check the files of the sample zones of a synth patch (`zones[*].file`)
    /// and put their full paths in place: only files in the allowed folders.
    pub(in crate::mcp) fn check_zone_files(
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
                let checked = self.path(c, path)?;
                *file = Value::String(checked.to_string_lossy().into_owned());
            }
        }
        Ok(())
    }

    /// Give the file of a preset from its browser key.
    pub(in crate::mcp) fn preset_path(
        &mut self,
        c: &Controller,
        key: &str,
    ) -> Result<PathBuf, String> {
        match self.catalog(c).find(key).map(|e| &e.item) {
            Some(browser::BrowserItem::Preset { path, .. }) => Ok(path.clone()),
            Some(_) => Err(format!(
                "`{key}` is not a preset. Use browser_search with the category presets."
            )),
            None => Err(format!(
                "No browser entry has the key `{key}`. Use browser_search."
            )),
        }
    }

    pub(in crate::mcp) fn catalog(&mut self, c: &Controller) -> &Catalog {
        self.catalog
            .get_or_insert_with(|| browser::scan(&ScanInput::new(c, self.roots.allowed.clone())))
    }

    /// Give the browser key of a file that the agent can use.
    pub(in crate::mcp) fn file_key(&self, c: &Controller, path: &str) -> Result<String, String> {
        let path = plain_path(&self.path(c, path)?);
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
}

/// Give a path in the form of the browser keys: without `.` and double slashes.
pub(in crate::mcp) fn plain_path(path: &Path) -> PathBuf {
    path.components().collect()
}
