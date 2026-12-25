//! Import of audio files.
//!
//! The import decodes a file (`symphonia`), converts it to the engine sample
//! rate (`rubato`) and keeps at most two channels. Then:
//!
//! - A short file stays in memory as an [`AudioBuffer`].
//! - A long file goes into a cache file: raw interleaved 32-bit float, little
//!   endian. The disk thread streams it from there. A raw file lets the disk
//!   thread read any chunk with one seek and one read.
//!
//! The cache file name comes from the source path, size, modification time and
//! the sample rate. Thus a second import of the same file uses the cache file
//! and does not decode again.

use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use sounder_core::buffer::AudioBuffer;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as DecodeError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

use crate::resample::{ResampleFailure, StreamResampler};

/// The largest number of channels that the import keeps.
pub const MAX_CHANNELS: usize = 2;

/// The size of one sample in a cache file.
const SAMPLE_BYTES: usize = 4;

/// A counter for unique names of temporary files.
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The settings of an import.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOptions {
    /// The engine sample rate in Hz.
    pub sample_rate: u32,
    /// The folder for cache files.
    pub cache_dir: PathBuf,
    /// The longest file in frames that stays in memory. Longer files stream from disk.
    pub stream_threshold: u64,
}

/// A cache file for streaming.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamFile {
    /// The path of the cache file.
    pub path: PathBuf,
    /// The number of interleaved channels.
    pub channels: usize,
    /// The length in frames.
    pub frames: u64,
}

/// Where the imported audio is.
#[derive(Debug, Clone)]
pub enum ImportedSource {
    /// The audio is in memory.
    Memory(Arc<AudioBuffer>),
    /// The audio is in a cache file. Stream it with [`crate::disk::DiskStreamer`].
    Stream(StreamFile),
}

/// The result of an import.
#[derive(Debug, Clone)]
pub struct ImportedAudio {
    /// The sample rate of the source file in Hz, or `None` if the import used a cache file.
    pub source_rate: Option<u32>,
    /// The sample rate of the imported audio in Hz.
    pub sample_rate: u32,
    /// The number of channels: 1 or 2.
    pub channels: usize,
    /// The length in frames at `sample_rate`.
    pub frames: u64,
    /// Where the audio is.
    pub source: ImportedSource,
}

/// An error of an import.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    /// A file operation failed.
    #[error("file error: {0}")]
    Io(#[from] io::Error),
    /// The decoder cannot read the file.
    #[error("cannot decode the file: {0}")]
    Decode(#[from] DecodeError),
    /// The file has no audio track.
    #[error("the file has no audio track")]
    NoAudioTrack,
    /// The file has no audio frames.
    #[error("the file has no audio")]
    Empty,
    /// The file is longer than the threshold and must not stream
    /// (see [`import_into_memory`]).
    #[error("the file is too long")]
    TooLong,
    /// The sample rate conversion failed.
    #[error(transparent)]
    Resample(#[from] ResampleFailure),
}

/// Import an audio file. This can take a long time: call it from a worker thread.
///
/// # Errors
///
/// Gives an error if the file cannot be read or decoded, or if the cache
/// file cannot be written.
pub fn import_audio_file(
    path: &Path,
    options: &ImportOptions,
) -> Result<ImportedAudio, ImportError> {
    import(path, options, true)
}

/// Import an audio file like [`import_audio_file`], but only into memory. A file over
/// the threshold gives [`ImportError::TooLong`] and writes no cache file.
///
/// # Errors
///
/// Gives an error if the file cannot be read or decoded, or if it is too long.
pub fn import_into_memory(
    path: &Path,
    options: &ImportOptions,
) -> Result<ImportedAudio, ImportError> {
    import(path, options, false)
}

/// Import an audio file. `to_disk` tells if a long file can go into a cache file.
fn import(
    path: &Path,
    options: &ImportOptions,
    to_disk: bool,
) -> Result<ImportedAudio, ImportError> {
    let source = File::open(path)?;
    let mut hint = Hint::new();
    if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(extension);
    }
    let stream = MediaSourceStream::new(Box::new(source), MediaSourceStreamOptions::default());
    let mut format = symphonia::default::get_probe().probe(
        &hint,
        stream,
        FormatOptions::default(),
        MetadataOptions::default(),
    )?;

    let track = format
        .default_track(TrackType::Audio)
        .ok_or(ImportError::NoAudioTrack)?;
    let track_id = track.id;
    let Some(CodecParameters::Audio(params)) = track.codec_params.clone() else {
        return Err(ImportError::NoAudioTrack);
    };

    // With known channels, a cache file from an earlier import can replace the decode.
    if let Some(channels) = params
        .channels
        .as_ref()
        .map(|c| c.count().clamp(1, MAX_CHANNELS))
    {
        let cache_path = cache_file_path(path, options, channels)?;
        if let Some(imported) = open_cache_file(&cache_path, channels, options)? {
            if !to_disk && matches!(imported.source, ImportedSource::Stream(_)) {
                return Err(ImportError::TooLong);
            }
            return Ok(imported);
        }
    }

    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())?;
    let mut pipeline: Option<Pipeline> = None;
    let mut planar: Vec<Vec<f32>> = Vec::new();

    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(DecodeError::IoError(error)) if error.kind() == io::ErrorKind::UnexpectedEof => {
                break;
            }
            Err(error) => return Err(error.into()),
        };
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(DecodeError::DecodeError(message)) => {
                tracing::debug!(message, "Damaged packet skipped");
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        let frames = decoded.frames();
        if frames == 0 {
            continue;
        }
        let rate = decoded.spec().rate();
        decoded.copy_to_vecs_planar::<f32>(&mut planar);

        let pipeline = match &mut pipeline {
            Some(pipeline) => pipeline,
            None => {
                let channels = planar.len().clamp(1, MAX_CHANNELS);
                let cache_path = cache_file_path(path, options, channels)?;
                pipeline.insert(Pipeline::new(rate, channels, cache_path, options, to_disk)?)
            }
        };
        let slices: Vec<&[f32]> = planar
            .iter()
            .take(pipeline.sink.channels)
            .map(|channel| &channel[..frames])
            .collect();
        pipeline.push(&slices)?;
        if !to_disk && pipeline.sink.is_over() {
            return Err(ImportError::TooLong);
        }
    }

    let pipeline = pipeline.ok_or(ImportError::Empty)?;
    pipeline.finish()
}

/// The decoded audio goes through the resampler (if necessary) into the sink.
struct Pipeline {
    source_rate: u32,
    resampler: Option<StreamResampler>,
    sink: Sink,
}

impl Pipeline {
    fn new(
        source_rate: u32,
        channels: usize,
        cache_path: PathBuf,
        options: &ImportOptions,
        to_disk: bool,
    ) -> Result<Self, ImportError> {
        let resampler = (source_rate != options.sample_rate)
            .then(|| StreamResampler::new(source_rate, options.sample_rate, channels))
            .transpose()?;
        Ok(Self {
            source_rate,
            resampler,
            sink: Sink::new(channels, cache_path, options, to_disk),
        })
    }

    fn push(&mut self, input: &[&[f32]]) -> Result<(), ImportError> {
        let sink = &mut self.sink;
        match &mut self.resampler {
            Some(resampler) => resampler.push(input, &mut |data, frames| sink.write(data, frames)),
            None => sink.write(input, input.first().map_or(0, |c| c.len())),
        }
    }

    fn finish(mut self) -> Result<ImportedAudio, ImportError> {
        if let Some(resampler) = self.resampler.take() {
            let sink = &mut self.sink;
            resampler.finish(&mut |data, frames| sink.write(data, frames))?;
        }
        if !self.sink.to_disk && self.sink.is_over() {
            return Err(ImportError::TooLong);
        }
        let mut imported = self.sink.finish()?;
        imported.source_rate = Some(self.source_rate);
        Ok(imported)
    }
}

/// Collects the converted audio in memory. After the threshold, it moves to a cache file.
struct Sink {
    /// Tells if the audio can go to a cache file.
    to_disk: bool,
    channels: usize,
    sample_rate: u32,
    threshold: u64,
    cache_path: PathBuf,
    memory: Vec<Vec<f32>>,
    file: Option<(BufWriter<File>, PathBuf)>,
    frames: u64,
    bytes: Vec<u8>,
}

impl Sink {
    fn new(channels: usize, cache_path: PathBuf, options: &ImportOptions, to_disk: bool) -> Self {
        Self {
            to_disk,
            channels,
            sample_rate: options.sample_rate,
            threshold: options.stream_threshold,
            cache_path,
            memory: vec![Vec::new(); channels],
            file: None,
            frames: 0,
            bytes: Vec::new(),
        }
    }

    fn write<C: AsRef<[f32]>>(&mut self, data: &[C], frames: usize) -> Result<(), ImportError> {
        if self.to_disk && self.file.is_none() && self.frames + frames as u64 > self.threshold {
            self.move_to_file()?;
        }
        match &mut self.file {
            Some((writer, _)) => {
                write_interleaved(writer, &mut self.bytes, data, frames)?;
            }
            None => {
                for (target, source) in self.memory.iter_mut().zip(data) {
                    target.extend_from_slice(&source.as_ref()[..frames]);
                }
            }
        }
        self.frames += frames as u64;
        Ok(())
    }

    /// Tell if the audio is longer than the threshold.
    fn is_over(&self) -> bool {
        self.frames > self.threshold
    }

    /// Start the cache file and move the audio from memory into it.
    fn move_to_file(&mut self) -> Result<(), ImportError> {
        if let Some(folder) = self.cache_path.parent() {
            fs::create_dir_all(folder)?;
        }
        let temp_path = self.cache_path.with_extension(format!(
            "{}-{}.tmp",
            std::process::id(),
            TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let mut writer = BufWriter::new(File::create(&temp_path)?);
        let memory = std::mem::take(&mut self.memory);
        let frames = memory.first().map_or(0, Vec::len);
        write_interleaved(&mut writer, &mut self.bytes, &memory, frames)?;
        self.file = Some((writer, temp_path));
        Ok(())
    }

    fn finish(self) -> Result<ImportedAudio, ImportError> {
        if self.frames == 0 {
            return Err(ImportError::Empty);
        }
        let source = match self.file {
            Some((writer, temp_path)) => {
                writer
                    .into_inner()
                    .map_err(io::IntoInnerError::into_error)?
                    .sync_all()?;
                // Rename at the end: a cache file with the final name is always complete.
                fs::rename(&temp_path, &self.cache_path)?;
                ImportedSource::Stream(StreamFile {
                    path: self.cache_path,
                    channels: self.channels,
                    frames: self.frames,
                })
            }
            None => {
                ImportedSource::Memory(Arc::new(AudioBuffer::new(self.sample_rate, self.memory)))
            }
        };
        Ok(ImportedAudio {
            source_rate: None,
            sample_rate: self.sample_rate,
            channels: self.channels,
            frames: self.frames,
            source,
        })
    }
}

/// Write planar audio as interleaved little-endian `f32`.
fn write_interleaved<C: AsRef<[f32]>>(
    writer: &mut impl Write,
    bytes: &mut Vec<u8>,
    data: &[C],
    frames: usize,
) -> io::Result<()> {
    bytes.clear();
    for frame in 0..frames {
        for channel in data {
            bytes.extend_from_slice(&channel.as_ref()[frame].to_le_bytes());
        }
    }
    writer.write_all(bytes)
}

/// Give the cache file path for a source file, an engine sample rate and a channel count.
fn cache_file_path(path: &Path, options: &ImportOptions, channels: usize) -> io::Result<PathBuf> {
    let metadata = fs::metadata(path)?;
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |time| time.as_nanos());
    let mut hasher = DefaultHasher::new();
    fs::canonicalize(path)?.hash(&mut hasher);
    metadata.len().hash(&mut hasher);
    modified.hash(&mut hasher);
    options.sample_rate.hash(&mut hasher);
    let name = format!(
        "{:016x}-{}hz-{channels}ch.f32",
        hasher.finish(),
        options.sample_rate
    );
    Ok(options.cache_dir.join(name))
}

/// Use a cache file from an earlier import, or give `None` if it does not exist.
fn open_cache_file(
    path: &Path,
    channels: usize,
    options: &ImportOptions,
) -> Result<Option<ImportedAudio>, ImportError> {
    let Ok(metadata) = fs::metadata(path) else {
        return Ok(None);
    };
    let frame_bytes = (SAMPLE_BYTES * channels) as u64;
    let frames = metadata.len() / frame_bytes;
    // A part of a frame at the end tells that the write of the file stopped:
    // remove it, the decode runs again.
    if frames == 0 || metadata.len() % frame_bytes != 0 {
        let _ = fs::remove_file(path);
        return Ok(None);
    }
    let source = if frames > options.stream_threshold {
        ImportedSource::Stream(StreamFile {
            path: path.to_owned(),
            channels,
            frames,
        })
    } else {
        ImportedSource::Memory(Arc::new(read_cache_file(
            path,
            channels,
            options.sample_rate,
        )?))
    };
    Ok(Some(ImportedAudio {
        source_rate: None,
        sample_rate: options.sample_rate,
        channels,
        frames,
        source,
    }))
}

/// Read a full cache file into memory.
fn read_cache_file(path: &Path, channels: usize, sample_rate: u32) -> io::Result<AudioBuffer> {
    let mut bytes = Vec::new();
    File::open(path)?.read_to_end(&mut bytes)?;
    // Only whole frames: all channels get the same length.
    let frames = bytes.len() / SAMPLE_BYTES / channels;
    let mut planar = vec![Vec::with_capacity(frames); channels];
    let samples = &bytes.as_chunks::<SAMPLE_BYTES>().0[..frames * channels];
    for (index, sample) in samples.iter().enumerate() {
        planar[index % channels].push(f32::from_le_bytes(*sample));
    }
    Ok(AudioBuffer::new(sample_rate, planar))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Give a new empty folder for a test.
    pub(crate) fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sounder-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Write a 16-bit WAV file with a sine on each channel. Give the path.
    pub(crate) fn write_sine_wav(dir: &Path, rate: u32, channels: u16, frames: u32) -> PathBuf {
        let path = dir.join(format!("sine-{rate}-{channels}.wav"));
        let spec = hound::WavSpec {
            channels,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(&path, spec).unwrap();
        for n in 0..frames {
            let value = (std::f32::consts::TAU * 441.0 * n as f32 / rate as f32).sin() * 0.5;
            for _ in 0..channels {
                writer
                    .write_sample((value * f32::from(i16::MAX)) as i16)
                    .unwrap();
            }
        }
        writer.finalize().unwrap();
        path
    }

    fn options(dir: &Path, sample_rate: u32, stream_threshold: u64) -> ImportOptions {
        ImportOptions {
            sample_rate,
            cache_dir: dir.join("cache"),
            stream_threshold,
        }
    }

    #[test]
    fn imports_into_memory_without_conversion() {
        let dir = test_dir("memory");
        let wav = write_sine_wav(&dir, 48_000, 2, 4_800);
        let imported = import_audio_file(&wav, &options(&dir, 48_000, 1_000_000)).unwrap();
        assert_eq!(imported.frames, 4_800);
        assert_eq!(imported.channels, 2);
        assert_eq!(imported.source_rate, Some(48_000));
        let ImportedSource::Memory(buffer) = imported.source else {
            panic!("a short file must stay in memory");
        };
        // 16-bit samples: the error is less than one step of 1 / 32768.
        let expected = (std::f32::consts::TAU * 441.0 * 100.0 / 48_000.0).sin() * 0.5;
        assert!((buffer.stereo_frame(100).0 - expected).abs() < 1e-4);
    }

    #[test]
    fn converts_sample_rate() {
        let dir = test_dir("convert");
        let wav = write_sine_wav(&dir, 44_100, 1, 44_100);
        let imported = import_audio_file(&wav, &options(&dir, 48_000, 1_000_000)).unwrap();
        assert_eq!(imported.frames, 48_000);
        assert_eq!(imported.channels, 1);
        assert_eq!(imported.source_rate, Some(44_100));
    }

    #[test]
    fn long_file_goes_to_cache_file_and_second_import_uses_it() {
        let dir = test_dir("stream");
        let wav = write_sine_wav(&dir, 44_100, 2, 44_100);
        let options = options(&dir, 48_000, 10_000);

        let first = import_audio_file(&wav, &options).unwrap();
        let ImportedSource::Stream(file) = &first.source else {
            panic!("a long file must stream");
        };
        assert_eq!(file.frames, 48_000);
        assert_eq!(fs::metadata(&file.path).unwrap().len(), 48_000 * 2 * 4);

        let second = import_audio_file(&wav, &options).unwrap();
        assert_eq!(
            second.source_rate, None,
            "the second import must use the cache file"
        );
        let ImportedSource::Stream(second_file) = &second.source else {
            panic!("a long file must stream");
        };
        assert_eq!(second_file, file);
    }

    #[test]
    fn cache_file_content_matches_memory_import() {
        let dir = test_dir("compare");
        let wav = write_sine_wav(&dir, 44_100, 2, 20_000);
        let in_memory = import_audio_file(&wav, &options(&dir, 48_000, 1_000_000)).unwrap();
        let ImportedSource::Memory(buffer) = in_memory.source else {
            panic!()
        };

        let streamed = import_audio_file(&wav, &options(&dir.join("b"), 48_000, 100)).unwrap();
        let ImportedSource::Stream(file) = streamed.source else {
            panic!()
        };
        let from_file = read_cache_file(&file.path, 2, 48_000).unwrap();
        assert_eq!(from_file, *buffer);
    }

    #[test]
    fn missing_file_gives_error() {
        let dir = test_dir("missing");
        let result = import_audio_file(&dir.join("nothing.wav"), &options(&dir, 48_000, 100));
        assert!(matches!(result, Err(ImportError::Io(_))));
    }

    #[test]
    fn not_audio_gives_error() {
        let dir = test_dir("text");
        let path = dir.join("text.wav");
        fs::write(&path, "this is not audio").unwrap();
        assert!(import_audio_file(&path, &options(&dir, 48_000, 100)).is_err());
    }

    #[test]
    fn a_cache_file_with_a_part_of_a_frame_is_made_again() {
        let dir = test_dir("cache-part");
        let wav = write_sine_wav(&dir, 44_100, 2, 44_100);
        // A low limit writes the cache file.
        let first = import_audio_file(&wav, &options(&dir, 48_000, 100)).unwrap();
        assert_eq!(first.frames, 48_000);
        // A stop during the cache write can leave a part of a frame.
        let cache = cache_file_path(&wav, &options(&dir, 48_000, 1_000_000), 2).unwrap();
        let mut file = fs::OpenOptions::new().append(true).open(&cache).unwrap();
        std::io::Write::write_all(&mut file, &[1, 2, 3]).unwrap();
        drop(file);

        let second = import_audio_file(&wav, &options(&dir, 48_000, 1_000_000)).unwrap();
        assert_eq!(
            second.source_rate,
            Some(44_100),
            "the decode must run again"
        );
        let ImportedSource::Memory(buffer) = second.source else {
            panic!("a short file must be in memory");
        };
        assert_eq!(buffer.frames(), 48_000);
        assert!(!cache.exists(), "the damaged cache file must be gone");
    }

    #[test]
    fn a_short_cache_file_reads_whole_frames() {
        let dir = test_dir("cache-read");
        let path = dir.join("part.f32");
        fs::write(&path, [0_u8; 4 * 5 + 3]).unwrap();
        let buffer = read_cache_file(&path, 2, 48_000).unwrap();
        assert_eq!(buffer.channel(0).unwrap().len(), 2);
        assert_eq!(buffer.channel(1).unwrap().len(), 2);
    }

    /// Give the bytes of a 16-bit PCM WAV file with the given header values.
    fn wav_bytes(channels: u16, data_size: u32, data: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&44_100_u32.to_le_bytes());
        let block = u32::from(channels) * 2;
        bytes.extend_from_slice(&(44_100 * block).to_le_bytes());
        bytes.extend_from_slice(&(block as u16).to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_size.to_le_bytes());
        bytes.extend_from_slice(data);
        bytes
    }

    #[test]
    fn damaged_wav_files_give_an_error_or_audio_and_no_panic() {
        let dir = test_dir("damaged");
        let data = [0_u8; 400];
        let full = wav_bytes(2, 400, &data);
        let files: Vec<(&str, Vec<u8>)> = vec![
            ("zero-channels", wav_bytes(0, 400, &data)),
            ("oversize-data", wav_bytes(2, u32::MAX, &data)),
            ("cut-header", full[..30].to_vec()),
            ("cut-data", full[..full.len() - 101].to_vec()),
            ("empty", Vec::new()),
            ("text", b"RIFF this is not audio".to_vec()),
        ];
        for (name, bytes) in files {
            let path = dir.join(format!("{name}.wav"));
            fs::write(&path, bytes).unwrap();
            if let Ok(audio) = import_audio_file(&path, &options(&dir, 44_100, 1_000_000)) {
                assert!(audio.channels >= 1, "{name}");
                assert!(audio.frames > 0, "{name}");
            }
        }
    }

    /// Phase 196: a reference stays in memory. A longer file fails, writes nothing, and
    /// does not use the cache file of another import.
    #[test]
    fn an_import_into_memory_never_streams() {
        let dir = test_dir("memory-only");
        let path = write_sine_wav(&dir, 44_100, 2, 44_100);
        let options = |stream_threshold| ImportOptions {
            sample_rate: 48_000,
            cache_dir: dir.join("cache"),
            stream_threshold,
        };
        let audio = import_into_memory(&path, &options(48_010)).unwrap();
        assert!(matches!(audio.source, ImportedSource::Memory(_)));
        assert_eq!((audio.sample_rate, audio.channels), (48_000, 2));
        let error = import_into_memory(&path, &options(20_000)).unwrap_err();
        assert!(matches!(error, ImportError::TooLong));
        assert!(!dir.join("cache").exists());
        import_audio_file(&path, &options(20_000)).unwrap();
        let error = import_into_memory(&path, &options(20_000)).unwrap_err();
        assert!(matches!(error, ImportError::TooLong));
        fs::remove_dir_all(dir).unwrap();
    }
}
