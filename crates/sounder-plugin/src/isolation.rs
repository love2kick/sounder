//! Plugins in a separate process.
//!
//! An isolated plugin runs in a child process: `sounder --plugin-host <FILE>`.
//! A crash or a hang of the plugin then stops only the child, and Sounder
//! keeps playing.
//!
//! - **Audio:** the file `<FILE>` is shared memory (`Block`) with a ring of
//!   [`SLOTS`] slots. Each slot has the input, the output and the events of one
//!   plugin block of `BLOCK_FRAMES` frames. At the end of block N the audio
//!   thread writes block N into a slot and sets its state to "request", and it
//!   reads the result of block N - lag. The audio thread of the child processes
//!   the slots in order and sets each to "done". Thus the audio thread never
//!   waits. The lag ([`lag_blocks`]) covers one audio callback, because the
//!   engine processes all plugin blocks of a callback at once: the plugin gets
//!   `lag` blocks more of latency. A result that is not done in time is a
//!   dropout: an effect gives its dry input, an instrument gives silence.
//! - **Control:** the main thread sends `Request`s as RON lines to the
//!   standard input of the child and reads `Reply`s from its standard output:
//!   start, state, presets and the window. The plugin process makes the
//!   window of the plugin itself. Sounder does not wait for it.
//! - **Crash detection:** the UI thread sees when the child stops, or when it
//!   does not finish a block or answer a request for some time (then it stops
//!   the child). The
//!   last state of the plugin stays, and a restart starts a new child with it.
//!
//! The parts: `remote` and `inbox` are the UI thread of Sounder, `processor` its audio thread,
//! `child` the plugin process, `protocol` the lines between them and `shared_block` the shared
//! memory. The only `unsafe` code maps the shared memory and reads it as a `Block`.

mod child;
mod inbox;
mod processor;
mod protocol;
mod remote;
mod shared_block;

use crate::processor::BLOCK_FRAMES;

pub use child::run_child;
pub use processor::RemoteProcessor;
pub(crate) use protocol::{Reply, Request, StartPlugin, WindowMessage};
pub use remote::HostProgram;
pub(crate) use remote::Remote;
pub use shared_block::SLOTS;

/// The command line flag of the plugin process: `sounder --plugin-host <FILE>`.
pub const PLUGIN_HOST_FLAG: &str = "--plugin-host";

/// Give the lag in plugin blocks for audio callbacks of `frames` frames: one
/// callback and one block more, at least 2 and at most `SLOTS - 1`.
pub fn lag_blocks(frames: u32) -> u32 {
    (frames.div_ceil(BLOCK_FRAMES as u32) + 1).clamp(2, SLOTS as u32 - 1)
}

#[cfg(test)]
mod tests;
