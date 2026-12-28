//! A queue of slow jobs with one or more worker threads.
//!
//! The warp renders and the facts of the audio files in the browser use a
//! queue each. A queue keeps the jobs that did not start:
//! - A new job replaces a waiting job of the same thing (the same clip or the
//!   same list), so a fast series of requests runs one time.
//! - Each job has a priority: the next job is the first job of the lowest
//!   priority number.
//! - [`JobQueue::wait_until`] holds the next job, for example during a drag of
//!   the tempo.
//! - With [`JobQueue::with_rests`] the worker rests after each job, so a drag
//!   with a job for each step does not keep a CPU core busy.
//! - The worker threads start with the first job and stop when the queue is
//!   dropped.

use std::panic::{self, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// The rest after a job as a factor of its time: the jobs take a fifth of one CPU core at most.
const REST: u32 = 4;

/// The longest rest after a job: the job for the end of a drag must come soon.
const LONGEST_REST: Duration = Duration::from_millis(250);

/// The jobs and the wait time. The worker and the owner share it.
struct State<J> {
    /// The waiting jobs with their priority.
    jobs: Vec<(u8, J)>,
    /// No job starts before this time.
    not_before: Instant,
    /// The number of jobs that the workers run now.
    running: usize,
    /// Tells if no job starts for some time after each job.
    rests: bool,
    stop: bool,
}

struct Shared<J> {
    state: Mutex<State<J>>,
    wake: Condvar,
}

impl<J> Shared<J> {
    fn lock(&self) -> MutexGuard<'_, State<J>> {
        // A panic in a job does not hold the lock: the state stays valid.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The function that the workers run for each job.
type Run<J> = Arc<dyn Fn(J) + Send + Sync>;

/// A queue of jobs of type `J` with worker threads.
pub struct JobQueue<J> {
    shared: Arc<Shared<J>>,
    /// The thread name, the number of threads and the job function until
    /// the threads start.
    worker: Option<(String, usize, Run<J>)>,
}

impl<J: Send + 'static> JobQueue<J> {
    /// Make a queue with one worker thread `name` that runs `run` for each job.
    pub fn new(name: &str, run: impl Fn(J) + Send + Sync + 'static) -> Self {
        Self::with_workers(name, 1, run)
    }

    /// Make a queue with `workers` threads (at least one) that run `run` for each job.
    pub fn with_workers(
        name: &str,
        workers: usize,
        run: impl Fn(J) + Send + Sync + 'static,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::new(State {
                    jobs: Vec::new(),
                    not_before: Instant::now(),
                    running: 0,
                    rests: false,
                    stop: false,
                }),
                wake: Condvar::new(),
            }),
            worker: Some((name.to_owned(), workers.max(1), Arc::new(run))),
        }
    }

    /// Let no job start for some time after each job: [`REST`] times as long as the job took,
    /// at most [`LONGEST_REST`]. A job after a longer pause starts at once.
    pub fn with_rests(self) -> Self {
        self.shared.lock().rests = true;
        self
    }

    /// Let no job start before `time`.
    pub fn wait_until(&self, time: Instant) {
        self.shared.lock().not_before = time;
    }

    /// Add a job at the end with the priority 0. See [`JobQueue::push_with`].
    pub fn push(&mut self, job: J, same: impl Fn(&J) -> bool) -> Option<J> {
        self.push_with(0, job, same)
    }

    /// Add a job with the priority `priority` (0 is the first). A waiting job
    /// for which `same` is true is replaced in its place and takes the new
    /// priority: give it back, so the caller can forget it.
    pub fn push_with(&mut self, priority: u8, job: J, same: impl Fn(&J) -> bool) -> Option<J> {
        self.start();
        let mut state = self.shared.lock();
        let old = match state.jobs.iter_mut().find(|(_, waiting)| same(waiting)) {
            Some(waiting) => Some(std::mem::replace(waiting, (priority, job)).1),
            None => {
                state.jobs.push((priority, job));
                None
            }
        };
        drop(state);
        self.shared.wake.notify_one();
        old
    }

    /// Give the waiting jobs for which `same` is true the priority
    /// `priority`. A running job does not change. Tell if a job changed.
    pub fn set_priority(&self, priority: u8, same: impl Fn(&J) -> bool) -> bool {
        let mut changed = false;
        for (old, job) in &mut self.shared.lock().jobs {
            if same(job) && *old != priority {
                *old = priority;
                changed = true;
            }
        }
        changed
    }

    /// Give the priority of the first waiting job for which `same` is true.
    #[cfg(test)]
    pub fn priority_of(&self, same: impl Fn(&J) -> bool) -> Option<u8> {
        let state = self.shared.lock();
        state
            .jobs
            .iter()
            .find(|(_, job)| same(job))
            .map(|(p, _)| *p)
    }

    /// Remove the waiting jobs for which `keep` is false. The running jobs
    /// continue.
    pub fn retain(&self, mut keep: impl FnMut(&J) -> bool) {
        self.shared.lock().jobs.retain(|(_, job)| keep(job));
    }

    /// The number of the waiting jobs and the running jobs.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        let state = self.shared.lock();
        state.jobs.len() + state.running
    }

    /// Tell if [`JobQueue::wait_until`] holds the next job now.
    #[cfg(test)]
    pub fn is_holding(&self) -> bool {
        self.shared.lock().not_before > Instant::now()
    }

    /// Tell if no job waits or runs.
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Start the worker threads if they do not run.
    fn start(&mut self) {
        let Some((name, workers, run)) = self.worker.take() else {
            return;
        };
        for _ in 0..workers {
            let shared = Arc::clone(&self.shared);
            let run = Arc::clone(&run);
            let thread_name = name.clone();
            let spawned = thread::Builder::new().name(name.clone()).spawn(move || {
                // The jobs render audio: subnormal numbers make them slow.
                sounder_core::denormal::flush_denormals();
                while let Some(job) = next_job(&shared) {
                    let start = Instant::now();
                    // A panic ends this job only: the next jobs still run.
                    let result = panic::catch_unwind(AssertUnwindSafe(|| run(job)));
                    if result.is_err() {
                        tracing::error!(name = thread_name, "A job of the worker thread panicked");
                    }
                    let mut state = shared.lock();
                    state.running -= 1;
                    if state.rests {
                        let end = Instant::now();
                        state.not_before = end + ((end - start) * REST).min(LONGEST_REST);
                    }
                }
            });
            if let Err(error) = spawned {
                // Without a thread the jobs wait: the clips play the old render.
                tracing::warn!(%error, name, "Cannot start a worker thread");
            }
        }
    }
}

impl<J> Drop for JobQueue<J> {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.wake.notify_all();
    }
}

/// Wait for the next job that can start and mark it as running. Give `None`
/// when the queue stops.
fn next_job<J>(shared: &Shared<J>) -> Option<J> {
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
            // The first job of the lowest priority number.
            let next = (0..state.jobs.len())
                .min_by_key(|&i| state.jobs[i].0)
                .unwrap_or(0);
            state.running += 1;
            return Some(state.jobs.remove(next).1);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_new_job_replaces_the_waiting_job_of_the_same_thing() {
        let (tx, rx) = mpsc::channel();
        let mut queue = JobQueue::new("test-queue", move |job: (u32, u32)| {
            tx.send(job).unwrap();
        });
        queue.wait_until(Instant::now() + Duration::from_millis(200));
        assert!(queue.push((1, 10), |j| j.0 == 1).is_none());
        assert!(queue.push((2, 20), |j| j.0 == 2).is_none());
        assert_eq!(queue.push((1, 11), |j| j.0 == 1), Some((1, 10)));
        assert_eq!(queue.len(), 2);
        let first = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let second = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        // The newer job of clip 1 keeps the place of the old job.
        assert_eq!((first, second), ((1, 11), (2, 20)));
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    }

    #[test]
    fn retain_cancels_waiting_jobs() {
        let (tx, rx) = mpsc::channel();
        let mut queue = JobQueue::new("test-queue", move |job: u32| {
            tx.send(job).unwrap();
        });
        queue.wait_until(Instant::now() + Duration::from_millis(200));
        for job in 0..5 {
            queue.push(job, |_| false);
        }
        queue.retain(|job| *job == 3);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), 3);
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
    }

    #[test]
    fn jobs_of_a_lower_priority_number_run_first() {
        let (tx, rx) = mpsc::channel();
        let mut queue = JobQueue::new("test-queue", move |job: u32| {
            tx.send(job).unwrap();
        });
        queue.wait_until(Instant::now() + Duration::from_millis(200));
        queue.push_with(2, 1, |_| false);
        queue.push_with(1, 2, |_| false);
        queue.push_with(0, 3, |_| false);
        queue.push_with(1, 4, |_| false);
        let order: Vec<u32> = (0..4)
            .map(|_| rx.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect();
        assert_eq!(order, [3, 2, 4, 1]);
    }

    #[test]
    fn two_workers_run_two_jobs_at_the_same_time() {
        let (tx, rx) = mpsc::channel();
        let gate = Arc::new(std::sync::Barrier::new(2));
        let mut queue = JobQueue::with_workers("test-queue", 2, move |job: u32| {
            // Each job waits for the other: one worker alone never passes.
            gate.wait();
            tx.send(job).unwrap();
        });
        queue.push(1, |_| false);
        queue.push(2, |_| false);
        let mut done: Vec<u32> = (0..2)
            .map(|_| rx.recv_timeout(Duration::from_secs(5)).unwrap())
            .collect();
        done.sort_unstable();
        assert_eq!(done, [1, 2]);
    }

    #[test]
    fn a_panic_in_a_job_does_not_stop_the_next_jobs() {
        let (tx, rx) = mpsc::channel();
        let mut queue = JobQueue::new("test-queue", move |job: u32| {
            assert_ne!(job, 1, "a test panic");
            tx.send(job).unwrap();
        });
        queue.push(1, |_| false);
        queue.push(2, |_| false);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), 2);
        std::thread::sleep(Duration::from_millis(50));
        assert!(queue.is_empty());
    }

    /// The jobs of a long drag leave most of the time free, and the last one still runs.
    #[test]
    fn a_queue_with_rests_leaves_the_core_free_between_the_jobs() {
        const JOB: Duration = Duration::from_millis(10);
        let (tx, rx) = mpsc::channel();
        let mut queue = JobQueue::new("test-queue", move |job: u32| {
            let start = Instant::now();
            thread::sleep(JOB);
            tx.send((job, start, Instant::now())).unwrap();
        })
        .with_rests();
        let end = Instant::now() + Duration::from_millis(400);
        let mut last = 0;
        while Instant::now() < end {
            last += 1;
            queue.push(last, |_| true);
            thread::sleep(Duration::from_millis(1));
        }
        let mut runs: Vec<(u32, Instant, Instant)> = Vec::new();
        while runs.last().is_none_or(|(job, ..)| *job != last) {
            runs.push(rx.recv_timeout(Duration::from_secs(10)).unwrap());
        }
        assert!(runs.len() > 1);
        for pair in runs.windows(2) {
            let ((.., before), (_, next, _)) = (pair[0], pair[1]);
            assert!(next - before >= JOB * REST, "{:?}", next - before);
        }
        // After a pause a job starts at once.
        thread::sleep(LONGEST_REST);
        let start = Instant::now();
        queue.push(0, |_| true);
        let (_, begin, _) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(begin - start < LONGEST_REST / 2, "{:?}", begin - start);
    }
}
