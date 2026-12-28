//! The audio thread of the measure: it calls the engine in the rhythm of a device.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rtrb::{Consumer, RingBuffer};
use sounder_engine::Engine;

/// The blocks that wait for [`Sound::take_blocks`]: more than one minute.
const CAPACITY: usize = 1 << 15;

/// The times of one audio block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Block {
    /// The time of the call of the engine as a part of the block length.
    pub(super) wall: f32,
    /// The CPU time of the audio thread in the call as a part of the block length. The time
    /// that another program takes is not in it, the time that it spins for the workers is.
    pub(super) cpu: f32,
    /// The time from the start of the block to the call as a part of the block length.
    pub(super) late: f32,
    /// Tells if the engine took a new graph at the start of the block.
    pub(super) swapped: bool,
}

/// The audio thread that runs.
pub(super) struct Sound {
    blocks: Consumer<Block>,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<Engine>,
}

/// Give the CPU time of the calling thread.
fn thread_time() -> Duration {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `time` is a valid place for the answer, and the clock exists on each Linux.
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &raw mut time) };
    Duration::new(time.tv_sec as u64, time.tv_nsec as u32)
}

impl Sound {
    /// Start the thread with `engine` at `rate` Hz and `frames` frames in each block.
    pub(super) fn start(mut engine: Engine, rate: u32, frames: u32) -> Self {
        let (mut sender, blocks) = RingBuffer::new(CAPACITY);
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let run = move || {
            let mut output = vec![0.0; frames as usize * 2];
            let length = Duration::from_secs(1) * frames / rate;
            let part = |time: Duration| time.as_secs_f32() / length.as_secs_f32();
            // A refusal is no error: the PC of a test gives no real-time priority.
            let _ = sounder_io::realtime::promote_current_thread();
            let mut due = Instant::now();
            while !stopped.load(Ordering::Relaxed) {
                due += length;
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
                let old = std::ptr::from_ref(engine.graph());
                let (start, cpu) = (Instant::now(), thread_time());
                engine.process(&mut output, 2);
                let (cpu, wall) = (thread_time() - cpu, start.elapsed());
                // A full queue drops the block: the measure takes the blocks more often.
                let _ = sender.push(Block {
                    wall: part(wall),
                    cpu: part(cpu),
                    late: part(start.saturating_duration_since(due)),
                    swapped: !std::ptr::eq(old, engine.graph()),
                });
                if start > due + length * 8 {
                    // A device drops the blocks of a long pause too.
                    due = Instant::now();
                }
            }
            engine
        };
        let thread = std::thread::Builder::new().name("audio".to_owned());
        let thread = thread.spawn(run).expect("the audio thread starts");
        Self {
            blocks,
            stop,
            thread,
        }
    }

    /// Take the blocks since the last call.
    pub(super) fn take_blocks(&mut self) -> Vec<Block> {
        std::iter::from_fn(|| self.blocks.pop().ok()).collect()
    }

    /// Stop the thread and give the engine back.
    pub(super) fn stop(self) -> Engine {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.join().expect("the audio thread ends")
    }
}
