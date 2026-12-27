//! Nodes of the render graph that do not need each other in a step of a block:
//! the tracks of one play level, and the return tracks.
//!
//! The worker pool processes them at the same time. Each node writes only its own
//! buffers, so the result does not depend on the number of threads.

use crate::workers::WorkerPool;

/// The indices of the nodes of one step.
pub(crate) struct Level {
    /// The indices of the nodes that a worker thread can process.
    parallel: Box<[usize]>,
    /// The indices of the nodes that run on the audio thread.
    serial: Box<[usize]>,
}

/// A job of the worker pool: call `run` for the nodes at `indices`.
struct Job<N, C> {
    nodes: *mut N,
    indices: *const usize,
    context: *const C,
    run: fn(&mut N, &C),
}

/// Process one node of a [`Job`].
///
/// # Safety
///
/// `data` must point to a live `Job<N, C>`. Its pointers must be valid, the
/// index list must have no duplicates, and no other code may use the nodes
/// at these indices during the job.
unsafe fn run_job<N, C>(data: *mut (), task: usize) {
    // SAFETY: the caller guarantees that `data` is a live `Job<N, C>`.
    let job = unsafe { &*data.cast::<Job<N, C>>() };
    // SAFETY: `task` is below the length of the index list (the pool runs
    // tasks `0..count`), and each index is in the node list.
    let node = unsafe { &mut *job.nodes.add(*job.indices.add(task)) };
    // SAFETY: the context lives until the job ends, and nothing changes it.
    (job.run)(node, unsafe { &*job.context });
}

impl Level {
    /// Make a level of the nodes at `indices`, which must rise.
    /// `audio_thread_only` tells if a node must run on the audio thread.
    /// Call this in the UI thread: it allocates.
    ///
    /// # Panics
    ///
    /// Panics if the indices do not rise.
    pub(crate) fn new(
        indices: impl Iterator<Item = usize>,
        audio_thread_only: impl Fn(usize) -> bool,
    ) -> Self {
        let (serial, parallel): (Vec<usize>, Vec<usize>) =
            indices.partition(|&index| audio_thread_only(index));
        // `Level::process` gives each node to one thread only because of this.
        assert!(parallel.is_sorted_by(|a, b| a < b), "the indices rise");
        Self {
            parallel: parallel.into_boxed_slice(),
            serial: serial.into_boxed_slice(),
        }
    }

    /// Give the indices of all nodes: first the ones for the audio thread.
    pub(crate) fn indices(&self) -> impl Iterator<Item = usize> {
        self.serial.iter().chain(self.parallel.iter()).copied()
    }

    /// Call `run` for each node of the level, on the threads of `pool` or
    /// without a pool on this thread. Real-time safe: no allocation, no lock.
    pub(crate) fn process<N: Send, C: Sync>(
        &self,
        pool: Option<&WorkerPool>,
        nodes: &mut [N],
        context: &C,
        run: fn(&mut N, &C),
    ) {
        let Some(pool) = pool.filter(|_| self.parallel.len() > 1) else {
            for index in self.indices() {
                run(&mut nodes[index], context);
            }
            return;
        };
        for &index in &self.serial {
            run(&mut nodes[index], context);
        }
        // The list is in rising order (see `Level::new`): the last index is the largest one.
        assert!(self.parallel.last().is_some_and(|&last| last < nodes.len()));
        let job = Job {
            nodes: nodes.as_mut_ptr(),
            indices: self.parallel.as_ptr(),
            context,
            run,
        };
        // SAFETY: `parallel` has different indices of nodes in `nodes`, the job
        // and the context live until `run` returns, and this thread does not
        // use the nodes during the job. The nodes are `Send` and the context is `Sync`.
        unsafe {
            pool.run(
                self.parallel.len(),
                (&raw const job).cast_mut().cast(),
                run_job::<N, C>,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_node_runs_once_with_and_without_a_pool() {
        let pool = WorkerPool::new(3).unwrap();
        // Node 4 is of another level. Nodes 2 and 5 are for this thread.
        let level = Level::new((0..9).filter(|&n| n != 4), |n| n == 2 || n == 5);
        assert_eq!(*level.parallel, [0, 1, 3, 6, 7, 8]);
        for pool in [None, Some(&pool)] {
            let mut nodes: Vec<_> = (0..9).map(|n| (n, None)).collect();
            level.process(pool, &mut nodes, &10, |node, context| {
                assert_eq!(node.1, None);
                node.1 = Some((node.0 * context, std::thread::current().id()));
            });
            for (n, value) in nodes {
                assert_eq!(value.map(|v| v.0), (n != 4).then_some(n * 10));
                if n == 2 || n == 5 {
                    assert_eq!(value.unwrap().1, std::thread::current().id());
                }
            }
        }
    }
}
