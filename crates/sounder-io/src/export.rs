//! WAV, FLAC and MP3 files for the export of a render.
//!
//! The writers write into a temporary file in the target folder and rename it
//! at the end. Thus the target path never has a half-written file, and an
//! export that stops early leaves no file.
//!
//! Integer formats can add dither: triangular noise of one step of the last
//! bit (TPDF) before the rounding. It changes the rounding error into a low,
//! constant noise and removes the distortion of quiet signals.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufWriter};
use std::path::{Path, PathBuf};

use crate::mp3::{Mp3Export, Mp3Settings};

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

/// The file type of an export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FileType {
    /// A WAV file.
    #[default]
    Wav,
    /// A FLAC file: lossless compression. Only 16-bit and 24-bit samples.
    Flac,
    /// An MP3 file: lossy compression of float samples (see [`crate::mp3`]).
    Mp3,
}

impl FileType {
    /// All file types, in the order of the menu.
    pub const ALL: [Self; 3] = [Self::Wav, Self::Flac, Self::Mp3];

    /// The file name extension without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Flac => "flac",
            Self::Mp3 => "mp3",
        }
    }

    /// Read a file type name: `wav`, `flac` or `mp3`.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|t| t.extension().eq_ignore_ascii_case(text.trim()))
    }

    /// Give the file type of a path from its extension, or `None`.
    pub fn of_path(path: &Path) -> Option<Self> {
        Self::parse(path.extension()?.to_str()?)
    }
}

impl fmt::Display for FileType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Wav => write!(f, "WAV"),
            Self::Flac => write!(f, "FLAC"),
            Self::Mp3 => write!(f, "MP3"),
        }
    }
}

/// The TPDF dither source: a fixed pseudo-random sequence, so an export
/// gives the same file each time.
#[derive(Debug, Clone)]
struct Dither {
    state: u32,
}

impl Dither {
    fn new() -> Self {
        Self { state: 0x9E37_79B9 }
    }

    /// Give a value from 0 to 1 (xorshift32).
    fn uniform(&mut self) -> f32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        (x >> 8) as f32 / (1 << 24) as f32
    }

    /// Give triangular noise from -1 to 1 steps of the last bit.
    fn next(&mut self) -> f32 {
        self.uniform() - self.uniform()
    }
}

/// Make the path of the temporary file of an export to `path`.
pub(crate) fn temp_path(path: &Path) -> io::Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "the path has no file name"))?;
    let mut temp_name = std::ffi::OsString::from(".");
    temp_name.push(name);
    temp_name.push(format!(".{}.tmp", std::process::id()));
    Ok(path.with_file_name(temp_name))
}

/// An audio file that an export writes: WAV, FLAC or MP3.
pub enum AudioExport {
    /// A WAV file.
    Wav(WavExport),
    /// A FLAC file.
    Flac(FlacExport),
    /// An MP3 file.
    Mp3(Mp3Export),
}

impl AudioExport {
    /// Start a file of `file_type` at `path`. With `dither`, integer formats
    /// add TPDF dither. MP3 ignores `format` and `dither` and uses `mp3`. The
    /// file appears at `path` only after [`AudioExport::finish`].
    ///
    /// # Errors
    ///
    /// Gives an error if the folder does not exist, the file cannot be made,
    /// FLAC gets the 32-bit float format, or MP3 gets a sample rate that it
    /// does not have.
    pub fn create(
        path: &Path,
        file_type: FileType,
        format: WavFormat,
        dither: bool,
        mp3: &Mp3Settings,
        sample_rate: u32,
        channels: u16,
    ) -> io::Result<Self> {
        Ok(match file_type {
            FileType::Wav => Self::Wav(
                WavExport::create(path, format, sample_rate, channels)?.with_dither(dither),
            ),
            FileType::Flac => Self::Flac(FlacExport::create(
                path,
                format,
                dither,
                sample_rate,
                channels,
            )?),
            FileType::Mp3 => Self::Mp3(Mp3Export::create(path, mp3, sample_rate, channels)?),
        })
    }

    /// Write interleaved samples. Integer formats clamp the values to full scale.
    ///
    /// # Errors
    ///
    /// Gives an error if the write fails.
    pub fn write(&mut self, samples: &[f32]) -> io::Result<()> {
        match self {
            Self::Wav(wav) => wav.write(samples),
            Self::Flac(flac) => {
                flac.write(samples);
                Ok(())
            }
            Self::Mp3(mp3) => mp3.write(samples),
        }
    }

    /// Complete the file and move it to its path.
    ///
    /// # Errors
    ///
    /// Gives an error if the file cannot be encoded, completed or renamed.
    pub fn finish(self) -> io::Result<()> {
        match self {
            Self::Wav(wav) => wav.finish(),
            Self::Flac(flac) => flac.finish(),
            Self::Mp3(mp3) => mp3.finish(),
        }
    }
}

/// A FLAC file that an export writes. The samples stay in memory until
/// [`FlacExport::finish`] encodes them: 4 bytes for each sample.
pub struct FlacExport {
    samples: Vec<i32>,
    bits: u32,
    dither: Option<Dither>,
    channels: u16,
    sample_rate: u32,
    path: PathBuf,
}

impl FlacExport {
    /// Start a FLAC file at `path` with 16-bit or 24-bit samples.
    ///
    /// # Errors
    ///
    /// Gives an error for the 32-bit float format or a path without a file name.
    pub fn create(
        path: &Path,
        format: WavFormat,
        dither: bool,
        sample_rate: u32,
        channels: u16,
    ) -> io::Result<Self> {
        let bits = match format {
            WavFormat::Int16 => 16,
            WavFormat::Int24 => 24,
            WavFormat::Float32 => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "FLAC has no 32-bit float samples: use 16-bit or 24-bit",
                ));
            }
        };
        temp_path(path)?;
        Ok(Self {
            samples: Vec::new(),
            bits,
            dither: dither.then(Dither::new),
            channels,
            sample_rate,
            path: path.to_owned(),
        })
    }

    /// Add interleaved samples, clamped to full scale.
    pub fn write(&mut self, samples: &[f32]) {
        for &sample in samples {
            let noise = self.dither.as_mut().map_or(0.0, Dither::next);
            self.samples.push(to_int(sample, self.bits, noise));
        }
    }

    /// Encode the samples and write the file.
    ///
    /// # Errors
    ///
    /// Gives an error if the encoder fails or the file cannot be written.
    pub fn finish(self) -> io::Result<()> {
        use flacenc::component::BitRepr;
        use flacenc::error::Verify;

        let config = flacenc::config::Encoder::default()
            .into_verified()
            .map_err(|(_, e)| io::Error::other(format!("FLAC settings: {e:?}")))?;
        let source = flacenc::source::MemSource::from_samples(
            &self.samples,
            usize::from(self.channels),
            self.bits as usize,
            self.sample_rate as usize,
        );
        let mut stream = flacenc::encode_with_fixed_block_size(&config, source, config.block_size)
            .map_err(|e| io::Error::other(format!("FLAC encoder: {e:?}")))?;
        // The encoder puts the size of a short last block into the minimum
        // block size. The FLAC format leaves the last block out of the minimum,
        // and decoders (symphonia) need min = max to read a stream of fixed blocks.
        stream
            .stream_info_mut()
            .set_block_sizes(config.block_size, config.block_size)
            .map_err(|e| io::Error::other(format!("FLAC encoder: {e:?}")))?;
        let mut sink = flacenc::bitsink::ByteSink::new();
        stream
            .write(&mut sink)
            .map_err(|e| io::Error::other(format!("FLAC encoder: {e:?}")))?;
        let temp = temp_path(&self.path)?;
        if let Err(error) = fs::write(&temp, sink.as_slice()) {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
        fs::rename(&temp, &self.path)
    }
}

/// A WAV file that an export writes.
pub struct WavExport {
    writer: Option<hound::WavWriter<BufWriter<File>>>,
    format: WavFormat,
    dither: Option<Dither>,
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
        let temp = temp_path(path)?;
        let writer = hound::WavWriter::create(&temp, format.spec(sample_rate, channels))
            .map_err(hound_error)?;
        Ok(Self {
            writer: Some(writer),
            format,
            dither: None,
            temp,
            path: path.to_owned(),
        })
    }

    /// Add TPDF dither to the integer formats if `dither` is `true`.
    pub fn with_dither(mut self, dither: bool) -> Self {
        self.dither = (dither && self.format != WavFormat::Float32).then(Dither::new);
        self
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
            let noise = self.dither.as_mut().map_or(0.0, Dither::next);
            let result = match self.format {
                WavFormat::Int16 => writer.write_sample(to_int(sample, 16, noise) as i16),
                WavFormat::Int24 => writer.write_sample(to_int(sample, 24, noise)),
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

/// Give a sample as an integer with `bits` bits, rounded and clamped to full
/// scale. `noise` is the dither in steps of the last bit (0 for no dither).
fn to_int(sample: f32, bits: u32, noise: f32) -> i32 {
    let full = ((1_i64 << (bits - 1)) - 1) as f32;
    let sample = if sample.is_nan() { 0.0 } else { sample };
    (sample.clamp(-1.0, 1.0) * full + noise)
        .round()
        .clamp(-full, full) as i32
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

    fn decode(path: &Path) -> (usize, Vec<f32>) {
        let options = crate::import::ImportOptions {
            sample_rate: 44_100,
            cache_dir: std::env::temp_dir(),
            stream_threshold: u64::MAX,
        };
        let audio = crate::import::import_audio_file(path, &options).unwrap();
        let crate::import::ImportedSource::Memory(buffer) = audio.source else {
            panic!("the file is not in memory");
        };
        (audio.channels, buffer.channel(0).unwrap().to_vec())
    }

    #[test]
    fn flac_export_decodes_to_the_same_values() {
        let dir = dir("flac");
        let path = dir.join("mix.flac");
        // Two full blocks of 4096 frames and a short last block.
        let signal: Vec<f32> = (0..8_292)
            .flat_map(|n| {
                let s = (n as f32 * 0.05).sin() * 0.5;
                [s, -s]
            })
            .collect();
        let mut export = AudioExport::create(
            &path,
            FileType::Flac,
            WavFormat::Int24,
            false,
            &Mp3Settings::default(),
            44_100,
            2,
        )
        .unwrap();
        export.write(&signal).unwrap();
        export.finish().unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        let (channels, left) = decode(&path);
        assert_eq!(channels, 2);
        assert_eq!(left.len(), 8_292);
        for (n, value) in left.iter().enumerate() {
            assert!((value - signal[2 * n]).abs() < 1e-5, "frame {n}");
        }
        assert!(
            FlacExport::create(&path, WavFormat::Float32, false, 44_100, 2).is_err(),
            "FLAC has no float samples"
        );
    }

    #[test]
    fn dither_adds_noise_of_one_step() {
        let mut dither = Dither::new();
        let values: Vec<f32> = (0..10_000).map(|_| dither.next()).collect();
        assert!(values.iter().all(|v| (-1.0..=1.0).contains(v)));
        let mean = values.iter().sum::<f32>() / values.len() as f32;
        assert!(mean.abs() < 0.02);
        // Silence stays near silence: at most one step.
        let mut dither = Dither::new();
        for _ in 0..1_000 {
            assert!(to_int(0.0, 16, dither.next()).abs() <= 1);
        }
        // A level of half a step: dither makes the mean right, rounding gives 0 or 1 always.
        let half = 0.5 / 32_767.0;
        let mut dither = Dither::new();
        let mean = (0..20_000)
            .map(|_| to_int(half, 16, dither.next()) as f32)
            .sum::<f32>()
            / 20_000.0;
        assert!((mean - 0.5).abs() < 0.05, "mean {mean}");
    }

    #[test]
    fn file_types_parse_their_extensions() {
        for file_type in FileType::ALL {
            assert_eq!(FileType::parse(file_type.extension()), Some(file_type));
        }
        assert_eq!(
            FileType::of_path(Path::new("a/b.FLAC")),
            Some(FileType::Flac)
        );
        assert_eq!(FileType::of_path(Path::new("a/b.MP3")), Some(FileType::Mp3));
        assert_eq!(FileType::of_path(Path::new("a/b.ogg")), None);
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
