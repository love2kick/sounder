//! Patch files: `.sounderpatch`, a [`Patch`] in RON with a format version.
//!
//! A file of a newer version gives an error. A file of an older version
//! loads with the defaults of the fields that it does not have. A load
//! clamps all values into their ranges (see [`Patch::normalized`]).

use std::path::Path;

use crate::model::{FORMAT_VERSION, Patch};

/// The file extension of a patch file.
pub const EXTENSION: &str = "sounderpatch";

/// An error of a patch file.
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    /// The file cannot be read or written.
    #[error("cannot use {path}: {source}")]
    Io {
        /// The file.
        path: String,
        /// The cause.
        source: std::io::Error,
    },
    /// The text is not a patch.
    #[error("the text is not a patch: {0}")]
    Parse(String),
    /// The file has a newer version.
    #[error(
        "the patch has format version {found}, this Sounder reads version {FORMAT_VERSION} or older"
    )]
    Newer {
        /// The version in the file.
        found: u32,
    },
}

/// Give the RON text of `patch` with this build's format version.
///
/// # Errors
///
/// Gives an error if the patch has a value that RON cannot write.
pub fn to_text(patch: &Patch) -> Result<String, FileError> {
    let patch = Patch {
        version: FORMAT_VERSION,
        ..patch.clone()
    };
    let config = ron::ser::PrettyConfig::new().new_line("\n").depth_limit(4);
    ron::ser::to_string_pretty(&patch, config).map_err(|e| FileError::Parse(e.to_string()))
}

/// Read a patch from RON text.
///
/// # Errors
///
/// Gives an error if the text is not a patch or has a newer version.
pub fn from_text(text: &str) -> Result<Patch, FileError> {
    let patch: Patch = ron::from_str(text).map_err(|e| FileError::Parse(e.to_string()))?;
    if patch.version > FORMAT_VERSION {
        return Err(FileError::Newer {
            found: patch.version,
        });
    }
    Ok(patch.normalized())
}

/// Write `patch` into the file `path`.
///
/// # Errors
///
/// Gives an error if the file cannot be written.
pub fn save(patch: &Patch, path: &Path) -> Result<(), FileError> {
    let text = to_text(patch)?;
    std::fs::write(path, text).map_err(|source| FileError::Io {
        path: path.display().to_string(),
        source,
    })
}

/// Read the patch file `path`.
///
/// # Errors
///
/// Gives an error if the file cannot be read, is not a patch or has a newer version.
pub fn load(path: &Path) -> Result<Patch, FileError> {
    let text = std::fs::read_to_string(path).map_err(|source| FileError::Io {
        path: path.display().to_string(),
        source,
    })?;
    from_text(&text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::factory;

    #[test]
    fn factory_patches_round_trip_through_files() {
        let dir = std::env::temp_dir().join("sounder-test-patch-files");
        std::fs::create_dir_all(&dir).unwrap();
        for patch in factory::all() {
            let path = dir.join(format!("{}.{EXTENSION}", patch.name));
            save(&patch, &path).unwrap();
            assert_eq!(load(&path).unwrap(), patch);
        }
        assert!(load(&dir.join("missing.sounderpatch")).is_err());
    }

    #[test]
    fn newer_and_bad_texts_give_errors() {
        let mut patch = factory::subtractive();
        patch.version = FORMAT_VERSION + 1;
        let text = ron::to_string(&patch).unwrap();
        assert!(matches!(from_text(&text), Err(FileError::Newer { .. })));
        assert!(matches!(from_text("(name: 3)"), Err(FileError::Parse(_))));
    }

    #[test]
    fn a_load_clamps_values_and_pads_params() {
        let mut patch = factory::subtractive();
        patch.voices = 200;
        patch.graph.modules[1].params = vec![99.0];
        let loaded = from_text(&ron::to_string(&patch).unwrap()).unwrap();
        assert_eq!(loaded.voices, crate::model::MAX_VOICES);
        let module = &loaded.graph.modules[1];
        assert_eq!(module.params.len(), module.kind.params().len());
        assert!(module.params[0] <= module.kind.params()[0].max);
    }
}
