//! The device chains and the channels of the return tracks for a block.
//!
//! A return track has no send to another return track, so in an export all of
//! them run at the same time after the tracks. The sums stay on the calling
//! thread, in the order of the tracks and of the return tracks.
//!
//! In the live engine they run one after the other on the audio thread: with heavy
//! return tracks, a second job in each block made the slow blocks slower there
//! (phase 189, numbers in `docs/architecture.md`).

use super::process::run_or_sleep;
use super::{RenderGraph, ReturnNode};
use crate::workers::WorkerPool;

/// What each return track must know of the block.
struct ReturnContext {
    frames: usize,
    /// Tells if the transport stops in the whole block.
    stopped: bool,
    /// Tells if the channel runs here too: no automation moves it in the block.
    channel: bool,
}

impl ReturnNode {
    /// Process the block through the device chain, and through the channel if
    /// `context` tells so.
    fn process_block(&mut self, context: &ReturnContext) {
        let may_sleep = context.stopped && !self.is_modulated();
        let block = &mut self.block[..context.frames];
        self.quiet_frames = run_or_sleep(&mut self.devices, block, may_sleep, self.quiet_frames);
        if !context.channel {
            return;
        }
        if self.compensation.frames() == 0 && !self.strip.is_moving() {
            self.strip.process_settled(block);
        } else {
            for frame in block {
                let (left, right) = self.compensation.process(frame.0, frame.1);
                *frame = self.strip.process(left, right).1;
            }
        }
    }
}

impl RenderGraph {
    /// Process the blocks of all return tracks, on the threads of `pool` if it
    /// is the one of an offline render. With `channel`, the channels run too.
    pub(super) fn process_returns(
        &mut self,
        pool: Option<&WorkerPool>,
        frames: usize,
        stopped: bool,
        channel: bool,
    ) {
        let context = ReturnContext {
            frames,
            stopped,
            channel,
        };
        let pool = pool.filter(|pool| pool.is_offline());
        self.return_level
            .process(pool, &mut self.returns, &context, ReturnNode::process_block);
    }
}

#[cfg(test)]
mod tests;
