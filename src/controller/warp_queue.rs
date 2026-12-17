//! The queue of the warp renders: one worker thread renders the clips one
//! after the other.
//!
//! A drag of the tempo field asks for a render for each frame of the drag. The
//! queue keeps only the newest job of each clip, and after a tempo change the
//! jobs wait [`TEMPO_WAIT`]. Thus a drag renders each clip one time, after the
//! drag. Until the render is ready, the engine reads the old render faster or
//! slower, so the clip stays on the grid.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use sounder_core::buffer::AudioBuffer;
use sounder_model::{AudioTimelineClip, ClipId, ClipTempo, Stretched, TrackId};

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

/// The jobs and the wait time. The worker and the UI thread share it.
struct State {
    jobs: Vec<WarpJob>,
    /// No job starts before this time.
    not_before: Instant,
    stop: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        // A panic in a render does not hold the lock: the state stays valid.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The queue with its worker thread. The thread starts with the first job.
pub(super) struct WarpQueue {
    shared: Arc<Shared>,
    done: Sender<WarpDone>,
    started: bool,
}

impl WarpQueue {
    /// Make a queue that sends each finished render to `done`.
    pub(super) fn new(done: Sender<WarpDone>) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new(State {
                    jobs: Vec::new(),
                    not_before: Instant::now(),
                    stop: false,
                }),
                wake: Condvar::new(),
            }),
            done,
            started: false,
        }
    }

    /// Let no job start for [`TEMPO_WAIT`] from now. A tempo change calls this.
    pub(super) fn wait_for_tempo(&self) {
        self.shared.lock().not_before = Instant::now() + TEMPO_WAIT;
    }

    /// Add a job. A job of the same clip that did not start is replaced: give
    /// its key, so the caller can forget it.
    pub(super) fn push(&mut self, job: WarpJob) -> Option<RenderKey> {
        self.start();
        let mut state = self.shared.lock();
        let old = match state.jobs.iter_mut().find(|j| j.key.0 == job.key.0) {
            Some(waiting) => Some(std::mem::replace(waiting, job).key),
            None => {
                state.jobs.push(job);
                None
            }
        };
        drop(state);
        self.shared.wake.notify_one();
        old
    }

    /// Start the worker thread if it does not run.
    fn start(&mut self) {
        if self.started {
            return;
        }
        let shared = Arc::clone(&self.shared);
        let done = self.done.clone();
        let spawned = thread::Builder::new()
            .name("sounder-warp".into())
            .spawn(move || worker(&shared, &done));
        // Without the thread the jobs wait: the clips play the old render.
        self.started = spawned.is_ok();
    }
}

impl Drop for WarpQueue {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.wake.notify_all();
    }
}

/// The loop of the worker: wait for a job, render it, send the result.
fn worker(shared: &Shared, done: &Sender<WarpDone>) {
    while let Some(job) = next_job(shared) {
        let stretched = crate::warp_render::render(&job.audio, &job.original, &job.tempo);
        let result = WarpDone {
            target: job.key.0,
            original: job.original,
            stretched,
        };
        if done.send(result).is_err() {
            return;
        }
    }
}

/// Wait for the next job that can start. Give `None` when the queue stops.
fn next_job(shared: &Shared) -> Option<WarpJob> {
    let mut state = shared.lock();
    loop {
        if state.stop {
            return None;
        }
        let now = Instant::now();
        if state.jobs.is_empty() {
            state = shared
                .wake
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        } else if now < state.not_before {
            let wait = state.not_before - now;
            state = shared
                .wake
                .wait_timeout(state, wait)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        } else {
            return Some(state.jobs.remove(0));
        }
    }
}
