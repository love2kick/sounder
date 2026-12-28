//! The tools of the companion mode.

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

use crate::mcp::args::NoArgs;
use crate::mcp::tools::table::{Body, Effect, NO_PATHS, SUMMARY_ONLY, Tool, Transport};

/// Give the tools of this module.
pub(super) fn tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "task_next",
            about: "Companion mode: take the next task that the person asks in the Sounder window (\"Ask the agent\"). Waits up to `wait_seconds` for a task. A task has a text, a level (read_only, suggest or apply), a scope (the tracks you can change) and the context. Work on it with the other tools, give progress with `task_progress` and end it with `task_done`. Call task_next again for the next task.",
            answer: "`task`, `text`, `level`, `scope`, `template` (`task` is null without a task)",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Companion,
            body: Body::task_next(),
        },
        Tool {
            name: "context_read",
            about: "Companion mode: give the context of a task: the thing the person asked about (a track, a clip, a device, a time range, a file or the master), the scope, the tracks of the scope, and the tempo, the key and the master loudness at the ask and now.",
            answer: "`tracks` (the tracks of the scope), `now` (the live values)",
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Companion,
            body: Body::now(|agent, c, args: ContextArgs| agent.companion.context(c, args.task)),
        },
        Tool {
            name: "task_progress",
            about: "Companion mode: show one progress line of a task to the person in the agent panel.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Companion,
            body: Body::now(|agent, _, args: TaskProgressArgs| {
                agent.companion.progress(args.task, &args.text)
            }),
        },
        Tool {
            name: "task_done",
            about: "Companion mode: end a task with a report for the person (text, numbers before and after, pictures of the agent folder). An apply task becomes one undo step. A suggest task leaves a proposal that the person keeps or throws away.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: &["pictures[]"],
            effect: Effect::Companion,
            body: Body::now(|agent, c, args: TaskDoneArgs| {
                agent.companion.done(
                    c,
                    args.task,
                    &args.report,
                    args.numbers.unwrap_or_default(),
                    &args.pictures.unwrap_or_default(),
                )
            }),
        },
        Tool {
            name: "proposal_begin",
            about: "Companion mode: open a proposal for a suggest task before the first edit. The first edit opens it too. All edits of the task are then one undo step that the person can listen to as A (original) and B (proposal).",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Companion,
            body: Body::now(|agent, c, args: TaskArgs| {
                agent.companion.proposal_begin(c, args.task)
            }),
        },
        Tool {
            name: "proposal_commit",
            about: "Companion mode: a suggest task cannot commit its proposal: the person keeps or throws it away. Gives the reason.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Companion,
            body: Body::now(|agent, _, args: TaskArgs| agent.companion.proposal_commit(args.task)),
        },
        Tool {
            name: "proposal_drop",
            about: "Companion mode: throw away your own proposal of a running suggest task: the project is as before it. Use it to start again.",
            answer: SUMMARY_ONLY,
            transport: Transport::Never,
            paths: NO_PATHS,
            effect: Effect::Companion,
            body: Body::now(|agent, c, args: TaskArgs| agent.companion.proposal_drop(c, args.task)),
        },
    ]
}

/// Give the tools that work but are not in the list for agents.
pub(super) fn unlisted() -> Vec<Tool> {
    vec![Tool {
        name: "task_list",
        about: "Companion mode: give all tasks.",
        answer: "`tasks`",
        transport: Transport::Never,
        paths: NO_PATHS,
        effect: Effect::Companion,
        body: Body::now_with_any_input::<NoArgs>(|agent, _| {
            let tasks = agent.companion.list();
            let count = tasks.as_array().map_or(0, Vec::len);
            Ok(json!({ "summary": format!("{count} tasks."), "tasks": tasks }))
        }),
    }]
}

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
