//! Drum kit files: the pad parameters and samples of a drum machine.
//!
//! A kit file (`.sounderkit`) is RON text. A sample in the folder of the kit
//! file (or in a folder below it) gets a relative path. Other samples get an
//! absolute path. See [`sounder_model::project_file::relative_path`].
//!
//! A drum machine preset can name a kit file (a `drumkit` line) or keep its
//! samples (`padsample` lines). See [`preset_kit`].

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sounder_model::project_file::{relative_path, resolve_path, write_atomic};

use crate::program_folder::present;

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
            .map(|file| file.map(|file| present(&resolve_path(&file, base))))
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
    let text = ron::ser::to_string_pretty(&file, ron::ser::PrettyConfig::new().new_line("\n"))
        .map_err(|error| format!("Cannot write the kit: {error}"))?;
    write_atomic(path, &text).map_err(|error| format!("Cannot write {}: {error}", path.display()))
}

/// The first word of the line of a drum machine preset that names a kit file.
const PRESET_KIT_WORD: &str = "drumkit";

/// The first word of the line of a drum machine preset with the sample of one pad.
const PRESET_SAMPLE_WORD: &str = "padsample";

/// Tell if `line` of a preset state is a `drumkit` or a `padsample` line.
pub fn is_preset_kit_line(line: &str) -> bool {
    [PRESET_KIT_WORD, PRESET_SAMPLE_WORD].iter().any(|word| {
        line.strip_prefix(word)
            .is_some_and(|rest| rest.starts_with(' '))
    })
}

/// Give a drum machine preset state without the values of the pad mutes and
/// the pad solos.
pub fn without_pad_mutes(state: &[u8]) -> Vec<u8> {
    use sounder_dsp::drums::{PADS, mute_param, params, solo_param};
    let mutes = &params()[mute_param(0)..=solo_param(PADS - 1)];
    let is_mute = |line: &str| {
        line.split_once(" = ")
            .is_some_and(|(name, _)| mutes.iter().any(|info| info.name == name))
    };
    String::from_utf8_lossy(state)
        .lines()
        .filter(|line| !is_mute(line))
        .flat_map(|line| [line, "\n"])
        .collect::<String>()
        .into_bytes()
}

/// Give the `padsample <pad> <path>` lines of the pads with a sample (pads count from 1).
pub fn encode_pad_samples(samples: &[Option<PathBuf>]) -> String {
    samples
        .iter()
        .enumerate()
        .filter_map(|(pad, file)| {
            let file = file.as_ref()?;
            Some(format!(
                "{PRESET_SAMPLE_WORD} {} {}\n",
                pad + 1,
                file.display()
            ))
        })
        .collect()
}

/// Give the kit of a drum machine preset state: the kit file of its
/// `drumkit` line, or a kit without parameters with the samples of its
/// `padsample` lines. `None` if the state has none of these lines: the
/// pads keep their samples. The paths must be full paths (see
/// [`map_preset_kit_paths`]).
///
/// # Errors
///
/// Gives a message if the kit file cannot be read or a `padsample` line has no pad number.
pub fn preset_kit(state: &str) -> Result<Option<Kit>, String> {
    let mut samples: Vec<Option<PathBuf>> = Vec::new();
    for line in state.lines() {
        if let Some(path) = word_rest(line, PRESET_KIT_WORD) {
            return read_kit(Path::new(path)).map(Some);
        }
        if let Some(rest) = word_rest(line, PRESET_SAMPLE_WORD) {
            let (pad, path) = rest
                .split_once(' ')
                .and_then(|(pad, path)| Some((pad.parse::<usize>().ok()?.checked_sub(1)?, path)))
                .ok_or_else(|| format!("The preset line `{line}` has no pad number."))?;
            if samples.len() <= pad {
                samples.resize(pad + 1, None);
            }
            samples[pad] = Some(PathBuf::from(path));
        }
    }
    Ok((!samples.is_empty()).then_some(Kit {
        params: Vec::new(),
        samples,
    }))
}

/// Give `state` with the path of each `drumkit` and `padsample` line
/// changed by `change`, or `None` if it has no such line.
pub fn map_preset_kit_paths(state: &str, change: impl Fn(&Path) -> PathBuf) -> Option<String> {
    let mut changed = false;
    let text = state
        .lines()
        .map(|line| {
            let new = if let Some(path) = word_rest(line, PRESET_KIT_WORD) {
                format!("{PRESET_KIT_WORD} {}", change(Path::new(path)).display())
            } else if let Some((pad, path)) =
                word_rest(line, PRESET_SAMPLE_WORD).and_then(|rest| rest.split_once(' '))
            {
                let path = change(Path::new(path));
                format!("{PRESET_SAMPLE_WORD} {pad} {}", path.display())
            } else {
                return format!("{line}\n");
            };
            changed = true;
            format!("{new}\n")
        })
        .collect();
    changed.then_some(text)
}

/// Give the text after `word` and one space at the start of `line`.
fn word_rest<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    line.strip_prefix(word)?.strip_prefix(' ')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kit_file_keeps_params_and_relative_samples() {
        let dir = sounder_test_dir::TestDir::new("kit");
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
    }

    #[test]
    fn preset_lines_name_a_kit_or_keep_samples() {
        let samples = vec![
            Some(PathBuf::from("/s/kick.wav")),
            None,
            Some("/s/a b.wav".into()),
        ];
        let state = format!("Pad 1 Drive = 9\n{}", encode_pad_samples(&samples));
        assert!(state.contains("padsample 3 /s/a b.wav\n"), "{state}");
        let kit = preset_kit(&state).unwrap().unwrap();
        assert!(kit.params.is_empty());
        assert_eq!(kit.samples, samples);
        let relative =
            map_preset_kit_paths(&state, |p| p.strip_prefix("/s").unwrap().into()).unwrap();
        assert!(relative.contains("padsample 1 kick.wav\n") && relative.starts_with("Pad 1"));
        assert!(map_preset_kit_paths("Pad 1 Drive = 9\n", Path::to_path_buf).is_none());
        assert!(preset_kit("Pad 1 Drive = 9\n").unwrap().is_none());
        assert!(preset_kit("padsample x /a.wav").is_err());
        assert!(preset_kit("drumkit /no/such.sounderkit").is_err());
        assert!(is_preset_kit_line("drumkit a") && !is_preset_kit_line("kit 1 (routes:[])"));
    }

    #[test]
    fn a_kit_finds_the_sounds_of_a_deleted_installation() {
        let dir = sounder_test_dir::TestDir::new("old-kit");
        let path = dir.join("test.sounderkit");
        let gone = |name: &str| Some(dir.join("sounder-0.6.2/impulses").join(name));
        let kit = Kit {
            params: Vec::new(),
            samples: vec![gone("Hall.wav"), gone("My sound.wav")],
        };
        write_kit(&path, &kit).unwrap();
        let hall = crate::impulses::find_dir().map(|dir| dir.join("Hall.wav"));
        let read = read_kit(&path).unwrap();
        assert_eq!(read.samples, [hall, gone("My sound.wav")]);
    }

    #[test]
    fn default_kit_in_demo_folder_reads() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/drums.sounderkit");
        let kit = read_kit(&path).unwrap();
        // A kit file before phase 163: its last value is the volume.
        assert_eq!(kit.params.len(), sounder_dsp::drums::VOLUME + 1);
        for file in kit.samples.iter().flatten() {
            assert!(file.is_file(), "missing {}", file.display());
        }
    }
}
