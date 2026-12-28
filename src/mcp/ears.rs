//! The worker tools of the hearing aids: `render` with stems, numbers over
//! time and pictures, `analyze_file`, `render_diff` and `arrangement_map`.
//!
//! Each function runs on the controller thread only to read the project and
//! to make copies: it gives a [`Task`] for a worker thread with a low
//! priority. The project of the person never changes: stems, A/B states and
//! bypassed devices are offline copies. [`finish`] writes the pictures into
//! the agent folder and makes the answer.

pub(super) mod cache;
pub(super) mod diff;
pub(super) mod files;
pub(super) mod map;
pub(super) mod render;
pub(super) mod request;
pub(super) mod stems;

pub use cache::clear_cache;
pub(super) use cache::{cache_folder, cached_export, render_cached, run_exports};
pub use diff::render_diff;
pub(super) use diff::{NO_DIFFERENCE, diff_answer};
pub use files::{agent_folder, finish, picture_folder};
pub(super) use files::{folder, next_call};
pub use map::arrangement_map;
pub use render::{analyze, render};
pub(super) use request::{clock_at, range_of, rate_of, request, size_of, tail_of};
pub(super) use stems::{stem_exports, stem_groups};

use serde_json::Value;

use crate::project_io::ExportSummary;

/// The pictures of an answer: a short name and the PNG file data.
pub type Pictures = Vec<(String, Vec<u8>)>;

/// A tool that runs on a worker thread and gives JSON and pictures.
pub type Task = Box<dyn FnOnce() -> Result<(Value, Pictures), String> + Send>;

/// An export that runs on a worker thread.
pub(super) type Export = Box<dyn FnOnce() -> Result<ExportSummary, String> + Send>;

#[cfg(test)]
mod tests;
