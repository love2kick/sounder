//! The form of a tool: its name and texts, what it does to the transport, the paths and the
//! project, its input type and the code that runs it.
//!
//! Each field of [`Tool`] needs a value, so a new tool does not compile without an answer to
//! "does it take the transport" and "which arguments are paths".

use std::sync::Arc;

use rmcp::handler::server::common::schema_for_type;
use rmcp::model::JsonObject;
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::controller::Controller;
use crate::mcp::agent::Agent;
use crate::mcp::args::input;
use crate::mcp::ears;
use crate::project_io::ExportProgress;

/// The answer text of a tool that gives no fields.
pub(super) const SUMMARY_ONLY: &str = "a `summary` text only (`result` is empty)";

/// The paths of a tool without a path in its input.
pub(super) const NO_PATHS: &[&str] = &[];

/// One tool of the server.
pub(in crate::mcp) struct Tool {
    /// The name.
    pub name: &'static str,
    /// The description for the agent: what the tool does.
    pub about: &'static str,
    /// The main fields of `result` in the answer, or [`SUMMARY_ONLY`].
    pub answer: &'static str,
    /// Tells when a call takes the transport.
    pub transport: Transport,
    /// The arguments that name a file or a folder, or [`NO_PATHS`]. `[]` is each item of a
    /// list. Such an argument has the type [`AgentPath`](crate::mcp::paths::AgentPath), or
    /// the tool checks it with [`Files`](crate::mcp::agent::Files).
    #[cfg_attr(not(test), expect(dead_code, reason = "the tests check each path"))]
    pub paths: &'static [&'static str],
    /// What a call can change.
    pub effect: Effect,
    /// The input type and the code.
    pub body: Body,
}

/// Tells when a tool starts, stops or moves the transport. An agent cannot do this while the
/// person plays or records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::mcp) enum Transport {
    /// No call does it.
    Never,
    /// Each call does it.
    Always,
    /// A call with one of these arguments does it.
    With(&'static [&'static str]),
    /// The console command of the call tells it (`ConsoleCommand::access`).
    Line,
}

impl Transport {
    /// Tell if a call with `args` takes the transport. For [`Transport::Line`] the console
    /// tool makes the check.
    pub(in crate::mcp) fn takes(self, args: &Map<String, Value>) -> bool {
        match self {
            Self::Never | Self::Line => false,
            Self::Always => true,
            Self::With(fields) => fields
                .iter()
                .any(|field| args.get(*field).is_some_and(|v| !v.is_null())),
        }
    }
}

/// What a tool can change: the companion mode and the try of a sound use it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::mcp) enum Effect {
    /// A tool of the companion mode: always allowed, also after a stop of the person.
    Companion,
    /// The window runs the call and shows something.
    Window,
    /// The window runs the call as if the mouse or the keys did it: it can change all that the
    /// person can change, and nothing checks the level or the scope after it.
    WindowInput,
    /// Reads the project and makes no undo step: no check of the level or the scope.
    Reads,
    /// Like [`Effect::Reads`], but it changes a list next to the song (the candidates, the
    /// text notes): a sound that the person tries goes on.
    Beside,
    /// Renders or reads the song as it plays now: not while the person listens to the
    /// original side of a proposal.
    Listens,
    /// Can change the project.
    Edits,
    /// Changes a synth: a proposal lists the changes.
    EditsSynth,
}

impl Effect {
    /// Tell if the tool never edits the music.
    pub(in crate::mcp) fn only_reads(self) -> bool {
        matches!(self, Self::Reads | Self::Beside)
    }
}

/// The code of a tool that answers at once.
type NowFn =
    dyn Fn(&mut Agent, &mut Controller, Map<String, Value>) -> Result<Value, String> + Send + Sync;

/// The code of a tool that prepares a task for a worker thread.
type WorkerFn = dyn Fn(
        &mut Agent,
        &mut Controller,
        Map<String, Value>,
        Arc<ExportProgress>,
    ) -> Result<ears::Task, String>
    + Send
    + Sync;

/// How a tool runs.
pub(in crate::mcp) enum Run {
    /// It answers at once.
    Now(Box<NowFn>),
    /// It checks its input at once, and a worker thread renders or analyzes.
    Worker(Box<WorkerFn>),
    /// The console line of the call: an `export` runs on a worker thread, all others at once.
    Console,
    /// The answer comes when the person asks a task.
    TaskNext,
    /// Only the window can answer.
    Window,
}

/// The input type of a tool and the code that takes this type.
pub(in crate::mcp) struct Body {
    /// Gives the JSON schema of the input type.
    pub schema: fn() -> Arc<JsonObject>,
    /// The code.
    pub run: Run,
}

impl Body {
    fn new<T: JsonSchema + 'static>(run: Run) -> Self {
        Self {
            schema: schema_for_type::<T>,
            run,
        }
    }

    /// A tool that answers at once.
    pub(super) fn now<T: DeserializeOwned + JsonSchema + 'static>(
        run: impl Fn(&mut Agent, &mut Controller, T) -> Result<Value, String> + Send + Sync + 'static,
    ) -> Self {
        Self::new::<T>(Run::Now(Box::new(move |agent, c, args| {
            run(agent, c, input(args)?)
        })))
    }

    /// A tool that answers at once and does not look at its input.
    pub(super) fn now_with_any_input<T: JsonSchema + 'static>(
        run: impl Fn(&mut Agent, &mut Controller) -> Result<Value, String> + Send + Sync + 'static,
    ) -> Self {
        Self::new::<T>(Run::Now(Box::new(move |agent, c, _| run(agent, c))))
    }

    /// A tool that renders or analyzes on a worker thread.
    pub(super) fn worker<T: DeserializeOwned + JsonSchema + 'static>(
        run: impl Fn(&mut Agent, &mut Controller, T, Arc<ExportProgress>) -> Result<ears::Task, String>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Self::new::<T>(Run::Worker(Box::new(move |agent, c, args, progress| {
            run(agent, c, input(args)?, progress)
        })))
    }

    /// The tool `console`.
    pub(super) fn console() -> Self {
        Self::new::<super::console::ConsoleArgs>(Run::Console)
    }

    /// The tool `task_next`.
    pub(super) fn task_next() -> Self {
        Self::new::<super::tasks::TaskNextArgs>(Run::TaskNext)
    }

    /// A tool that only the window can answer.
    pub(super) fn window<T: JsonSchema + 'static>() -> Self {
        Self::new::<T>(Run::Window)
    }
}
