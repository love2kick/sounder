//! The tools of the companion mode.

use schemars::JsonSchema;
use serde::Deserialize;

/// The input of `task_next`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskNextArgs {
    /// Wait at most this many seconds for a task of the person (0 to 50,
    /// default 20). Without a task the answer has `"task": null`: call again.
    pub wait_seconds: Option<f64>,
}

/// A task of the person.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskArgs {
    /// The task number from `task_next`.
    pub task: u32,
}

/// The input of `context_read`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContextArgs {
    /// The task number. Leave it out for the task that you work on now.
    pub task: Option<u32>,
}

/// The input of `task_progress`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskProgressArgs {
    /// The task number.
    pub task: u32,
    /// One short line for the person, for example "Rendered the mix: -12.4 LUFS".
    pub text: String,
}

/// The input of `task_done`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TaskDoneArgs {
    /// The task number.
    pub task: u32,
    /// What you did or found, for the person: a few short sentences.
    pub report: String,
    /// Numbers before and after, for example `{"loudness_lufs": [-12.4, -14.0]}`.
    pub numbers: Option<serde_json::Map<String, serde_json::Value>>,
    /// Pictures from `render` or `analyze_file` (file names in the agent
    /// folder, for example `Pictures/picture-1-0-spectrogram.png`).
    pub pictures: Option<Vec<String>>,
}
