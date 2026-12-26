//! The exchange of the impulse of a running reverb without a click.
//!
//! The spectra of the input stay, so a new impulse has its full tail at once.
//! The head fades to it over one part, then the tail over one of its own parts.

use std::sync::Arc;

use super::kernel::{Kernel, Partition};

/// The place in an exchange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    /// One impulse plays.
    Idle,
    /// The head fades to the next impulse.
    HeadFade,
    /// The head has the next impulse. The tail waits for the start of its block.
    TailWait,
    /// The tail fades to the next impulse.
    TailFade,
}

/// The impulses of a reverb. The audio thread moves them and drops none: old
/// ones wait in `spent` until a graph swap takes them away.
pub(super) struct Exchange {
    playing: Arc<Kernel>,
    /// The impulse of the exchange that runs.
    next: Option<Arc<Kernel>>,
    /// The newest impulse. It waits for the end of the exchange that runs.
    waiting: Option<Arc<Kernel>>,
    /// The impulses that ended. Between two graph swaps at most two end.
    spent: [Option<Arc<Kernel>>; 2],
    pub(super) stage: Stage,
}

impl Exchange {
    pub(super) fn new(kernel: Arc<Kernel>) -> Self {
        Self {
            playing: kernel,
            next: None,
            waiting: None,
            spent: [None, None],
            stage: Stage::Idle,
        }
    }

    /// The newest impulse, also if it does not sound yet.
    pub(super) fn newest(&self) -> &Kernel {
        let next = self.waiting.as_ref().or(self.next.as_ref());
        next.unwrap_or(&self.playing)
    }

    /// Take the impulse of `fresh`. `fresh` gets the ones that ended.
    pub(super) fn take_from(&mut self, fresh: &mut Self) {
        std::mem::swap(&mut self.spent, &mut fresh.spent);
        fresh.waiting = self.waiting.replace(Arc::clone(&fresh.playing));
    }

    /// Start an exchange if an impulse waits. Give `true` if it starts.
    pub(super) fn start(&mut self) -> bool {
        if self.stage != Stage::Idle || self.waiting.is_none() {
            return false;
        }
        self.next = self.waiting.take();
        self.stage = Stage::HeadFade;
        true
    }

    /// End the exchange: the next impulse plays alone.
    pub(super) fn finish(&mut self) {
        self.stage = Stage::Idle;
        if let Some(next) = self.next.take() {
            let old = std::mem::replace(&mut self.playing, next);
            let free = self.spent.iter_mut().find(|slot| slot.is_none());
            debug_assert!(free.is_some(), "no room for an old impulse");
            if let Some(free) = free {
                *free = Some(old);
            }
        }
    }

    /// Go to the newest impulse without a fade.
    pub(super) fn settle(&mut self) {
        self.finish();
        if self.start() {
            self.finish();
        }
    }

    /// The impulses that the head plays now: one, or two during its fade.
    pub(super) fn heads(&self) -> [Option<&Partition>; 2] {
        let [playing, next] = [Some(&self.playing), self.next.as_ref()].map(|k| Some(&k?.head));
        match self.stage {
            Stage::Idle => [playing, None],
            Stage::HeadFade => [playing, next],
            Stage::TailWait | Stage::TailFade => [next, None],
        }
    }

    /// The impulses that the tail plays now: one, or two during its fade. A
    /// short impulse has no tail.
    pub(super) fn tails(&self) -> [Option<&Partition>; 2] {
        let next = self.next.as_ref().and_then(|kernel| kernel.tail.as_ref());
        let next = next.filter(|_| self.stage == Stage::TailFade);
        [self.playing.tail.as_ref(), next]
    }

    /// Tell if an impulse of this moment or of the exchange has a tail.
    pub(super) fn has_tail(&self) -> bool {
        let kernels = [Some(&self.playing), self.next.as_ref()];
        kernels.into_iter().flatten().any(|k| k.tail.is_some())
    }
}
