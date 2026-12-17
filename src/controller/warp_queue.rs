//! The queue of the warp renders: one worker thread (see [`JobQueue`])
//! renders the clips one after the other.
//!
//! A drag of the tempo field asks for a render for each frame of the drag. The
//! queue keeps only the newest job of each clip, and after a tempo change the
//! jobs wait [`TEMPO_WAIT`]. Thus a drag renders each clip one time, after the
//! drag. Until the render is ready, the engine reads the old render faster or
//! slower, so the clip stays on the grid.

use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use sounder_core::buffer::AudioBuffer;
use sounder_model::{AudioTimelineClip, ClipId, ClipTempo, Stretched, TrackId};

use crate::job_queue::JobQueue;

/// The wait after the last tempo change before a render starts.
pub(super) const TEMPO_WAIT: Duration = Duration::from_millis(150);

/// The clip of a render: a timeline clip, or the clip of a session slot
/// (track and scene).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WarpTarget {
    Clip(ClipId),
    Slot(TrackId, usize),
}

/// The key of a render: the clip, the tempo key and the render key.
pub(super) type RenderKey = (WarpTarget, u64, u64);

/// A finished warp render.
pub(super) struct WarpDone {
    pub(super) target: WarpTarget,
    /// The source that the render used.
    pub(super) original: Arc<AudioBuffer>,
    pub(super) stretched: Stretched,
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
}

impl WarpQueue {
    /// Make a queue that sends each finished render to `done`.
    pub(super) fn new(done: Sender<WarpDone>) -> Self {
        let queue = JobQueue::new("sounder-warp", move |job: WarpJob| {
            let stretched = crate::warp_render::render(&job.audio, &job.original, &job.tempo);
            // The receiver is gone only when Sounder stops.
            let _ = done.send(WarpDone {
                target: job.key.0,
                original: job.original,
                stretched,
            });
        });
        Self { queue }
    }

    /// Let no job start for [`TEMPO_WAIT`] from now. A tempo change calls this.
    pub(super) fn wait_for_tempo(&self) {
        self.queue.wait_until(Instant::now() + TEMPO_WAIT);
    }

    /// Add a job. A job of the same clip that did not start is replaced: give
    /// its key, so the caller can forget it.
    pub(super) fn push(&mut self, job: WarpJob) -> Option<RenderKey> {
        let target = job.key.0;
        self.queue
            .push(job, |waiting| waiting.key.0 == target)
            .map(|old| old.key)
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
