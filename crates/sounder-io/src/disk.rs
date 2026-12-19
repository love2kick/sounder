//! The disk thread: streams cache files into [`StreamCache`] slots.
//!
//! The thread reads the hints of each cache and loads the chunks that the
//! reader needs next. The order of priority:
//!
//! 1. The first chunks after the play position.
//! 2. The chunks at the start of the clip content.
//! 3. The chunks at the transport loop start.
//! 4. The other chunks after the play position.
//!
//! When the last `Arc` to a cache outside this thread is dropped, the thread
//! closes the stream.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use sounder_core::stream::{STREAM_CHUNK_FRAMES, StreamCache, StreamHint};

use crate::import::StreamFile;

/// The number of chunks after the play position that the thread keeps loaded.
const READ_AHEAD_CHUNKS: u64 = 8;

/// The number of chunks at the content start and at the loop start that the thread keeps loaded.
const EDGE_CHUNKS: u64 = 2;

/// The number of slots in each cache. There are spare slots for a change of the play position.
pub const STREAM_SLOTS: usize = (READ_AHEAD_CHUNKS + 2 * EDGE_CHUNKS) as usize + 2;

/// The sleep time of the thread when no chunk is to load.
const IDLE_SLEEP: Duration = Duration::from_millis(5);

/// The longest wait for a new stream while the thread has none. It is also
/// the longest time until the thread sees the stop flag.
const NO_STREAM_WAIT: Duration = Duration::from_millis(100);

/// The size of one sample in a cache file.
const SAMPLE_BYTES: usize = 4;

/// The disk thread. Drop it to stop the thread.
pub struct DiskStreamer {
    sender: Sender<Stream>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl DiskStreamer {
    /// Start the disk thread.
    ///
    /// # Errors
    ///
    /// Gives an error if the system cannot start a thread.
    pub fn start() -> io::Result<Self> {
        let (sender, receiver) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("sounder-disk".into())
            .spawn(move || run(&receiver, &thread_stop))?;
        Ok(Self {
            sender,
            stop,
            thread: Some(thread),
        })
    }

    /// Open a cache file for streaming. Give the cache that the clip player reads.
    ///
    /// The cache is empty at first. The thread loads chunks after the player
    /// sets the hints.
    ///
    /// # Errors
    ///
    /// Gives an error if the file cannot be opened, or if the disk thread stopped.
    pub fn open(&self, file: &StreamFile) -> io::Result<Arc<StreamCache>> {
        let cache = Arc::new(
            StreamCache::new(file.channels, file.frames, STREAM_SLOTS).with_file(file.path.clone()),
        );
        let stream = Stream {
            cache: Arc::clone(&cache),
            file: File::open(&file.path)?,
            bytes: Vec::new(),
            samples: Vec::new(),
        };
        self.sender
            .send(stream)
            .map_err(|_| io::Error::other("the disk thread stopped"))?;
        Ok(cache)
    }
}

impl Drop for DiskStreamer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// One open stream in the disk thread.
struct Stream {
    cache: Arc<StreamCache>,
    file: File,
    bytes: Vec<u8>,
    samples: Vec<f32>,
}

impl Stream {
    /// Load one missing chunk. Give `true` if the stream loaded a chunk.
    fn load_next_chunk(&mut self) -> io::Result<bool> {
        let wanted = wanted_chunks(&self.cache);
        let cached: Vec<Option<u64>> = (0..self.cache.slot_count())
            .map(|slot| self.cache.slot_chunk(slot))
            .collect();

        let Some(&chunk) = wanted.iter().find(|chunk| !cached.contains(&Some(**chunk))) else {
            return Ok(false);
        };
        // Use an empty slot, or a slot with a chunk that the reader does not need.
        let Some(slot) = cached
            .iter()
            .position(|cached| cached.is_none_or(|c| !wanted.contains(&c)))
        else {
            return Ok(false);
        };
        self.read_chunk(chunk)?;
        self.cache.write_chunk(slot, chunk, &self.samples);
        Ok(true)
    }

    /// Read a chunk from the file into `samples`.
    fn read_chunk(&mut self, chunk: u64) -> io::Result<()> {
        let channels = self.cache.channels();
        let first_frame = chunk * STREAM_CHUNK_FRAMES as u64;
        let frames =
            (self.cache.total_frames() - first_frame).min(STREAM_CHUNK_FRAMES as u64) as usize;
        self.bytes.resize(frames * channels * SAMPLE_BYTES, 0);
        self.file.seek(SeekFrom::Start(
            first_frame * (channels * SAMPLE_BYTES) as u64,
        ))?;
        self.file.read_exact(&mut self.bytes)?;
        self.samples.clear();
        self.samples.extend(
            self.bytes
                .as_chunks::<SAMPLE_BYTES>()
                .0
                .iter()
                .map(|bytes| f32::from_le_bytes(*bytes)),
        );
        Ok(())
    }
}

/// Give the chunks that the reader needs, most important first, without duplicates.
fn wanted_chunks(cache: &StreamCache) -> Vec<u64> {
    let count = cache.chunk_count();
    let range = |hint: StreamHint, length: u64| {
        cache
            .hint(hint)
            .map(|first| first..(first + length).min(count))
            .into_iter()
            .flatten()
    };
    let mut wanted = Vec::with_capacity(STREAM_SLOTS);
    let ordered = range(StreamHint::Play, EDGE_CHUNKS)
        .chain(range(StreamHint::Start, EDGE_CHUNKS))
        .chain(range(StreamHint::Loop, EDGE_CHUNKS))
        .chain(range(StreamHint::Play, READ_AHEAD_CHUNKS));
    for chunk in ordered {
        if !wanted.contains(&chunk) {
            wanted.push(chunk);
        }
    }
    wanted
}

/// The loop of the disk thread.
fn run(receiver: &Receiver<Stream>, stop: &AtomicBool) {
    let mut streams: Vec<Stream> = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        if streams.is_empty() {
            // Nothing to load: wait for a stream instead of a wake-up each 5 ms.
            match receiver.recv_timeout(NO_STREAM_WAIT) {
                Ok(stream) => streams.push(stream),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        streams.extend(receiver.try_iter());
        // The thread has the only reference: no player reads this cache now.
        streams.retain(|stream| Arc::strong_count(&stream.cache) > 1);

        let mut loaded = false;
        for stream in &mut streams {
            match stream.load_next_chunk() {
                Ok(true) => loaded = true,
                Ok(false) => {}
                Err(error) => tracing::warn!(%error, "Cannot read a stream chunk"),
            }
        }
        if !loaded {
            thread::sleep(IDLE_SLEEP);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::import::tests::{test_dir, write_sine_wav};
    use crate::import::{ImportOptions, ImportedSource, import_audio_file};

    /// Wait until `ready` gives `true`, at most two seconds.
    fn wait_for(mut ready: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(2) {
            if ready() {
                return true;
            }
            thread::sleep(Duration::from_millis(2));
        }
        false
    }

    #[test]
    fn streams_the_same_samples_as_memory_import() {
        let dir = test_dir("disk");
        // About 4 chunks of audio.
        let wav = write_sine_wav(&dir, 48_000, 2, 130_000);
        let memory = ImportOptions {
            sample_rate: 48_000,
            cache_dir: dir.join("a"),
            stream_threshold: u64::MAX,
        };
        let ImportedSource::Memory(buffer) = import_audio_file(&wav, &memory).unwrap().source
        else {
            panic!()
        };
        let streamed = ImportOptions {
            stream_threshold: 1_000,
            cache_dir: dir.join("b"),
            ..memory
        };
        let ImportedSource::Stream(file) = import_audio_file(&wav, &streamed).unwrap().source
        else {
            panic!()
        };

        let streamer = DiskStreamer::start().unwrap();
        let cache = streamer.open(&file).unwrap();
        cache.set_hint(StreamHint::Play, Some(0));

        let last = file.frames - 1;
        let mut slot = 0;
        assert!(wait_for(|| cache.read_stereo(last, &mut slot).is_some()));
        for frame in (0..file.frames).step_by(997) {
            let streamed = cache.read_stereo(frame, &mut slot).unwrap();
            assert_eq!(
                streamed,
                buffer.stereo_frame(frame as usize),
                "frame {frame}"
            );
        }
    }

    #[test]
    fn loads_chunks_at_new_play_position() {
        let dir = test_dir("disk-seek");
        let wav = write_sine_wav(&dir, 48_000, 1, 48_000 * 30);
        let options = ImportOptions {
            sample_rate: 48_000,
            cache_dir: dir.join("cache"),
            stream_threshold: 1_000,
        };
        let ImportedSource::Stream(file) = import_audio_file(&wav, &options).unwrap().source else {
            panic!()
        };
        let streamer = DiskStreamer::start().unwrap();
        let cache = streamer.open(&file).unwrap();
        let mut slot = 0;

        cache.set_hint(StreamHint::Play, Some(0));
        assert!(wait_for(|| cache.read_stereo(10, &mut slot).is_some()));

        let far = 48_000 * 25;
        cache.set_hint(StreamHint::Play, Some(far));
        assert!(wait_for(|| cache.read_stereo(far, &mut slot).is_some()));
    }

    #[test]
    fn wanted_chunks_are_in_priority_order() {
        let cache = StreamCache::new(1, STREAM_CHUNK_FRAMES as u64 * 100, STREAM_SLOTS);
        let chunk = |n: u64| Some(n * STREAM_CHUNK_FRAMES as u64);
        cache.set_hint(StreamHint::Play, chunk(10));
        cache.set_hint(StreamHint::Start, chunk(0));
        cache.set_hint(StreamHint::Loop, chunk(11));
        assert_eq!(
            wanted_chunks(&cache),
            [10, 11, 0, 1, 12, 13, 14, 15, 16, 17]
        );
    }

    #[test]
    fn wanted_chunks_stop_at_end_of_file() {
        let cache = StreamCache::new(1, STREAM_CHUNK_FRAMES as u64 * 3, STREAM_SLOTS);
        cache.set_hint(StreamHint::Play, Some(STREAM_CHUNK_FRAMES as u64));
        assert_eq!(wanted_chunks(&cache), [1, 2]);
    }
}
