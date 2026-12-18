//! The queue of the warp renders: worker threads (see [`JobQueue`]) render
//! the clips, the clips that play first.
//!
//! A drag of the tempo field asks for a render for each frame of the drag. The
//! queue keeps only the newest job of each clip, and a tempo change within
//! [`TEMPO_WAIT`] of the change before it (a drag) holds the jobs for
//! [`TEMPO_WAIT`]. Thus one typed value renders at once, and a drag renders
//! each clip after the drag. Until the render is ready, the engine stretches
//! the old render in real time: the clip stays on the grid and keeps its pitch.

use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use sounder_core::buffer::AudioBuffer;
use sounder_model::{AudioTimelineClip, ClipId, ClipTempo, Stretched, TrackId};

use crate::job_queue::JobQueue;

/// The wait after the last tempo change of a drag before a render starts.
pub(super) const TEMPO_WAIT: Duration = Duration::from_millis(150);

/// The priority of the render of a clip that plays now (see [`JobQueue::push_with`]).
pub(super) const PLAYING: u8 = 0;

/// The priority of the render of a timeline clip that does not play now.
pub(super) const TIMELINE: u8 = 1;

/// The priority of the render of a session slot that does not play now.
pub(super) const SLOT: u8 = 2;

/// The clip of a render: a timeline clip, the clip of a session slot
/// (track and scene), or a sampler sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WarpTarget {
    Clip(ClipId),
    Slot(TrackId, usize),
    /// A sample of a sampler (track, sample index).
    Sample(TrackId, usize),
}

/// The key of a render: the clip, the tempo key and the render key.
pub(super) type RenderKey = (WarpTarget, u64, u64);

/// A finished warp render.
pub(super) struct WarpDone {
    /// The key of the job.
    pub(super) key: RenderKey,
    /// The source that the render used.
    pub(super) original: Arc<AudioBuffer>,
    /// The render, or `None` if the render failed (a panic).
    pub(super) stretched: Option<Stretched>,
}

/// One render that waits in the queue.
pub(super) struct WarpJob {
    pub(super) key: RenderKey,
    pub(super) original: Arc<AudioBuffer>,
    pub(super) audio: AudioTimelineClip,
    pub(super) tempo: ClipTempo,
}

/// The queue of the warp renders with its worker thread.
pub(super) struct WarpQueue {
    queue: JobQueue<WarpJob>,
    /// The time of the last tempo change.
    last_tempo: Option<Instant>,
}

impl WarpQueue {
    /// Make a queue that sends each finished render to `done`. A machine
    /// with 4 or more cores renders two clips at the same time.
    pub(super) fn new(done: Sender<WarpDone>) -> Self {
        Self::with_render(done, |job| {
            crate::warp_render::render(&job.audio, &job.original, &job.tempo)
        })
    }

    /// Make a queue that renders each job with `render`. Each job sends one
    /// [`WarpDone`], also when `render` panics: then the render is `None`.
    pub(super) fn with_render(
        done: Sender<WarpDone>,
        render: impl Fn(&WarpJob) -> Stretched + Send + Sync + 'static,
    ) -> Self {
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        let workers = if cores >= 4 { 2 } else { 1 };
        let queue = JobQueue::with_workers("sounder-warp", workers, move |job: WarpJob| {
            let stretched =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| render(&job))).ok();
            if stretched.is_none() {
                tracing::error!(?job.key, "A warp render panicked");
            }
            // The receiver is gone only when Sounder stops.
            let _ = done.send(WarpDone {
                key: job.key,
                original: job.original,
                stretched,
            });
        });
        Self {
            queue,
            last_tempo: None,
        }
    }

    /// Tell the queue about a tempo change. A change within [`TEMPO_WAIT`] of
    /// the change before it is a drag: no job starts for [`TEMPO_WAIT`] from now.
    pub(super) fn tempo_changed(&mut self) {
        let now = Instant::now();
        if self
            .last_tempo
            .is_some_and(|last| now.duration_since(last) < TEMPO_WAIT)
        {
            self.queue.wait_until(now + TEMPO_WAIT);
        }
        self.last_tempo = Some(now);
    }

    /// Tell if the queue holds the jobs after a drag of the tempo.
    #[cfg(test)]
    pub(super) fn is_holding(&self) -> bool {
        self.queue.is_holding()
    }

    /// Add a job with the priority `priority` ([`PLAYING`], [`TIMELINE`] or
    /// [`SLOT`]). A job of the same clip that did not start is replaced: give
    /// its key, so the caller can forget it.
    pub(super) fn push(&mut self, priority: u8, job: WarpJob) -> Option<RenderKey> {
        let target = job.key.0;
        self.queue
            .push_with(priority, job, |waiting| waiting.key.0 == target)
            .map(|old| old.key)
    }

    /// Give the waiting job of `target` the priority `priority`. Tell if it changed.
    pub(super) fn set_priority(&self, priority: u8, target: WarpTarget) -> bool {
        self.queue
            .set_priority(priority, |waiting| waiting.key.0 == target)
    }

    /// Give the priority of the waiting job of `target`.
    #[cfg(test)]
    pub(super) fn waiting_priority(&self, target: WarpTarget) -> Option<u8> {
        self.queue.priority_of(|waiting| waiting.key.0 == target)
    }

    /// Remove the waiting jobs of clips that `keep` refuses (deleted clips).
    /// Give the keys of the removed jobs.
    pub(super) fn cancel(&self, mut keep: impl FnMut(WarpTarget) -> bool) -> Vec<RenderKey> {
        let mut removed = Vec::new();
        self.queue.retain(|job| {
            let keep = keep(job.key.0);
            if !keep {
                removed.push(job.key);
            }
            keep
        });
        removed
    }
}
