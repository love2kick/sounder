//! A cache of audio chunks for streaming from disk.
//!
//! The disk thread writes chunks of a long audio file into a fixed set of
//! slots. The audio thread reads frames from the slots. Neither side locks or
//! waits:
//!
//! 1. Each slot has a tag: empty, "write in progress" or the chunk number.
//! 2. The writer marks the slot as "write in progress", writes the samples and
//!    then sets the new chunk number (a seqlock).
//! 3. The reader reads the tag, the samples and the tag again. If the tag
//!    changed, the reader discards the samples and gives silence.
//! 4. The reader tells the writer which chunks it needs next with hints.
//!
//! The samples are atomics with relaxed order, so the concurrent access is
//! safe Rust. On x86 and ARM, these are normal loads and stores.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering, fence};

/// The number of frames in one chunk.
pub const STREAM_CHUNK_FRAMES: usize = 32_768;

/// The value of a hint that is not set.
const NO_HINT: u64 = u64::MAX;

/// The tag of an empty slot.
const EMPTY_TAG: u64 = 0;

/// The tag of a slot with a write in progress. Valid chunk tags are even.
const WRITING_TAG: u64 = 1;

/// A position that the reader needs soon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamHint {
    /// The start of the clip content. A clip starts there most of the time.
    Start = 0,
    /// The current play position.
    Play = 1,
    /// The position at the start of the transport loop.
    Loop = 2,
}

/// The number of hint kinds.
const HINT_COUNT: usize = 3;

/// One slot of the cache.
struct Slot {
    tag: AtomicU64,
    /// Interleaved samples as `f32` bits.
    samples: Box<[AtomicU32]>,
}

/// A cache of audio chunks. Share it with `Arc<StreamCache>`.
///
/// There must be one reader (one clip player) for each cache, because the
/// hints describe one play position.
pub struct StreamCache {
    channels: usize,
    total_frames: u64,
    slots: Box<[Slot]>,
    hints: [AtomicU64; HINT_COUNT],
    misses: AtomicU64,
    /// The raw cache file that the disk thread reads, if known. The views
    /// read it for the waveform overview. The audio thread never uses it.
    file: Option<PathBuf>,
}

impl StreamCache {
    /// Make an empty cache.
    ///
    /// `channels` is the number of interleaved channels in each chunk.
    /// `total_frames` is the length of the file. `slot_count` is the number
    /// of chunks that the cache holds.
    pub fn new(channels: usize, total_frames: u64, slot_count: usize) -> Self {
        let channels = channels.max(1);
        let slots = (0..slot_count.max(1))
            .map(|_| Slot {
                tag: AtomicU64::new(EMPTY_TAG),
                samples: (0..STREAM_CHUNK_FRAMES * channels)
                    .map(|_| AtomicU32::new(0))
                    .collect(),
            })
            .collect();
        Self {
            channels,
            total_frames,
            slots,
            hints: std::array::from_fn(|_| AtomicU64::new(NO_HINT)),
            misses: AtomicU64::new(0),
            file: None,
        }
    }

    /// Give the cache with the path of its raw cache file: interleaved
    /// 32-bit float samples, little endian.
    #[must_use]
    pub fn with_file(mut self, file: PathBuf) -> Self {
        self.file = Some(file);
        self
    }

    /// The raw cache file of the stream, or `None`.
    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// The number of channels.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// The length of the file in frames.
    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }

    /// The number of chunks in the file.
    pub fn chunk_count(&self) -> u64 {
        self.total_frames.div_ceil(STREAM_CHUNK_FRAMES as u64)
    }

    /// The number of slots.
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    /// The number of reads that found no data. Each miss is a short silence.
    pub fn misses(&self) -> u64 {
        self.misses.load(Ordering::Relaxed)
    }

    /// Give the left and right sample of a frame, or `None` if the chunk is not in the cache.
    ///
    /// Real-time safe. `slot_hint` is the slot of the last read. Keep it
    /// between calls: then most reads find the slot at once.
    pub fn read_stereo(&self, frame: u64, slot_hint: &mut usize) -> Option<(f32, f32)> {
        if frame >= self.total_frames {
            return Some((0.0, 0.0));
        }
        let chunk = frame / STREAM_CHUNK_FRAMES as u64;
        let offset = (frame % STREAM_CHUNK_FRAMES as u64) as usize * self.channels;
        let wanted = chunk_tag(chunk);

        let hinted = self
            .slots
            .get(*slot_hint)
            .into_iter()
            .map(|slot| (*slot_hint, slot));
        let others = self.slots.iter().enumerate();
        for (index, slot) in hinted.chain(others) {
            let before = slot.tag.load(Ordering::Acquire);
            if before != wanted {
                continue;
            }
            let left = f32::from_bits(slot.samples[offset].load(Ordering::Relaxed));
            let right = if self.channels > 1 {
                f32::from_bits(slot.samples[offset + 1].load(Ordering::Relaxed))
            } else {
                left
            };
            fence(Ordering::Acquire);
            if slot.tag.load(Ordering::Relaxed) != before {
                break;
            }
            *slot_hint = index;
            return Some((left, right));
        }
        self.misses.fetch_add(1, Ordering::Relaxed);
        None
    }

    /// Set a hint to the chunk that holds `frame`. `None` clears the hint. Real-time safe.
    pub fn set_hint(&self, hint: StreamHint, frame: Option<u64>) {
        let value = frame.map_or(NO_HINT, |f| f / STREAM_CHUNK_FRAMES as u64);
        self.hints[hint as usize].store(value, Ordering::Relaxed);
    }

    /// The chunk number of a hint, or `None` if the hint is not set.
    pub fn hint(&self, hint: StreamHint) -> Option<u64> {
        let value = self.hints[hint as usize].load(Ordering::Relaxed);
        (value != NO_HINT).then_some(value)
    }

    /// The chunk in slot `slot`, or `None` if the slot is empty or a write is in progress.
    pub fn slot_chunk(&self, slot: usize) -> Option<u64> {
        let tag = self.slots[slot].tag.load(Ordering::Acquire);
        (tag != EMPTY_TAG && tag != WRITING_TAG).then(|| tag / 2 - 1)
    }

    /// Write a chunk into a slot. Only the disk thread calls this.
    ///
    /// `samples` are interleaved. If `samples` is shorter than a chunk, the
    /// rest of the slot becomes silence.
    pub fn write_chunk(&self, slot: usize, chunk: u64, samples: &[f32]) {
        let slot = &self.slots[slot];
        slot.tag.store(WRITING_TAG, Ordering::Relaxed);
        fence(Ordering::Release);
        for (index, target) in slot.samples.iter().enumerate() {
            let value = samples.get(index).copied().unwrap_or(0.0);
            target.store(value.to_bits(), Ordering::Relaxed);
        }
        slot.tag.store(chunk_tag(chunk), Ordering::Release);
    }
}

/// Give the slot tag of a chunk. Chunk tags are even and not 0.
fn chunk_tag(chunk: u64) -> u64 {
    (chunk + 1) * 2
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHUNK: u64 = STREAM_CHUNK_FRAMES as u64;

    fn stereo_chunk(left: f32, right: f32) -> Vec<f32> {
        [left, right].repeat(STREAM_CHUNK_FRAMES)
    }

    #[test]
    fn read_before_write_is_a_miss() {
        let cache = StreamCache::new(2, CHUNK * 4, 2);
        let mut hint = 0;
        assert_eq!(cache.read_stereo(10, &mut hint), None);
        assert_eq!(cache.misses(), 1);
    }

    #[test]
    fn reads_written_chunk() {
        let cache = StreamCache::new(2, CHUNK * 4, 2);
        cache.write_chunk(1, 3, &stereo_chunk(0.25, -0.5));
        let mut hint = 0;
        assert_eq!(
            cache.read_stereo(CHUNK * 3 + 7, &mut hint),
            Some((0.25, -0.5))
        );
        assert_eq!(hint, 1);
        assert_eq!(cache.slot_chunk(1), Some(3));
        assert_eq!(cache.slot_chunk(0), None);
    }

    #[test]
    fn overwritten_slot_gives_new_chunk_only() {
        let cache = StreamCache::new(2, CHUNK * 4, 1);
        cache.write_chunk(0, 0, &stereo_chunk(0.1, 0.1));
        cache.write_chunk(0, 2, &stereo_chunk(0.2, 0.2));
        let mut hint = 0;
        assert_eq!(cache.read_stereo(5, &mut hint), None);
        assert_eq!(
            cache.read_stereo(CHUNK * 2 + 5, &mut hint),
            Some((0.2, 0.2))
        );
    }

    #[test]
    fn mono_reads_same_sample_on_both_sides() {
        let cache = StreamCache::new(1, CHUNK, 1);
        cache.write_chunk(0, 0, &vec![0.75; STREAM_CHUNK_FRAMES]);
        let mut hint = 0;
        assert_eq!(cache.read_stereo(100, &mut hint), Some((0.75, 0.75)));
    }

    #[test]
    fn short_chunk_ends_with_silence_and_end_of_file_is_silent() {
        let cache = StreamCache::new(1, 10, 1);
        cache.write_chunk(0, 0, &[0.5; 10]);
        let mut hint = 0;
        assert_eq!(cache.read_stereo(9, &mut hint), Some((0.5, 0.5)));
        assert_eq!(cache.read_stereo(10, &mut hint), Some((0.0, 0.0)));
        assert_eq!(cache.chunk_count(), 1);
    }

    #[test]
    fn hints_store_chunk_numbers() {
        let cache = StreamCache::new(2, CHUNK * 10, 2);
        assert_eq!(cache.hint(StreamHint::Play), None);
        cache.set_hint(StreamHint::Play, Some(CHUNK * 3 + 1));
        assert_eq!(cache.hint(StreamHint::Play), Some(3));
        cache.set_hint(StreamHint::Play, None);
        assert_eq!(cache.hint(StreamHint::Play), None);
    }
}
