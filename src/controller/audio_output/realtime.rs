//! The worker threads and the real-time priority of the audio threads.

use std::sync::Arc;

use sounder_engine::WorkerPool;

use crate::controller::Controller;

/// The real-time priority of the audio thread and the worker threads.
#[derive(Debug)]
pub(super) struct Realtime {
    /// The setting: ask for real-time priority.
    wanted: bool,
    /// The system thread ID of the last audio thread that got a request.
    audio_thread: i32,
    /// The result for the audio thread, `None` before the first request.
    audio: Option<bool>,
    /// The number of workers with real-time priority.
    workers: usize,
    /// The system took the priority back (CPU time limit). No new requests.
    demoted: bool,
}

impl Default for Realtime {
    fn default() -> Self {
        Self {
            wanted: true,
            audio_thread: 0,
            audio: None,
            workers: 0,
            demoted: false,
        }
    }
}

impl Controller {
    /// The number of worker threads for the tracks. 0 means the audio thread only.
    pub fn threads(&self) -> usize {
        self.output.pool.as_ref().map_or(0, |pool| pool.workers())
    }

    /// Set the number of worker threads for the tracks (0 for the audio thread
    /// only). A change starts the audio output again with the new threads.
    ///
    /// # Errors
    ///
    /// Gives a message if the system cannot start the threads. Then the
    /// tracks run on the audio thread.
    pub fn set_threads(&mut self, threads: usize) -> Result<(), String> {
        if threads == self.threads() {
            return Ok(());
        }
        let result = if threads == 0 {
            self.output.pool = None;
            Ok(())
        } else {
            // Each worker keeps to its own physical core: two workers on the two
            // threads of one core would share its units. The CPU set is a hint,
            // so a refusal is not an error.
            let start: fn(usize) -> Result<(), String> = if self.output.realtime.wanted {
                |index| {
                    let _ = sounder_io::realtime::keep_worker_apart(index);
                    sounder_io::realtime::promote_current_thread()
                }
            } else {
                |index| {
                    let _ = sounder_io::realtime::keep_worker_apart(index);
                    Ok(())
                }
            };
            match WorkerPool::with_start(threads, start) {
                Ok(pool) => {
                    self.output.realtime.workers = threads - pool.start_errors().len();
                    if let Some(error) = pool.start_errors().first() {
                        tracing::warn!(error, "No real-time priority for the worker threads");
                    }
                    self.output.pool = Some(Arc::new(pool));
                    Ok(())
                }
                Err(error) => {
                    self.output.pool = None;
                    Err(format!("Cannot start the worker threads: {error}."))
                }
            }
        };
        if self.output.running.is_some() {
            self.restart_audio();
        }
        result
    }

    /// Turn the real-time priority of the audio thread and the worker threads
    /// on or off. A change starts the workers again. The audio thread gets
    /// the new choice with the next output start.
    pub fn set_realtime(&mut self, on: bool) {
        if on == self.output.realtime.wanted {
            return;
        }
        self.output.realtime.wanted = on;
        let threads = self.threads();
        if threads > 0 {
            self.output.pool = None;
            if let Err(error) = self.set_threads(threads) {
                tracing::warn!(error, "Cannot start the worker threads again");
            }
        }
    }

    /// The real-time state: wanted, the audio thread result (`None` before
    /// the first callback) and the number of workers with real-time priority.
    pub fn realtime(&self) -> (bool, Option<bool>, usize) {
        let workers = if self.output.realtime.wanted && self.output.pool.is_some() {
            self.output.realtime.workers
        } else {
            0
        };
        (
            self.output.realtime.wanted,
            self.output.realtime.audio,
            workers,
        )
    }

    /// Give a new audio thread real-time priority once, after its first callback.
    /// Report once when the system took the priority back.
    pub(in crate::controller) fn promote_audio_thread(&mut self) {
        if !self.output.realtime.demoted && sounder_io::realtime::demoted() {
            self.output.realtime.demoted = true;
            self.output.realtime.audio = Some(false);
            self.output.realtime.workers = 0;
            tracing::warn!(
                "A real-time thread ran too long without a pause: \
                 the audio thread and the workers have normal priority now"
            );
        }
        if self.output.realtime.demoted {
            return;
        }
        if self
            .output
            .running
            .as_ref()
            .is_some_and(|a| a.output.device().has_no_clock())
        {
            // D87: a device without a clock (alsa:null) gets its pauses from
            // the stream itself. Real-time priority gives it nothing, and a
            // real-time thread without pauses meets the CPU limit of RTKit.
            return;
        }
        if cfg!(any(windows, target_os = "macos")) {
            self.ask_audio_thread();
            return;
        }
        let Some(thread) = self
            .output
            .running
            .as_ref()
            .and_then(|a| a.output.audio_thread_id())
        else {
            return;
        };
        if !self.output.realtime.wanted || thread == self.output.realtime.audio_thread {
            return;
        }
        self.output.realtime.audio_thread = thread;
        self.note_audio_priority(sounder_io::realtime::promote_thread(thread));
    }

    /// Ask the audio thread to raise its own priority, and take its answer: Windows and
    /// macOS let only the thread itself do it.
    fn ask_audio_thread(&mut self) {
        if !self.output.realtime.wanted {
            return;
        }
        let answer = (self.output.running.as_ref()).and_then(|a| a.output.ask_own_priority());
        if let Some(result) = answer {
            self.note_audio_priority(result);
        }
    }

    /// Keep the answer of the system about the priority of the audio thread.
    fn note_audio_priority(&mut self, result: Result<(), String>) {
        if let Err(error) = &result {
            tracing::warn!(error, "No real-time priority for the audio thread");
        }
        self.output.realtime.audio = Some(result.is_ok());
    }
}
