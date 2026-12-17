//! The factory impulse responses for the convolution reverb.
//!
//! The files in the `impulses` folder are the factory spaces of
//! [`sounder_dsp::effects::convolution::factory_impulse`] as 48 kHz stereo WAV
//! files. Sounder made them, so they are free of rights (CC0). The browser
//! shows them under "Samples", and a drop on a convolution reverb uses one.
//!
//! Run the tests with `SOUNDER_WRITE_IMPULSES=1` to write the files again.

use std::path::{Path, PathBuf};

/// The folder name of the factory impulses.
pub const FOLDER: &str = "impulses";

/// Find the folder of the factory impulses: next to the program, two folders
/// up from the program (`target/release`), or in the source tree.
pub fn find_dir() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        candidates.push(dir.join(FOLDER));
        if let Some(root) = dir.parent().and_then(Path::parent) {
            candidates.push(root.join(FOLDER));
        }
    }
    candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join(FOLDER));
    candidates.into_iter().find(|dir| dir.is_dir())
}

#[cfg(test)]
mod tests {
    use sounder_dsp::effects::convolution::{SPACES, factory_impulse};

    use super::*;

    /// The file of each factory space: "Room.wav", "Plate.wav", "Hall.wav".
    fn file_of(space: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(FOLDER)
            .join(format!("{space}.wav"))
    }

    #[test]
    fn factory_impulse_files_are_the_factory_spaces() {
        let write = std::env::var_os("SOUNDER_WRITE_IMPULSES").is_some();
        for (index, space) in SPACES.iter().enumerate() {
            let [left, right] = factory_impulse(index, 48_000.0);
            let path = file_of(space);
            if write {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                let spec = hound::WavSpec {
                    channels: 2,
                    sample_rate: 48_000,
                    bits_per_sample: 32,
                    sample_format: hound::SampleFormat::Float,
                };
                let mut writer = hound::WavWriter::create(&path, spec).unwrap();
                for (l, r) in left.iter().zip(&right) {
                    writer.write_sample(*l).unwrap();
                    writer.write_sample(*r).unwrap();
                }
                writer.finalize().unwrap();
            }
            let reader = hound::WavReader::open(&path).unwrap();
            assert_eq!(reader.spec().channels, 2, "{}", path.display());
            assert_eq!(reader.len() as usize, left.len() * 2, "{}", path.display());
        }
        assert!(find_dir().is_some());
    }
}
