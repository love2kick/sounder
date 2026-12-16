//! Resample recording: the engine writes the signal of tracks or of the
//! master into a ring buffer, and a writer thread of the UI side writes WAV
//! files from it.
//!
//! The ring buffer has one stereo pair for each source, frame-major: the
//! frame of source 1 (left, right), the frame of source 2, and so on. The
//! engine writes only while the transport plays. The first written frame
//! comes with [`Status::ResampleStarted`](crate::Status::ResampleStarted).

use rtrb::{Consumer, Producer, RingBuffer};
use sounder_model::{Tap, TrackId};

use crate::graph::RenderGraph;

/// The largest number of sources of one resample recording.
pub const MAX_RESAMPLE: usize = 4;

/// The length of the ring buffer in frames.
const RING_FRAMES: usize = 1 << 17;

/// A signal that a resample recording takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResampleSource {
    /// The signal of a track at a tap.
    Track(TrackId, Tap),
    /// The output of all tracks before the limiter, without the metronome.
    Master,
}

/// The sources of a resample recording. An empty set stops the recording.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResampleSet {
    sources: [Option<ResampleSource>; MAX_RESAMPLE],
}

impl ResampleSet {
    /// Make a set of at most [`MAX_RESAMPLE`] sources. Gives `None` for more.
    pub fn new(sources: &[ResampleSource]) -> Option<Self> {
        if sources.len() > MAX_RESAMPLE {
            return None;
        }
        let mut set = Self::default();
        for (slot, &source) in set.sources.iter_mut().zip(sources) {
            *slot = Some(source);
        }
        Some(set)
    }

    /// The number of sources.
    pub fn len(&self) -> usize {
        self.sources.iter().flatten().count()
    }

    /// Tell if the set has no source.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Make the queue of the resample recordings: the engine side and the reader side.
pub(crate) fn queue() -> (Producer<f32>, Consumer<f32>) {
    RingBuffer::new(RING_FRAMES * MAX_RESAMPLE * 2)
}

/// The engine side of the resample recording.
pub(crate) struct Resampler {
    producer: Producer<f32>,
    set: ResampleSet,
    /// Tells if the first frame of the current set was written.
    started: bool,
    /// The frames that a full ring buffer lost.
    dropped: u64,
}

impl Resampler {
    pub(crate) fn new(producer: Producer<f32>) -> Self {
        Self {
            producer,
            set: ResampleSet::default(),
            started: false,
            dropped: 0,
        }
    }

    /// Use a new set of sources. An empty set stops the recording.
    pub(crate) fn set(&mut self, set: ResampleSet) {
        self.set = set;
        self.started = false;
        self.dropped = 0;
    }

    /// The frames that a full ring buffer lost in the current recording.
    pub(crate) fn dropped(&self) -> u64 {
        self.dropped
    }

    /// Write the frames of one graph block. `mix` is the graph output.
    /// Gives `true` if this block wrote the first frame of the recording.
    /// Does not allocate.
    pub(crate) fn write(&mut self, graph: &RenderGraph, mix: &[(f32, f32)], playing: bool) -> bool {
        let count = self.set.len();
        if count == 0 || !playing {
            return false;
        }
        let frames = mix.len();
        let Ok(mut chunk) = self.producer.write_chunk(frames * count * 2) else {
            self.dropped += frames as u64;
            return false;
        };
        let (first, second) = chunk.as_mut_slices();
        let mut samples = first.iter_mut().chain(second.iter_mut());
        for (frame, &master) in mix.iter().enumerate() {
            for source in self.set.sources.iter().flatten() {
                let (left, right) = match *source {
                    ResampleSource::Master => master,
                    ResampleSource::Track(track, tap) => graph
                        .track_signal(track, tap)
                        .and_then(|signal| signal.get(frame).copied())
                        .unwrap_or((0.0, 0.0)),
                };
                if let (Some(l), Some(r)) = (samples.next(), samples.next()) {
                    *l = left;
                    *r = right;
                }
            }
        }
        chunk.commit_all();
        let first_block = !self.started;
        self.started = true;
        first_block
    }
}
