//! The audio input of the engine for input monitoring.
//!
//! The input device and the output device run on two clocks. The reader keeps
//! a small reserve of frames in the ring buffer of the [`InputLink`]:
//!
//! 1. After a start (or a gap), it waits until the reserve is full and gives
//!    silence until then.
//! 2. If the input clock is faster, the reserve grows: the reader skips one
//!    frame in a block. If it is slower, the reserve gets smaller: the reader
//!    repeats one frame. One frame in a block of 256 frames corrects up to
//!    0.4 %, much more than the drift of two audio clocks.
//! 3. If the ring buffer has too few frames (an underrun), the reader repeats
//!    the last frame, makes the reserve larger and waits again.

use std::sync::Arc;

use rtrb::Consumer;
use sounder_core::input::{InputLink, MAX_INPUT_CHANNELS};

use crate::graph::MAX_BLOCK;

/// The first reserve in frames.
const START_RESERVE: usize = 512;

/// The largest reserve in frames.
const MAX_RESERVE: usize = 4096;

/// The step of the reserve after an underrun, in frames.
const RESERVE_STEP: usize = 256;

/// The counters of the input reader.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputStats {
    /// The frames that the reader skipped because the input clock is faster.
    pub skipped: u64,
    /// The frames that the reader repeated because the input clock is slower.
    pub repeated: u64,
    /// The number of underruns: the ring buffer had too few frames.
    pub underruns: u64,
    /// The reserve in frames: the input latency of the monitoring in the engine.
    pub reserve: usize,
}

/// The reader of the input link on the audio thread.
pub(crate) struct InputReader {
    consumer: Consumer<f32>,
    link: Arc<InputLink>,
    /// The channels of the stream that the reader follows.
    channels: usize,
    /// The frames of the current graph block, interleaved.
    block: Box<[f32]>,
    /// The last frame that the reader gave.
    last: [f32; MAX_INPUT_CHANNELS],
    /// Tells if the reserve is full and the reader gives input.
    primed: bool,
    stats: InputStats,
}

impl InputReader {
    /// Make a reader for `consumer`, the reader side of `link`.
    pub(crate) fn new(link: Arc<InputLink>, consumer: Consumer<f32>) -> Self {
        Self {
            consumer,
            link,
            channels: 0,
            block: vec![0.0; MAX_BLOCK * MAX_INPUT_CHANNELS].into_boxed_slice(),
            last: [0.0; MAX_INPUT_CHANNELS],
            primed: false,
            stats: InputStats {
                reserve: START_RESERVE,
                ..InputStats::default()
            },
        }
    }

    /// The counters of the reader.
    pub(crate) fn stats(&self) -> InputStats {
        self.stats
    }

    /// Read `frames` frames for a graph block. Gives the interleaved samples
    /// and the number of channels: 0 if no input stream writes. Does not
    /// allocate.
    pub(crate) fn read(&mut self, frames: usize) -> (&[f32], usize) {
        let frames = frames.min(MAX_BLOCK);
        let channels = self.link.channels();
        if channels != self.channels {
            // A new stream: the old samples have another layout.
            self.discard();
            self.channels = channels;
            self.primed = false;
        }
        if channels == 0 {
            return (&[], 0);
        }
        let available = self.consumer.slots() / channels;
        let reserve = self.stats.reserve;
        if !self.primed {
            if available < frames + reserve {
                self.block[..frames * channels].fill(0.0);
                return (&self.block[..frames * channels], channels);
            }
            self.primed = true;
        }
        let (take, extra) = if available < frames {
            self.stats.underruns += 1;
            self.stats.reserve = (reserve + RESERVE_STEP).min(MAX_RESERVE);
            self.primed = false;
            (available, 0)
        } else if available > frames + reserve * 3 / 2 {
            self.stats.skipped += 1;
            (frames, 1)
        } else if available < frames + reserve / 2 {
            self.stats.repeated += 1;
            (frames - 1, 0)
        } else {
            (frames, 0)
        };
        self.fill(take, frames, channels);
        // Skip a frame after the block: the reserve gets one frame smaller.
        self.skip(extra * channels);
        (&self.block[..frames * channels], channels)
    }

    /// Fill the block with `take` frames from the ring buffer and repeat the
    /// last frame up to `frames`.
    fn fill(&mut self, take: usize, frames: usize, channels: usize) {
        let samples = take * channels;
        if let Ok(chunk) = self.consumer.read_chunk(samples) {
            let (first, second) = chunk.as_slices();
            let target = &mut self.block[..samples];
            target[..first.len()].copy_from_slice(first);
            target[first.len()..].copy_from_slice(second);
            chunk.commit_all();
        }
        if take > 0 {
            let start = (take - 1) * channels;
            self.last[..channels].copy_from_slice(&self.block[start..start + channels]);
        }
        for frame in take..frames {
            let start = frame * channels;
            self.block[start..start + channels].copy_from_slice(&self.last[..channels]);
        }
    }

    /// Remove `samples` samples from the ring buffer.
    fn skip(&mut self, samples: usize) {
        if samples > 0
            && let Ok(chunk) = self.consumer.read_chunk(samples)
        {
            chunk.commit_all();
        }
    }

    /// Remove all samples from the ring buffer.
    fn discard(&mut self) {
        let samples = self.consumer.slots();
        self.skip(samples);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Push `frames` stereo frames with the values `start..` on the left side.
    fn push(link: &InputLink, start: usize, frames: usize) {
        assert!(link.push(frames * 2, |i| (start + i / 2) as f32));
    }

    #[test]
    fn waits_for_the_reserve_then_gives_the_input_in_order() {
        let (link, consumer) = InputLink::new();
        let mut reader = InputReader::new(Arc::clone(&link), consumer);
        assert_eq!(reader.read(256).1, 0, "no stream");
        link.set_format(2, 48_000);
        // The first read sees the new format and drops the older samples.
        reader.read(256);
        push(&link, 0, 256);
        let (block, channels) = reader.read(256);
        assert_eq!(channels, 2);
        assert!(
            block.iter().all(|&s| s == 0.0),
            "silence until the reserve is full"
        );
        push(&link, 256, 1024);
        let (block, _) = reader.read(256);
        let left: Vec<f32> = block.iter().step_by(2).copied().collect();
        assert_eq!(left[0], 0.0);
        assert_eq!(left[255], 255.0);
    }

    #[test]
    fn corrects_a_faster_and_a_slower_input_clock() {
        let (link, consumer) = InputLink::new();
        let mut reader = InputReader::new(Arc::clone(&link), consumer);
        link.set_format(2, 48_000);
        // The first read sees the new format and drops the older samples.
        reader.read(256);
        let mut written = 0;
        push(&link, 0, 1024);
        written += 1024;
        // The input gives 257 frames for each 256 output frames.
        for _ in 0..2000 {
            push(&link, written, 257);
            written += 257;
            reader.read(256);
        }
        let fast = reader.stats();
        assert!(fast.skipped > 0, "{fast:?}");
        assert_eq!(fast.underruns, 0);
        // The input gives 255 frames for each 256 output frames.
        for _ in 0..4000 {
            push(&link, written, 255);
            written += 255;
            reader.read(256);
        }
        let slow = reader.stats();
        assert!(slow.repeated > 0, "{slow:?}");
        assert_eq!(slow.underruns, 0, "the reserve absorbs the drift");
    }

    #[test]
    fn an_underrun_repeats_the_last_frame_and_grows_the_reserve() {
        let (link, consumer) = InputLink::new();
        let mut reader = InputReader::new(Arc::clone(&link), consumer);
        link.set_format(2, 48_000);
        // The first read sees the new format and drops the older samples.
        reader.read(256);
        push(&link, 0, 768);
        for _ in 0..3 {
            reader.read(256);
        }
        let (block, _) = reader.read(256);
        assert_eq!(block[block.len() - 2], 767.0, "the last frame repeats");
        assert_eq!(reader.stats().underruns, 1);
        assert_eq!(reader.stats().reserve, START_RESERVE + RESERVE_STEP);
    }

    #[test]
    fn reading_does_not_allocate() {
        let (link, consumer) = InputLink::new();
        let mut reader = InputReader::new(Arc::clone(&link), consumer);
        link.set_format(2, 48_000);
        // The first read sees the new format and drops the older samples.
        reader.read(256);
        push(&link, 0, 2048);
        assert_no_alloc::assert_no_alloc(|| {
            for _ in 0..4 {
                reader.read(256);
            }
        });
    }
}
