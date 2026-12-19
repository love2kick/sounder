//! Waveform overviews: the peak levels that the views draw for an audio clip.
//!
//! A clip in memory gets its overview from its buffer. A clip that streams
//! from disk gets it from its raw cache file: a worker thread reads the file
//! once and keeps the overview in a file next to it (`<cache file>.peaks`),
//! so a reopen does not read the audio again.

use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};

use sounder_core::buffer::AudioBuffer;
use sounder_model::ClipSource;

/// The number of frames for one value of a waveform overview.
pub const PEAK_BLOCK: usize = 256;

/// The first bytes of an overview file.
const MAGIC: &[u8; 8] = b"SNDPEAK1";

/// A waveform overview: the highest absolute sample of each block of frames.
///
/// Level 0 has one value for each [`PEAK_BLOCK`] frames, each next level one
/// value for two values of the level before. A column of a zoomed-out view
/// reads a few values of a high level, not thousands of level 0.
#[derive(Debug, Clone, PartialEq)]
pub struct Peaks {
    pub(crate) levels: Vec<Vec<f32>>,
}

impl Peaks {
    /// Make the overview of an audio buffer.
    pub fn new(buffer: &AudioBuffer) -> Self {
        let channels: Vec<&[f32]> = (0..buffer.channel_count())
            .filter_map(|c| buffer.channel(c))
            .collect();
        let values = (0..buffer.frames().div_ceil(PEAK_BLOCK))
            .map(|block| {
                let range = block * PEAK_BLOCK..((block + 1) * PEAK_BLOCK).min(buffer.frames());
                channels
                    .iter()
                    .flat_map(|c| c[range.clone()].iter())
                    .fold(0.0_f32, |m, s| m.max(s.abs()))
            })
            .collect();
        Self::from_blocks(values)
    }

    /// Make the overview from the values of level 0.
    fn from_blocks(values: Vec<f32>) -> Self {
        let mut levels: Vec<Vec<f32>> = vec![values];
        while let Some(last) = levels.last().filter(|level| level.len() > 1) {
            let next = last
                .chunks(2)
                .map(|pair| pair[0].max(pair[pair.len() - 1]))
                .collect();
            levels.push(next);
        }
        Self { levels }
    }

    /// Make the overview of a clip source: from the buffer of audio in
    /// memory, or from the cache file of a stream (see [`stream_peaks`]).
    ///
    /// # Errors
    ///
    /// Gives an error if a stream has no cache file or the file cannot be read.
    pub fn of_source(source: &ClipSource) -> io::Result<Self> {
        match source {
            ClipSource::Memory(buffer) => Ok(Self::new(buffer)),
            ClipSource::Stream(cache) => {
                let file = cache
                    .file()
                    .ok_or_else(|| io::Error::other("the stream has no cache file"))?;
                stream_peaks(file, cache.channels(), cache.total_frames()).map(|(peaks, _)| peaks)
            }
        }
    }

    /// The number of values of level 0.
    #[cfg(test)]
    pub fn blocks(&self) -> usize {
        self.levels.first().map_or(0, Vec::len)
    }

    /// The highest value from frame `first` for `count` frames.
    ///
    /// The value comes from the highest level with blocks of at most half of
    /// `count` frames: it can include up to one block of that level before and
    /// after the range.
    pub fn max(&self, first: u64, count: u64) -> f32 {
        let count = count.max(1);
        let mut level = 0;
        while level + 1 < self.levels.len() && ((PEAK_BLOCK << (level + 1)) as u64) * 2 <= count {
            level += 1;
        }
        let block = PEAK_BLOCK << level;
        let Some(values) = self.levels.get(level) else {
            return 0.0;
        };
        let start = (first as usize / block).min(values.len());
        let end = ((first + count) as usize)
            .div_ceil(block)
            .clamp(start, values.len());
        values[start..end].iter().fold(0.0, |m, v| m.max(*v))
    }
}

/// Give the path of the overview file of a raw cache file.
pub fn peaks_path(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".peaks");
    PathBuf::from(name)
}

/// Give the overview of the raw cache file `file` (interleaved 32-bit float,
/// little endian, `channels` channels, `frames` frames), and tell if it came
/// from the overview file. Without a usable overview file, read the audio
/// once and write the overview file. This can take a long time: call it from
/// a worker thread.
///
/// # Errors
///
/// Gives an error if the cache file cannot be read.
pub fn stream_peaks(file: &Path, channels: usize, frames: u64) -> io::Result<(Peaks, bool)> {
    let blocks = frames.div_ceil(PEAK_BLOCK as u64) as usize;
    let saved = peaks_path(file);
    if let Some(values) = read_peaks_file(&saved, frames).filter(|v| v.len() == blocks) {
        return Ok((Peaks::from_blocks(values), true));
    }
    let channels = channels.max(1);
    let mut reader = BufReader::with_capacity(1 << 20, File::open(file)?);
    let mut bytes = vec![0_u8; PEAK_BLOCK * channels * 4];
    let mut values = Vec::with_capacity(blocks);
    let mut left = frames;
    while left > 0 {
        let count = left.min(PEAK_BLOCK as u64) as usize;
        let block = &mut bytes[..count * channels * 4];
        reader.read_exact(block)?;
        let peak = block
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b).abs())
            .fold(0.0_f32, f32::max);
        values.push(peak);
        left -= count as u64;
    }
    // A failed write only costs a second read at the next open.
    if let Err(error) = write_peaks_file(&saved, frames, &values) {
        tracing::debug!(%error, path = %saved.display(), "Cannot keep the overview");
    }
    Ok((Peaks::from_blocks(values), false))
}

/// Read an overview file for `frames` frames, or give `None` if it is
/// missing, damaged or for another length.
fn read_peaks_file(path: &Path, frames: u64) -> Option<Vec<f32>> {
    let bytes = fs::read(path).ok()?;
    let (head, body) = bytes.split_at_checked(16)?;
    if &head[..8] != MAGIC || u64::from_le_bytes(head[8..16].try_into().ok()?) != frames {
        return None;
    }
    if body.len() % 4 != 0 {
        return None;
    }
    Some(
        body.as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect(),
    )
}

/// Write an overview file. The file appears with its name only when it is complete.
fn write_peaks_file(path: &Path, frames: u64, values: &[f32]) -> io::Result<()> {
    let temp = path.with_extension(format!("peaks-{}.tmp", std::process::id()));
    let mut bytes = Vec::with_capacity(16 + values.len() * 4);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(&frames.to_le_bytes());
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    File::create(&temp)?.write_all(&bytes)?;
    fs::rename(&temp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_give_block_maximum() {
        let mut samples = vec![0.0_f32; PEAK_BLOCK * 3];
        samples[PEAK_BLOCK + 5] = -0.75;
        let peaks = Peaks::new(&AudioBuffer::new(48_000, vec![samples]));
        assert_eq!(peaks.levels[0], [0.0, 0.75, 0.0]);
        // The next levels keep the maximum of each pair of values.
        assert_eq!(peaks.levels[1], [0.75, 0.0]);
        assert_eq!(peaks.levels[2], [0.75]);
        assert_eq!(peaks.max(0, PEAK_BLOCK as u64 * 2), 0.75);
        assert_eq!(peaks.max(PEAK_BLOCK as u64 * 2, 10), 0.0);
        assert_eq!(peaks.max(1_000_000, 10), 0.0);
    }

    /// Write a raw stereo cache file of `frames` frames with a peak of 0.5
    /// at `loud` and give its path.
    fn raw_file(name: &str, frames: u64, loud: u64) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sounder-overview-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let mut bytes = Vec::with_capacity(frames as usize * 8);
        for frame in 0..frames {
            let value: f32 = if frame == loud { -0.5 } else { 0.01 };
            bytes.extend_from_slice(&value.to_le_bytes());
            bytes.extend_from_slice(&(value / 2.0).to_le_bytes());
        }
        fs::write(&path, bytes).unwrap();
        let _ = fs::remove_file(peaks_path(&path));
        path
    }

    /// D94: a long file that streams from disk gets an overview with its
    /// peaks, and a reopen reads the kept overview, not the audio.
    #[test]
    fn a_streamed_file_gets_an_overview_and_a_reopen_uses_the_kept_one() {
        let frames = 48_000 * 90;
        let loud = 48_000 * 60;
        let path = raw_file("long.raw", frames, loud);
        let (peaks, kept) = stream_peaks(&path, 2, frames).unwrap();
        assert!(!kept, "the first open reads the audio");
        assert_eq!(peaks.blocks(), (frames as usize).div_ceil(PEAK_BLOCK));
        assert_eq!(peaks.max(loud, 1), 0.5);
        assert_eq!(peaks.max(0, 48_000), 0.01);
        assert!(peaks_path(&path).exists(), "the overview is kept");

        // The reopen does not need the audio: remove it.
        fs::remove_file(&path).unwrap();
        let (again, kept) = stream_peaks(&path, 2, frames).unwrap();
        assert!(kept, "the reopen uses the kept overview");
        assert_eq!(again, peaks);
        // An overview for another length is not used.
        assert!(stream_peaks(&path, 2, frames + 1).is_err());
        let _ = fs::remove_file(peaks_path(&path));
    }

    /// D94: a clip source that streams gives the overview of its cache file.
    #[test]
    fn a_stream_source_gives_the_overview_of_its_file() {
        use std::sync::Arc;
        let frames = 4_096;
        let path = raw_file("source.raw", frames, 1_000);
        let cache = sounder_core::stream::StreamCache::new(2, frames, 2).with_file(path.clone());
        let peaks = Peaks::of_source(&ClipSource::Stream(Arc::new(cache))).unwrap();
        assert_eq!(peaks.max(1_000, 1), 0.5);
        let bare = sounder_core::stream::StreamCache::new(2, frames, 2);
        assert!(Peaks::of_source(&ClipSource::Stream(Arc::new(bare))).is_err());
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(peaks_path(&path));
    }
}
