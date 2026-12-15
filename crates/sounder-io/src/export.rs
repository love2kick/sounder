//! WAV files for the export of a render.
//!
//! The writer writes into a temporary file in the target folder and renames it
//! at the end. Thus the target path never has a half-written file, and an
//! export that stops early leaves no file.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};

/// The sample format of an exported WAV file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WavFormat {
    /// 16-bit integer samples.
    Int16,
    /// 24-bit integer samples.
    #[default]
    Int24,
    /// 32-bit float samples. Values above full scale stay unchanged.
    Float32,
}

impl WavFormat {
    /// All formats, in the order of the menu.
    pub const ALL: [Self; 3] = [Self::Int16, Self::Int24, Self::Float32];

    /// The short name: `16`, `24` or `32f`.
    pub fn label(self) -> &'static str {
        match self {
            Self::Int16 => "16",
            Self::Int24 => "24",
            Self::Float32 => "32f",
        }
    }

    /// Read a short name (see [`WavFormat::label`]). `32` also gives 32-bit float.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "16" => Some(Self::Int16),
            "24" => Some(Self::Int24),
            "32" | "32f" => Some(Self::Float32),
            _ => None,
        }
    }

    fn spec(self, sample_rate: u32, channels: u16) -> hound::WavSpec {
        let (bits_per_sample, sample_format) = match self {
            Self::Int16 => (16, hound::SampleFormat::Int),
            Self::Int24 => (24, hound::SampleFormat::Int),
            Self::Float32 => (32, hound::SampleFormat::Float),
        };
        hound::WavSpec {
            channels,
            sample_rate,
            bits_per_sample,
            sample_format,
        }
    }
}

impl fmt::Display for WavFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Int16 => write!(f, "16-bit"),
            Self::Int24 => write!(f, "24-bit"),
            Self::Float32 => write!(f, "32-bit float"),
        }
    }
}

/// A WAV file that an export writes.
pub struct WavExport {
    writer: Option<hound::WavWriter<BufWriter<File>>>,
    format: WavFormat,
    temp: PathBuf,
    path: PathBuf,
}

impl WavExport {
    /// Start a WAV file at `path`. The file appears at `path` only after [`WavExport::finish`].
    ///
    /// # Errors
    ///
    /// Gives an error if the folder does not exist or the file cannot be made.
    pub fn create(
        path: &Path,
        format: WavFormat,
        sample_rate: u32,
        channels: u16,
    ) -> io::Result<Self> {
        let name = path.file_name().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "the path has no file name")
        })?;
        let mut temp_name = std::ffi::OsString::from(".");
        temp_name.push(name);
        temp_name.push(format!(".{}.tmp", std::process::id()));
        let temp = path.with_file_name(temp_name);
        let writer = hound::WavWriter::create(&temp, format.spec(sample_rate, channels))
            .map_err(hound_error)?;
        Ok(Self {
            writer: Some(writer),
            format,
            temp,
            path: path.to_owned(),
        })
    }

    /// Write interleaved samples. Integer formats clamp the values to full scale.
    ///
    /// # Errors
    ///
    /// Gives an error if the write fails.
    pub fn write(&mut self, samples: &[f32]) -> io::Result<()> {
        let Some(writer) = &mut self.writer else {
            return Ok(());
        };
        for &sample in samples {
            let result = match self.format {
                WavFormat::Int16 => writer.write_sample(to_int(sample, 16) as i16),
                WavFormat::Int24 => writer.write_sample(to_int(sample, 24)),
                WavFormat::Float32 => writer.write_sample(sample),
            };
            result.map_err(hound_error)?;
        }
        Ok(())
    }

    /// Complete the file and move it to its path.
    ///
    /// # Errors
    ///
    /// Gives an error if the file cannot be completed or renamed.
    pub fn finish(mut self) -> io::Result<()> {
        if let Some(writer) = self.writer.take() {
            writer.finalize().map_err(hound_error)?;
        }
        fs::rename(&self.temp, &self.path)
    }
}

impl Drop for WavExport {
    fn drop(&mut self) {
        // Without `finish`, the export stopped: remove the temporary file.
        if self.writer.take().is_some() {
            let _ = fs::remove_file(&self.temp);
        }
    }
}

/// Give a sample as an integer with `bits` bits, rounded and clamped to full scale.
fn to_int(sample: f32, bits: u32) -> i32 {
    let full = ((1_i64 << (bits - 1)) - 1) as f32;
    let sample = if sample.is_nan() { 0.0 } else { sample };
    (sample.clamp(-1.0, 1.0) * full).round() as i32
}

fn hound_error(error: hound::Error) -> io::Error {
    match error {
        hound::Error::IoError(error) => error,
        other => io::Error::other(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("sounder-test-export-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    const SIGNAL: [f32; 6] = [0.0, 0.5, -0.5, 1.0, -1.5, 0.25];

    #[test]
    fn each_format_has_its_header_and_values() {
        let dir = dir("formats");
        for format in WavFormat::ALL {
            let path = dir.join(format!("{}.wav", format.label()));
            let mut export = WavExport::create(&path, format, 44_100, 2).unwrap();
            export.write(&SIGNAL).unwrap();
            export.finish().unwrap();

            let mut reader = hound::WavReader::open(&path).unwrap();
            let spec = reader.spec();
            assert_eq!((spec.sample_rate, spec.channels), (44_100, 2));
            assert_eq!(reader.duration(), 3);
            let values: Vec<f32> = match format {
                WavFormat::Int16 => {
                    assert_eq!(
                        (spec.bits_per_sample, spec.sample_format),
                        (16, hound::SampleFormat::Int)
                    );
                    reader
                        .samples::<i32>()
                        .map(|s| s.unwrap() as f32 / 32_767.0)
                        .collect()
                }
                WavFormat::Int24 => {
                    assert_eq!(
                        (spec.bits_per_sample, spec.sample_format),
                        (24, hound::SampleFormat::Int)
                    );
                    reader
                        .samples::<i32>()
                        .map(|s| s.unwrap() as f32 / 8_388_607.0)
                        .collect()
                }
                WavFormat::Float32 => {
                    assert_eq!(
                        (spec.bits_per_sample, spec.sample_format),
                        (32, hound::SampleFormat::Float)
                    );
                    reader.samples::<f32>().map(Result::unwrap).collect()
                }
            };
            // Integer formats clamp -1.5 to -1. Float keeps it.
            let expected: Vec<f32> = SIGNAL
                .iter()
                .map(|&s| {
                    if format == WavFormat::Float32 {
                        s
                    } else {
                        s.clamp(-1.0, 1.0)
                    }
                })
                .collect();
            for (value, expected) in values.iter().zip(&expected) {
                assert!(
                    (value - expected).abs() < 1e-4,
                    "{format}: {value} != {expected}"
                );
            }
        }
    }

    #[test]
    fn unfinished_export_leaves_no_file() {
        let dir = dir("unfinished");
        let path = dir.join("mix.wav");
        let mut export = WavExport::create(&path, WavFormat::Int16, 48_000, 2).unwrap();
        export.write(&SIGNAL).unwrap();
        drop(export);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    }

    #[test]
    fn formats_parse_their_labels() {
        for format in WavFormat::ALL {
            assert_eq!(WavFormat::parse(format.label()), Some(format));
        }
        assert_eq!(WavFormat::parse("32"), Some(WavFormat::Float32));
        assert_eq!(WavFormat::parse("8"), None);
    }
}
