//! A real-time safe worker pool for the tracks of the render graph.
//!
//! The UI thread makes the pool: it starts a fixed number of threads. The
//! audio thread gives the pool one job for each sub-block: a list of tasks
//! (track indices). The audio thread works on the tasks too, so no task waits
//! for a sleeping worker. The steps of a job:
//!
//! 1. The audio thread writes the job data and then the claim word
//!    (generation, number of tasks and next task index) with release order.
//! 2. Workers and the audio thread take tasks with a compare-and-swap on the
//!    claim word. A claim of an old generation fails, so a late worker never
//!    takes a task of the next job. The number of tasks is in the word too: a
//!    late worker must not compare its old index with the number of the next job.
//! 3. After each task, the done counter goes up, also after a panic of the
//!    task. The audio thread waits until all tasks are done. After a panic on
//!    a worker, the audio thread does all tasks of later jobs itself.
//!
//! A worker spins for [`SPIN_TIME`] after its last task, then parks. At the end
//! of a block the audio thread calls [`WorkerPool::rest`]: the idle workers then
//! park at once, because no job comes before the next block. The audio
//! thread wakes a parked worker with `unpark`: a system call that does not
//! block. The pool never allocates and never locks after the start.

use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle, Thread};
use std::time::{Duration, Instant};

/// The time that an idle worker spins before it parks.
const SPIN_TIME: Duration = Duration::from_micros(100);

/// The longest time that a worker runs without a sleep. A worker with
/// real-time priority must sleep now and then: the system stops a process
/// whose real-time thread runs longer than its CPU time limit without a
/// pause (`RLIMIT_RTTIME`, 200 ms with RTKit). With small audio blocks, the
/// next job can come before [`SPIN_TIME`] is over, so a worker would never park.
const MAX_RUN_TIME: Duration = Duration::from_millis(20);

/// The length of the short sleep after [`MAX_RUN_TIME`].
const SHORT_SLEEP: Duration = Duration::from_micros(20);

/// The number of low bits of the claim word for the task index. The number of tasks
/// has the same number of bits above it.
const INDEX_BITS: u32 = 16;

/// The mask of the task index in the claim word, and the most tasks of a job.
const INDEX_MASK: u64 = (1 << INDEX_BITS) - 1;

/// The place of the generation in the claim word: the high half.
const GENERATION_SHIFT: u32 = 2 * INDEX_BITS;

/// The function that runs one task: `(data, task)`.
pub(crate) type TaskFn = unsafe fn(*mut (), usize);

/// The data of the pool that all threads share.
struct Shared {
    /// The generation (high half), the number of tasks and the next task index (low bits).
    claim: AtomicU64,
    /// The number of finished tasks of the current job.
    done: AtomicUsize,
    /// The job data. Valid while a task of the current generation is not done.
    data: AtomicPtr<()>,
    /// The task function as an address. Set before the claim word.
    run: AtomicUsize,
    /// Tells the workers to end.
    stop: AtomicBool,
    /// One flag for each worker: `true` while the worker parks.
    parked: Box<[AtomicBool]>,
    /// Tells if a task panicked on a worker. The worker thread is gone, so
    /// the calling thread then does all tasks.
    broken: AtomicBool,
    /// The time in nanoseconds that each worker spent on jobs since the last
    /// [`WorkerPool::take_busy_nanos`].
    busy: Box<[AtomicU64]>,
    /// The number of jobs since the last [`WorkerPool::take_jobs`].
    jobs: AtomicU64,
    /// The time in nanoseconds that the calling thread waited for the
    /// workers since the last [`WorkerPool::take_wait_nanos`].
    wait: AtomicU64,
    /// The time that an idle worker spins before it parks.
    spin: Duration,
    /// Tells the workers that the block ended: no job comes before the next
    /// [`WorkerPool::wake`], so an idle worker parks at once.
    resting: AtomicBool,
}

/// The worker pool. Share it with `Arc<WorkerPool>`: the last owner stops the threads.
pub struct WorkerPool {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
    /// The thread handles, for `unpark`.
    handles: Box<[Thread]>,
    /// The generation of the last job. Only the audio thread changes it.
    generation: AtomicU64,
    /// The errors of the start function of the workers.
    start_errors: Vec<String>,
}

impl std::fmt::Debug for WorkerPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerPool")
            .field("workers", &self.threads.len())
            .finish_non_exhaustive()
    }
}

impl WorkerPool {
    /// Start a pool with `workers` threads. Call this in the UI thread.
    ///
    /// With the audio thread, `workers + 1` threads process the tracks.
    ///
    /// # Errors
    ///
    /// Gives an error if the system cannot start a thread.
    pub fn new(workers: usize) -> std::io::Result<Self> {
        Self::with_start(workers, |_| Ok(()))
    }

    /// Start a pool with `workers` threads that each call `start` with their
    /// index (from 0) once before their loop, for example to get real-time
    /// priority or a CPU set. Call this in the UI thread: it waits until each
    /// worker has called `start`. [`WorkerPool::start_errors`] gives the
    /// errors of `start`.
    ///
    /// # Errors
    ///
    /// Gives an error if the system cannot start a thread.
    pub fn with_start(
        workers: usize,
        start: fn(usize) -> Result<(), String>,
    ) -> std::io::Result<Self> {
        Self::with_spin(workers, start, SPIN_TIME)
    }

    /// Start a pool whose idle workers park at once, without a spin and
    /// without real-time priority. Use it for the offline render: no core
    /// spins while the calling thread does the serial work of a block.
    ///
    /// # Errors
    ///
    /// Gives an error if the system cannot start a thread.
    pub fn parked(workers: usize) -> std::io::Result<Self> {
        Self::with_spin(workers, |_| Ok(()), Duration::ZERO)
    }

    /// Tell if the pool is for an offline render (see [`WorkerPool::parked`]).
    pub(crate) fn is_offline(&self) -> bool {
        self.shared.spin.is_zero()
    }

    /// Start a pool like [`WorkerPool::with_start`], with `spin` as the time
    /// that an idle worker spins before it parks.
    fn with_spin(
        workers: usize,
        start: fn(usize) -> Result<(), String>,
        spin: Duration,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            claim: AtomicU64::new(0),
            done: AtomicUsize::new(0),
            data: AtomicPtr::new(std::ptr::null_mut()),
            run: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            parked: (0..workers).map(|_| AtomicBool::new(false)).collect(),
            broken: AtomicBool::new(false),
            busy: (0..workers).map(|_| AtomicU64::new(0)).collect(),
            jobs: AtomicU64::new(0),
            wait: AtomicU64::new(0),
            spin,
            resting: AtomicBool::new(false),
        });
        let (started, results) = mpsc::channel();
        let mut threads = Vec::with_capacity(workers);
        for index in 0..workers {
            let shared = Arc::clone(&shared);
            let started = started.clone();
            let thread = thread::Builder::new()
                .name(format!("sounder-worker-{index}"))
                .spawn(move || {
                    // The receiver lives until all workers report: the send cannot fail.
                    let _ = started.send(start(index));
                    // Drop the sender now: the pool waits for all senders to go.
                    drop(started);
                    worker_loop(&shared, index);
                })?;
            threads.push(thread);
        }
        drop(started);
        let start_errors = results.iter().filter_map(Result::err).collect();
        let handles = threads.iter().map(|t| t.thread().clone()).collect();
        Ok(Self {
            shared,
            threads,
            handles,
            generation: AtomicU64::new(0),
            start_errors,
        })
    }

    /// The errors of the start function of [`WorkerPool::with_start`], one for
    /// each worker where it failed. Empty if all workers started well.
    pub fn start_errors(&self) -> &[String] {
        &self.start_errors
    }

    /// The number of worker threads (without the audio thread).
    pub fn workers(&self) -> usize {
        self.threads.len()
    }

    /// Give the time in nanoseconds that all workers spent on jobs since the
    /// last call, and start the count again. Real-time safe: one atomic swap
    /// for each worker.
    pub fn take_busy_nanos(&self) -> u64 {
        self.shared
            .busy
            .iter()
            .map(|busy| busy.swap(0, Ordering::Relaxed))
            .sum()
    }

    /// Wake the parked workers before a job comes, so their wake-up time
    /// overlaps with the work of the calling thread. The workers spin for
    /// [`SPIN_TIME`] and park again if no job comes. Real-time safe: `unpark`
    /// does not block.
    pub fn wake(&self) {
        self.shared.resting.store(false, Ordering::Release);
        if self.shared.broken.load(Ordering::Relaxed) {
            return;
        }
        for (parked, handle) in self.shared.parked.iter().zip(&self.handles) {
            if parked.load(Ordering::Relaxed) {
                handle.unpark();
            }
        }
    }

    /// Give the number of jobs since the last call, and start the count again.
    pub fn take_jobs(&self) -> u64 {
        self.shared.jobs.swap(0, Ordering::Relaxed)
    }

    /// Give the time in nanoseconds that the calling thread waited for the
    /// workers at the end of the jobs since the last call, and start again.
    pub fn take_wait_nanos(&self) -> u64 {
        self.shared.wait.swap(0, Ordering::Relaxed)
    }

    /// Tell the workers that the block ended. An idle worker then parks at
    /// once instead of spinning for the spin time: no job comes before the
    /// next [`WorkerPool::wake`]. Real-time safe: one atomic store.
    pub fn rest(&self) {
        self.shared.resting.store(true, Ordering::Release);
    }

    /// Run tasks `0..count` on the workers and on the calling thread. Return
    /// when all tasks are done. Real-time safe: no allocation, no lock.
    ///
    /// # Safety
    ///
    /// `run(data, task)` must be safe to call for each task in `0..count`, on
    /// any thread, and at the same time for different tasks. `data` must stay
    /// valid until this function returns.
    pub(crate) unsafe fn run(&self, count: usize, data: *mut (), run: TaskFn) {
        if count == 0 {
            return;
        }
        let shared = &*self.shared;
        // No project has so many tracks: such a job is slower, not wrong.
        if shared.broken.load(Ordering::Relaxed) || count as u64 > INDEX_MASK {
            for task in 0..count {
                // SAFETY: the caller guarantees the job contract.
                unsafe { run(data, task) };
            }
            return;
        }
        // Generation 0 is the start value of the workers: skip it after a wrap.
        let generation = (self.generation.load(Ordering::Relaxed) + 1) & u64::from(u32::MAX);
        let generation = generation.max(1);
        self.generation.store(generation, Ordering::Relaxed);
        shared.jobs.fetch_add(1, Ordering::Relaxed);
        shared.resting.store(false, Ordering::Relaxed);
        shared.done.store(0, Ordering::Relaxed);
        shared.data.store(data, Ordering::Relaxed);
        shared.run.store(run as usize, Ordering::Relaxed);
        // Publish the job: the order makes the stores above visible to a
        // claim. It is `SeqCst`, not only release: the load of `parked` below
        // must not come before it, else a worker that parks now can miss the job.
        shared
            .claim
            .store(claim_word(generation, count), Ordering::SeqCst);
        for (parked, handle) in shared.parked.iter().zip(&self.handles) {
            if parked.load(Ordering::SeqCst) {
                handle.unpark();
            }
        }

        // SAFETY: the caller guarantees the job contract.
        unsafe { work(shared, generation) };
        let waited = Instant::now();
        let mut spins = 0_u32;
        while shared.done.load(Ordering::Acquire) < count {
            // A worker runs a task that it claimed. Wait for it.
            spins += 1;
            if spins.is_multiple_of(1024) {
                thread::yield_now();
            } else {
                std::hint::spin_loop();
            }
        }
        let nanos = waited.elapsed().as_nanos() as u64;
        shared.wait.fetch_add(nanos, Ordering::Relaxed);
    }
}

impl Drop for WorkerPool {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        for handle in self.handles.iter() {
            handle.unpark();
        }
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// Give the claim word of a new job with `count` tasks (at most [`INDEX_MASK`]).
fn claim_word(generation: u64, count: usize) -> u64 {
    (generation << GENERATION_SHIFT) | ((count as u64) << INDEX_BITS)
}

/// Claim and run tasks of `generation` until no task is left.
///
/// # Safety
///
/// The job of `generation` must follow the contract of [`WorkerPool::run`].
unsafe fn work(shared: &Shared, generation: u64) {
    loop {
        let claim = shared.claim.load(Ordering::Acquire);
        if claim >> GENERATION_SHIFT != generation {
            return;
        }
        let task = claim & INDEX_MASK;
        if task >= (claim >> INDEX_BITS) & INDEX_MASK {
            return;
        }
        if shared
            .claim
            .compare_exchange_weak(claim, claim + 1, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            continue;
        }
        // The claim of an unfinished task keeps the job data valid: the audio
        // thread waits for this task before it starts a new job.
        let data = shared.data.load(Ordering::Relaxed);
        let address = shared.run.load(Ordering::Relaxed);
        // SAFETY: `address` is the `TaskFn` that `WorkerPool::run` stored for
        // this generation, and the claim above makes it visible.
        let run: TaskFn = unsafe { std::mem::transmute::<usize, TaskFn>(address) };
        let _done = TaskDone(shared);
        // SAFETY: the task index is claimed only once, so no other thread runs
        // this task; the caller of `WorkerPool::run` guarantees the rest.
        unsafe { run(data, task as usize) };
    }
}

/// Count a task as done when it ends, also when it panics: the audio thread
/// waits for the count.
struct TaskDone<'a>(&'a Shared);

impl Drop for TaskDone<'_> {
    fn drop(&mut self) {
        if thread::panicking() {
            self.0.broken.store(true, Ordering::Relaxed);
        }
        self.0.done.fetch_add(1, Ordering::Release);
    }
}

/// The loop of one worker thread.
fn worker_loop(shared: &Shared, index: usize) {
    sounder_core::denormal::flush_denormals();
    let mut seen = 0_u64;
    let mut idle_since = Instant::now();
    let mut awake_since = Instant::now();
    while !shared.stop.load(Ordering::Relaxed) {
        if awake_since.elapsed() >= MAX_RUN_TIME {
            // A sleep, not a yield: only a blocking call resets the limit.
            thread::sleep(SHORT_SLEEP);
            awake_since = Instant::now();
        }
        let generation = shared.claim.load(Ordering::Acquire) >> GENERATION_SHIFT;
        if generation != seen {
            seen = generation;
            let started = Instant::now();
            // SAFETY: the job of this generation follows the contract of `WorkerPool::run`.
            unsafe { work(shared, generation) };
            idle_since = Instant::now();
            let nanos = idle_since.duration_since(started).as_nanos() as u64;
            shared.busy[index].fetch_add(nanos, Ordering::Relaxed);
            continue;
        }
        if idle_since.elapsed() < shared.spin && !shared.resting.load(Ordering::Acquire) {
            std::hint::spin_loop();
            continue;
        }
        shared.parked[index].store(true, Ordering::SeqCst);
        // Check again after the flag: a job that came before the flag gets no unpark.
        if shared.claim.load(Ordering::SeqCst) >> GENERATION_SHIFT == seen
            && !shared.stop.load(Ordering::SeqCst)
        {
            thread::park();
        }
        shared.parked[index].store(false, Ordering::SeqCst);
        idle_since = Instant::now();
        awake_since = idle_since;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Add 1 to the counter of each task. `data` points to the first counter.
    unsafe fn increment(data: *mut (), task: usize) {
        // SAFETY: the test passes a live slice with one counter for each task,
        // and each task writes only its own element.
        unsafe { *data.cast::<u32>().add(task) += 1 };
    }

    #[test]
    fn each_task_runs_once_in_many_jobs() {
        let pool = WorkerPool::new(3).unwrap();
        let mut counters = vec![0_u32; 50];
        for _ in 0..200 {
            let data = counters.as_mut_ptr().cast::<()>();
            // SAFETY: `increment` writes one element for each task index.
            unsafe { pool.run(counters.len(), data, increment) };
        }
        assert!(counters.iter().all(|&c| c == 200));
    }

    #[test]
    fn a_late_worker_takes_no_task_of_a_larger_next_job() {
        // RP-22: the number of tasks was apart from the claim word. A worker with the word of a
        // finished job of 2 tasks read the number of the next job, and one task ran twice.
        let pool = WorkerPool::new(3).unwrap();
        let mut counters = [0_u32; 16];
        for job in 0..400_000 {
            let count = if job % 2 == 0 { 2 } else { counters.len() };
            counters.fill(0);
            let data = counters.as_mut_ptr().cast::<()>();
            // SAFETY: as above.
            unsafe { pool.run(count, data, increment) };
            let once = counters.iter().enumerate();
            let once = once.fold(true, |all, (n, &c)| all && c == u32::from(n < count));
            assert!(once, "job {job} of {count} tasks: {counters:?}");
        }
    }

    #[test]
    fn a_job_with_more_tasks_than_the_claim_word_runs_once() {
        let pool = WorkerPool::new(2).unwrap();
        for count in [INDEX_MASK as usize, INDEX_MASK as usize + 1] {
            let mut counters = vec![0_u32; count];
            let data = counters.as_mut_ptr().cast::<()>();
            // SAFETY: as above.
            unsafe { pool.run(count, data, increment) };
            assert!(counters.iter().all(|&c| c == 1), "{count} tasks");
        }
    }

    #[test]
    fn jobs_work_after_workers_park() {
        let pool = WorkerPool::new(2).unwrap();
        let mut counters = vec![0_u32; 8];
        for _ in 0..3 {
            thread::sleep(SPIN_TIME * 4);
            let data = counters.as_mut_ptr().cast::<()>();
            // SAFETY: as above.
            unsafe { pool.run(counters.len(), data, increment) };
        }
        assert!(counters.iter().all(|&c| c == 3));
        assert_eq!(pool.workers(), 2);
    }

    #[test]
    fn start_function_runs_in_each_worker() {
        let pool = WorkerPool::with_start(3, |_| Err("refused".into())).unwrap();
        assert_eq!(pool.start_errors(), ["refused", "refused", "refused"]);
        let pool = WorkerPool::with_start(2, |index| {
            if index < 2 {
                Ok(())
            } else {
                Err("no such worker".into())
            }
        })
        .unwrap();
        assert!(pool.start_errors().is_empty());
    }

    /// Panic on a worker thread. The calling thread does the task.
    unsafe fn panic_on_a_worker(data: *mut (), task: usize) {
        if thread::current()
            .name()
            .is_some_and(|name| name.starts_with("sounder-worker"))
        {
            panic!("a broken task");
        }
        // SAFETY: as in `increment`.
        unsafe { increment(data, task) };
    }

    #[test]
    fn a_panic_in_a_task_does_not_hang_the_pool() {
        let (done, finished) = mpsc::channel();
        thread::spawn(move || {
            let pool = WorkerPool::new(2).unwrap();
            let mut counters = vec![0_u32; 64];
            for _ in 0..50 {
                let data = counters.as_mut_ptr().cast::<()>();
                // SAFETY: as above.
                unsafe { pool.run(counters.len(), data, panic_on_a_worker) };
            }
            // After the workers broke, the calling thread does all tasks.
            for _ in 0..3 {
                let data = counters.as_mut_ptr().cast::<()>();
                // SAFETY: as above.
                unsafe { pool.run(counters.len(), data, increment) };
            }
            let _ = done.send(counters.iter().all(|&c| c >= 3));
        });
        let result = finished.recv_timeout(Duration::from_secs(10));
        assert_eq!(result, Ok(true));
    }

    /// Spin for about 200 µs in each task.
    unsafe fn spin(_data: *mut (), _task: usize) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_micros(200) {
            std::hint::spin_loop();
        }
    }

    #[test]
    fn busy_time_counts_the_work_of_the_workers() {
        let pool = WorkerPool::new(2).unwrap();
        assert_eq!(pool.take_busy_nanos(), 0);
        for _ in 0..20 {
            pool.wake();
            // SAFETY: `spin` uses no data.
            unsafe { pool.run(6, std::ptr::null_mut(), spin) };
        }
        // A worker adds its time after `run` ends: wait until all workers sleep.
        pool.rest();
        let start = Instant::now();
        while !pool.shared.parked.iter().all(|p| p.load(Ordering::SeqCst)) {
            assert!(start.elapsed() < Duration::from_secs(10), "no sleep");
            std::thread::yield_now();
        }
        // 120 tasks of 200 µs on three threads: the workers did a part of them.
        let busy = pool.take_busy_nanos();
        assert!(busy > 0 && busy < 120 * 1_000_000, "{busy}");
        assert_eq!(pool.take_busy_nanos(), 0);
    }

    #[test]
    fn workers_park_at_once_after_the_block_ends() {
        // D86: a worker spun for the spin time after each block, so three
        // workers kept two cores busy with a project that has little work.
        let pool = WorkerPool::with_spin(2, |_| Ok(()), Duration::from_secs(2)).unwrap();
        let mut counters = vec![0_u32; 8];
        pool.wake();
        let data = counters.as_mut_ptr().cast::<()>();
        // SAFETY: as above.
        unsafe { pool.run(counters.len(), data, increment) };
        pool.rest();
        let start = Instant::now();
        while !pool.shared.parked.iter().all(|p| p.load(Ordering::SeqCst)) {
            assert!(
                start.elapsed() < Duration::from_millis(500),
                "the workers still spin"
            );
            thread::sleep(Duration::from_micros(100));
        }
        // A new block wakes them again and the jobs work.
        pool.wake();
        let data = counters.as_mut_ptr().cast::<()>();
        // SAFETY: as above.
        unsafe { pool.run(counters.len(), data, increment) };
        assert!(counters.iter().all(|&c| c == 2));
    }

    #[test]
    fn empty_job_returns_at_once() {
        let pool = WorkerPool::new(1).unwrap();
        // SAFETY: no task runs.
        unsafe { pool.run(0, std::ptr::null_mut(), increment) };
    }
}
