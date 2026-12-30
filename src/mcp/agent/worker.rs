//! The worker threads of the renders and the analyses.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use tokio::sync::oneshot;

use crate::mcp::{Answer, ears};

/// The renders of the agent that run now.
#[derive(Default)]
pub(super) struct Renders(Arc<AtomicUsize>);

impl Renders {
    /// The number of renders that run now.
    pub(super) fn running(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }

    /// Run `task` of the tool `tool` on a worker thread and send its answer. Its pictures go
    /// into the folder `pictures`. The answer has the `messages` of the start of the call.
    pub(super) fn start(
        &self,
        tool: String,
        task: ears::Task,
        pictures: PathBuf,
        messages: Vec<String>,
        reply: oneshot::Sender<Answer>,
    ) {
        let running = Arc::clone(&self.0);
        running.fetch_add(1, Ordering::Relaxed);
        thread::spawn(move || {
            // An agent render must not slow the playback of the person.
            lower_this_thread();
            let answer = ears::finish(task(), &pictures).in_envelope(&tool, &messages);
            running.fetch_sub(1, Ordering::Relaxed);
            // The agent is gone if the receiver is gone: no answer is needed.
            let _ = reply.send(answer);
        });
    }
}

/// Give the thread that runs now a lower priority than the window and the
/// audio (a nice value of 10 on Linux). Other systems keep the priority.
pub(super) fn lower_this_thread() {
    #[cfg(target_os = "linux")]
    // SAFETY: `setpriority` with the ID of the calling thread changes only
    // the nice value of this thread. A failure leaves the priority as it is.
    unsafe {
        let _ = libc::setpriority(libc::PRIO_PROCESS, libc::gettid() as libc::id_t, 10);
    }
}
