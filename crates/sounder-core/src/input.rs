//! The link from the audio input callback to the engine.
//!
//! The input callback of the device pushes interleaved samples into a ring
//! buffer. The engine reads them for input monitoring. The link lives as long
//! as the engine: a new input stream uses the same ring buffer, so the engine
//! never gets a new queue and never frees memory on the audio thread.
//!
//! Only one input stream writes at a time. The writer takes the producer with
//! `try_lock`, which never waits: during the change from one stream to the
//! next, a callback can lose one buffer.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use rtrb::{Consumer, Producer, RingBuffer};

/// The length of the ring buffer in frames of 32 channels.
pub const INPUT_RING_FRAMES: usize = 16_384;

/// The largest number of input channels that the link carries.
pub const MAX_INPUT_CHANNELS: usize = 32;

/// The writer side of the input link. The input callback uses it.
#[derive(Debug)]
pub struct InputLink {
    producer: Mutex<Producer<f32>>,
    /// The number of channels of the stream that writes, or 0 without a stream.
    channels: AtomicUsize,
    /// The sample rate of the stream that writes in Hz.
    sample_rate: AtomicU32,
}

impl InputLink {
    /// Make a link and the reader side for the engine.
    pub fn new() -> (Arc<Self>, Consumer<f32>) {
        let (producer, consumer) = RingBuffer::new(INPUT_RING_FRAMES * MAX_INPUT_CHANNELS);
        let link = Self {
            producer: Mutex::new(producer),
            channels: AtomicUsize::new(0),
            sample_rate: AtomicU32::new(0),
        };
        (Arc::new(link), consumer)
    }

    /// Tell the engine the format of a new stream. Call it before the first
    /// [`InputLink::push`]. `channels` 0 tells that no stream writes.
    pub fn set_format(&self, channels: usize, sample_rate: u32) {
        self.sample_rate.store(sample_rate, Ordering::Relaxed);
        self.channels
            .store(channels.min(MAX_INPUT_CHANNELS), Ordering::Release);
    }

    /// The number of channels of the stream that writes, or 0 without a stream.
    pub fn channels(&self) -> usize {
        self.channels.load(Ordering::Acquire)
    }

    /// The sample rate of the stream that writes in Hz, or 0.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate.load(Ordering::Relaxed)
    }

    /// Push `frames` interleaved frames. `sample` gives the sample at an index
    /// of the callback buffer. Gives `false` if the ring buffer is full or
    /// another stream holds the producer. Real-time safe: never waits and
    /// never allocates.
    pub fn push(&self, samples: usize, mut sample: impl FnMut(usize) -> f32) -> bool {
        let Ok(mut producer) = self.producer.try_lock() else {
            return false;
        };
        let Ok(mut chunk) = producer.write_chunk(samples) else {
            return false;
        };
        let (first, second) = chunk.as_mut_slices();
        for (index, target) in first.iter_mut().chain(second.iter_mut()).enumerate() {
            *target = sample(index);
        }
        chunk.commit_all();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_reach_the_reader_with_the_format() {
        let (link, mut consumer) = InputLink::new();
        assert_eq!(link.channels(), 0);
        link.set_format(2, 48_000);
        assert!(link.push(4, |i| i as f32));
        assert_eq!((link.channels(), link.sample_rate()), (2, 48_000));
        let read: Vec<f32> = (0..4).map(|_| consumer.pop().unwrap()).collect();
        assert_eq!(read, [0.0, 1.0, 2.0, 3.0]);
    }

    #[test]
    fn a_full_ring_refuses_the_buffer() {
        let (link, _consumer) = InputLink::new();
        assert!(!link.push(INPUT_RING_FRAMES * MAX_INPUT_CHANNELS + 1, |_| 0.0));
    }
}
