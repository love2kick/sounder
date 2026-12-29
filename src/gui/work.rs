//! Work of a view on a worker thread: the window never waits for the disk.

use std::sync::mpsc::{self, Receiver, TryRecvError};

use eframe::egui;

/// The result of a worker thread, or the way to it.
#[derive(Debug)]
pub enum Work<T> {
    /// The thread works. Its result comes here.
    Runs(Receiver<T>),
    /// The result.
    Done(T),
}

impl<T: Send + 'static> Work<T> {
    /// Start `work` on a thread. The window draws again at its end.
    pub fn start(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> Self {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // The window can be closed.
            let _ = sender.send(work());
            ctx.request_repaint();
        });
        Self::Runs(receiver)
    }

    /// Take the result when it is there. Tells if the work stopped without a result.
    pub fn poll(&mut self) -> bool {
        let Self::Runs(receiver) = self else {
            return false;
        };
        match receiver.try_recv() {
            Ok(result) => {
                *self = Self::Done(result);
                false
            }
            Err(error) => error == TryRecvError::Disconnected,
        }
    }

    /// The result, or `None` while the thread works.
    pub fn result(&self) -> Option<&T> {
        match self {
            Self::Runs(_) => None,
            Self::Done(result) => Some(result),
        }
    }
}
