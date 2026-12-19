//! The MCP server: AI agents use Sounder through the Model Context Protocol.
//!
//! Two modes:
//!
//! - `sounder --mcp`: no window. The server reads and writes MCP messages on
//!   the standard input and output ([`stdio`]).
//! - In the window: Settings → Agents → "Allow MCP connections" starts a
//!   Streamable HTTP server on `127.0.0.1` with a bearer token ([`server::HttpServer`]).
//!
//! The server runs on its own thread with a Tokio runtime. It never touches
//! the project: it sends each tool call as a [`Call`] through a channel to
//! the thread that owns the [`crate::controller::Controller`] (the window or
//! the loop of [`stdio`]). That thread runs [`agent::Agent::handle`], which
//! makes the same controller calls as the window and the console. A tool
//! call is one undo step with the name "Agent: <tool>".
//!
//! See the section "Use Sounder with an AI agent" in `docs/user-guide.md`.

pub mod agent;
pub mod analysis;
pub mod checks;
pub mod companion;
#[cfg(test)]
mod describe;
pub mod ears;
pub mod hearing;
pub mod music;
pub mod paths;
pub mod pictures;
pub mod server;
pub mod stdio;
pub mod tools;

use std::sync::Arc;

use serde_json::{Map, Value};
use tokio::sync::oneshot;

use crate::project_io::ExportProgress;

/// One tool call from an agent.
#[derive(Debug)]
pub struct Call {
    /// The tool name.
    pub tool: String,
    /// The tool input.
    pub args: Map<String, Value>,
    /// The name of the agent program from the MCP handshake, or `None`.
    pub client: Option<String>,
    /// The channel for the answer. A dropped sender gives the agent an error.
    pub reply: oneshot::Sender<Answer>,
    /// The progress of a long call (`render`). The server reads it for the
    /// progress messages and cancels it when the agent cancels the call.
    pub progress: Arc<ExportProgress>,
}

/// The answer of a tool call.
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// A JSON result, with the messages of Sounder during the call.
    Json(Value),
    /// A PNG picture.
    Image(Vec<u8>),
    /// A JSON result with PNG pictures after it.
    Pictures(Value, Vec<Vec<u8>>),
    /// An error text for the agent.
    Error(String),
}

impl Answer {
    /// Give the answer of a result.
    pub fn of(result: Result<Value, String>) -> Self {
        result.map_or_else(Self::Error, Self::Json)
    }
}

/// The help text for agents, also a resource of the server.
pub const INSTRUCTIONS: &str = "\
Sounder is a DAW (a music program like Ableton Live). Call `project_info` first.
Make MIDI tracks with `track_add`, clips with `clip_create` and notes with `notes_write`
(times in beats, 1 beat is a quarter note). Change or make notes with `notes_transform` and
`notes_generate` (they use the scale of `scale_set`). Find instruments, effects and presets with
`browser_search` and add them with `device_add`. Change sounds with `params_read` and
`param_set`. You cannot hear: use `render`, which writes a WAV file and gives an analysis
(peak, loudness, frequency bands, transients, tempo, pitch). A long render sends progress
messages and stops when you cancel the call. Use `console` for the other
functions (the resource sounder://console-help lists them). Each tool call is one undo step.";
