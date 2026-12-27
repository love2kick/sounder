//! The load of the audio thread and of the workers, and the choice of the worker pool.

use std::time::Instant;

use super::{Engine, NANOS_PER_SECOND};
use crate::workers::WorkerPool;

impl Engine {
    /// Turn the worker pool on or off from the load of the last block (the
    /// time of the audio thread and the workers as a part of the block). The
    /// pool turns on over [`POOL_ON_LOAD`](super::POOL_ON_LOAD) and off under [`POOL_OFF_LOAD`](super::POOL_OFF_LOAD).
    pub(super) fn choose_pool(&mut self, load: f32) {
        let (on, off) = self.pool_marks;
        if self.pool_on && load < off {
            self.pool_on = false;
        } else if !self.pool_on && load > on {
            self.pool_on = true;
        }
    }

    /// Give the load of a block that started at `started`: the time of this thread and the time
    /// of the workers as parts of the block. The load chooses the pool for the next block.
    pub(super) fn measure_load(&mut self, started: Instant, block_frames: usize) -> (f32, f32) {
        let block_nanos = block_frames as f64 * NANOS_PER_SECOND / self.sample_rate;
        let load = if block_nanos > 0.0 {
            (started.elapsed().as_nanos() as f64 / block_nanos) as f32
        } else {
            0.0
        };
        let pool = self.pool.as_deref().filter(|_| self.pool_on);
        if let Some(pool) = pool {
            // No job comes before the next block: the idle workers park now
            // instead of spinning, so they cost no CPU between the blocks.
            pool.rest();
        }
        let worker_load = match pool {
            Some(pool) if pool.workers() > 0 && block_nanos > 0.0 => {
                (pool.take_busy_nanos() as f64 / (block_nanos * pool.workers() as f64)) as f32
            }
            _ => 0.0,
        };
        if self.pool.is_some() && block_nanos > 0.0 {
            // The work of all threads as a part of the block decides the next
            // block. The wait of this thread for the workers is not work.
            let waited = pool.map_or(0, WorkerPool::take_wait_nanos) as f64 / block_nanos;
            let workers = pool.map_or(0, WorkerPool::workers) as f32;
            self.choose_pool(load - waited as f32 + worker_load * workers);
        }
        (load, worker_load)
    }
}
