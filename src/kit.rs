//! Drum kit files: the pad parameters and samples of a drum machine.
//!
//! A kit file (`.sounderkit`) is RON text. A sample in the folder of the kit
//! file (or in a folder below it) gets a relative path. Other samples get an
//! absolute path. See [`sounder_model::project_file::relative_path`].

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sounder_model::project_file::{relative_path, resolve_path, write_atomic};

/// The file extension of kit files.
pub const KIT_EXTENSION: &str = "sounderkit";

/// The format name in each kit file.
const FORMAT: &str = "sounder-kit";

/// The version of the kit format that this build writes.
const VERSION: u32 = 1;

/// A drum kit: parameters and sample files.
#[derive(Debug, Clone, PartialEq)]
pub struct Kit {
    /// The parameter values of the drum machine, in index order.
    pub params: Vec<f32>,
    /// The sample file of each pad, or `None`. Full paths.
    pub samples: Vec<Option<PathBuf>>,
}

/// The fields of a kit file.
#[derive(Serialize, Deserialize)]
struct KitFile {
    format: String,
    version: u32,
    params: Vec<f32>,
    #[serde(default)]
    samples: Vec<Option<PathBuf>>,
}

/// Read a kit file.
///
/// # Errors
///
/// Gives a message if the file cannot be read, is not a kit file, or has a newer version.
pub fn read_kit(path: &Path) -> Result<Kit, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    let file: KitFile = ron::from_str(&text)
        .map_err(|error| format!("{} is not a kit file: {error}", path.display()))?;
    if file.format != FORMAT {
        return Err(format!("{} is not a kit file.", path.display()));
    }
    if file.version > VERSION {
        return Err(format!(
            "{} has kit version {}. This Sounder reads version {VERSION} or older.",
            path.display(),
            file.version
        ));
    }
    let base = path.parent();
    Ok(Kit {
        params: file.params,
        samples: file
            .samples
            .into_iter()
            .map(|file| file.map(|file| resolve_path(&file, base)))
            .collect(),
    })
}

/// Write a kit file. The file is written atomically.
///
/// # Errors
///
/// Gives a message if the file cannot be written.
pub fn write_kit(path: &Path, kit: &Kit) -> Result<(), String> {
    let base = path.parent();
    let file = KitFile {
        format: FORMAT.into(),
        version: VERSION,
        params: kit.params.clone(),
        samples: kit
            .samples
            .iter()
            .map(|file| file.as_deref().map(|file| relative_path(file, base)))
            .collect(),
    };
    let text = ron::ser::to_string_pretty(&file, ron::ser::PrettyConfig::default())
        .map_err(|error| format!("Cannot write the kit: {error}"))?;
    write_atomic(path, &text).map_err(|error| format!("Cannot write {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kit_file_keeps_params_and_relative_samples() {
        let dir = std::env::temp_dir().join(format!("sounder-kit-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("samples")).unwrap();
        let path = dir.join("test.sounderkit");
        let kit = Kit {
            params: vec![36.0, 1.0, -3.5],
            samples: vec![Some(dir.join("samples/kick.wav")), None],
        };
        write_kit(&path, &kit).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"samples/kick.wav\""), "{text}");
        assert_eq!(read_kit(&path).unwrap(), kit);
        std::fs::write(&path, "(format: \"other\", version: 1, params: [])").unwrap();
        assert!(read_kit(&path).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn default_kit_in_demo_folder_reads() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/drums.sounderkit");
        let kit = read_kit(&path).unwrap();
        assert_eq!(kit.params.len(), sounder_dsp::drums::PARAM_COUNT);
        for file in kit.samples.iter().flatten() {
            assert!(file.is_file(), "missing {}", file.display());
        }
    }
}
