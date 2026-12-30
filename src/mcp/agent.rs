//! The tools on the thread that owns the controller.
//!
//! [`Agent::handle`] runs one tool call: it finds the tool in the table of
//! [`tools`], makes the checks of its entry, runs it and sends the answer. The
//! changes of one call become one undo step with the name "Agent: <tool>".
//! A render runs in a worker thread and answers later.

mod console;
mod files;
mod log;
mod worker;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use serde_json::{Map, Value};
use sounder_model::HistoryMark;

use super::args::input;
use super::companion::Companion;
use super::paths::Roots;
use super::tools::tasks::TaskNextArgs;
use super::tools::{self, Effect, Run, Tool};
use super::{Answer, Call, ears};
use crate::controller::{Controller, Notice};
use crate::project_io::ExportProgress;
pub(super) use files::Files;
pub use log::LogLine;
use log::{CallLog, messages};
use worker::Renders;

/// The answer when an agent wants the transport while the person plays.
pub const PERSON_PLAYS: &str = "The person plays or records now: an agent does not take the \
    transport then. Wait for the stop, or ask the person.";

/// The message to an agent while the user pauses it.
pub const PAUSED: &str = "The user paused the agent in Sounder. Do not call more tools. \
Wait until the user tells you to go on.";

/// The time in seconds that `task_next` waits without a correct input.
const TASK_WAIT_SECONDS: f64 = 20.0;

/// What [`Agent::handle`] did with a call.
#[derive(Debug, Default)]
pub struct Handled {
    /// The messages of Sounder during the call. The window shows them too.
    pub notices: Vec<Notice>,
    /// A call that only the window can answer ([`Run::Window`]), or `None`.
    pub window_call: Option<Call>,
}

/// The state of the tools on the controller thread.
pub struct Agent {
    /// The files that the agent can use.
    pub(super) files: Files,
    /// The tasks of the person for the agent (companion mode).
    pub(super) companion: Companion,
    calls: CallLog,
    renders: Renders,
    /// Tells if the user blocks new tool calls.
    paused: bool,
    /// Tells if a person can play in the window: then the agent does not
    /// take the transport while the person plays.
    person: bool,
}

/// A call that passed its checks.
enum Started {
    /// The tool is done.
    Answer(Value),
    /// A worker thread makes the answer.
    Task(ears::Task),
}

impl Agent {
    /// Make the agent state. `roots` gives the allowed folders.
    pub fn new(roots: Roots) -> Self {
        Self {
            files: Files::new(roots),
            companion: Companion::default(),
            calls: CallLog::default(),
            renders: Renders::default(),
            paused: false,
            person: true,
        }
    }

    /// The tasks of the person for the agent.
    pub fn companion(&self) -> &Companion {
        &self.companion
    }

    /// The tasks of the person for the agent, to change.
    pub fn companion_mut(&mut self) -> &mut Companion {
        &mut self.companion
    }

    /// Answer the `task_next` calls that wait. Call it often (each frame).
    pub fn tick(&mut self, controller: &Controller) {
        self.companion.tick(controller);
    }

    /// Tell the agent that no person works in a window (`--mcp`): the agent
    /// can take the transport at any time.
    pub fn without_person(mut self) -> Self {
        self.person = false;
        self
    }

    /// The number of agent renders that run now.
    pub fn renders_running(&self) -> usize {
        self.renders.running()
    }

    /// Set the folders that the user allows.
    pub fn set_allowed(&mut self, allowed: Vec<PathBuf>) {
        self.files.set_allowed(allowed);
    }

    /// The last tool calls, the oldest first.
    pub fn log(&self) -> impl Iterator<Item = &LogLine> {
        self.calls.lines()
    }

    /// The number of tool calls since the start.
    pub fn calls(&self) -> usize {
        self.calls.count()
    }

    /// The name of the agent program from the MCP handshake, or `None`.
    pub fn client(&self) -> Option<&str> {
        self.calls.client()
    }

    /// Tell if the user blocks new tool calls.
    pub fn paused(&self) -> bool {
        self.paused
    }

    /// Block new tool calls (`true`) or allow them again. A blocked call gets
    /// the answer [`PAUSED`].
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// The time of the last tool call, or `None`.
    pub fn last_call(&self) -> Option<Instant> {
        self.calls.last()
    }

    /// Tell if an agent called a tool in the last two minutes.
    pub fn connected(&self) -> bool {
        self.calls.connected()
    }

    /// Run one tool call and send its answer, or give it back for the window.
    pub fn handle(&mut self, controller: &mut Controller, call: Call) -> Handled {
        self.calls.call_came(call.client.as_ref());
        if self.paused {
            return self.refuse(call, "paused", PAUSED);
        }
        let tool = tools::find(&call.tool);
        match tool.map(|t| &t.body.run) {
            Some(Run::Window) => {
                if let Err(message) = self.check_window_call(&call.tool) {
                    return self.refuse(call, &message, &message);
                }
                if self
                    .companion
                    .starts_to_change(tools::effect_of(&call.tool))
                {
                    controller.archive_before_agent();
                }
                self.calls.add(&call.tool, Ok(()), None);
                Handled {
                    window_call: Some(call),
                    ..Handled::default()
                }
            }
            Some(Run::TaskNext) => self.task_next(controller, call),
            _ => self.run(controller, tool, call),
        }
    }

    /// Check a window tool before the window runs it. A call that waits for its turn in the
    /// window needs the check again: the person can stop or pause the agent meanwhile.
    ///
    /// # Errors
    ///
    /// Gives a message for a tool that acts like the mouse or the keys, when the pause, the
    /// task or a proposal does not allow it.
    pub fn check_window_call(&self, tool: &str) -> Result<(), String> {
        if tools::effect_of(tool) != Effect::WindowInput {
            return Ok(());
        }
        if self.paused {
            return Err(PAUSED.to_owned());
        }
        self.companion.check_window_input(tool)
    }

    /// Check that an agent can use the file `path`.
    ///
    /// # Errors
    ///
    /// Gives a message for a path outside the allowed folders.
    pub fn check_file(&self, c: &Controller, path: &Path) -> Result<(), String> {
        let path = path.to_string_lossy();
        self.files.path(c, &path.as_ref().into()).map(|_| ())
    }

    /// Send the error `answer` for a call that does not run. The log gets the text `log`.
    fn refuse(&mut self, call: Call, log: &str, answer: &str) -> Handled {
        self.calls.add(&call.tool, Err(log.to_owned()), None);
        // The agent is gone if the receiver is gone: no answer is needed.
        let _ = call.reply.send(Answer::Error(answer.to_owned()));
        Handled::default()
    }

    /// Run `task_next`: the answer comes now or when the person asks a task.
    fn task_next(&mut self, controller: &Controller, call: Call) -> Handled {
        let wait = input::<TaskNextArgs>(call.args)
            .ok()
            .and_then(|args| args.wait_seconds)
            .unwrap_or(TASK_WAIT_SECONDS);
        self.calls.add(&call.tool, Ok(()), None);
        self.companion.task_next(controller, wait, call.reply);
        Handled::default()
    }

    /// Run a call of `tool` (`None`: a name without a tool) as one undo step, and send its
    /// answer or start its worker thread.
    fn run(&mut self, c: &mut Controller, tool: Option<&Tool>, call: Call) -> Handled {
        // An agent reads and changes the song, not the sound that a person tries. The
        // candidates and the text notes are not in the song: a compare of the person goes on.
        if tools::effect_of(&call.tool) != Effect::Beside {
            c.stop_try();
        }
        let guard = match self.companion.before_call(c, &call.tool) {
            Ok(guard) => guard,
            Err(message) => return self.refuse(call, &message, &message),
        };
        if self
            .companion
            .starts_to_change(tools::effect_of(&call.tool))
        {
            c.archive_before_agent();
        }
        let mark = c.history_mark();
        let prints = c.begin_agent_edit();
        let started = self.start(c, tool, &call.tool, call.args, call.progress);
        c.end_agent_edit(&prints);
        // The agent gets the message: the window does not ask the person about the file.
        c.take_broken_file();
        let result = match started {
            Ok(Started::Task(task)) => {
                self.calls.add(&call.tool, Ok(()), None);
                let pictures = ears::picture_folder(c);
                let notices = c.take_notices();
                let texts = messages(&notices);
                self.renders
                    .start(call.tool, task, pictures, texts, call.reply);
                return Handled {
                    notices,
                    window_call: None,
                };
            }
            Ok(Started::Answer(value)) => Ok(value),
            Err(message) => Err(message),
        };
        c.squash_history(guard.depth(), &format!("Agent: {}", call.tool));
        let result = result.and_then(|value| {
            self.companion.after_call(c, &guard, &prints, &call.tool)?;
            self.companion.note_synth_change(&guard, &value);
            Ok(value)
        });
        let notices = c.take_notices();
        let changed = (c.history_depth() > guard.depth()).then_some(mark);
        self.finish(&call.tool, result, &notices, changed, call.reply);
        Handled {
            notices,
            window_call: None,
        }
    }

    /// Check the transport and run the code of a tool.
    fn start(
        &mut self,
        c: &mut Controller,
        tool: Option<&Tool>,
        name: &str,
        args: Map<String, Value>,
        progress: Arc<ExportProgress>,
    ) -> Result<Started, String> {
        let tool = tool.ok_or_else(|| format!("Sounder has no tool `{name}`."))?;
        if self.person && tool.transport.takes(&args) && c.person_has_transport() {
            return Err(PERSON_PLAYS.to_owned());
        }
        match &tool.body.run {
            Run::Now(run) => run(self, c, args).map(Started::Answer),
            Run::Worker(prepare) => prepare(self, c, args, progress).map(Started::Task),
            Run::Console => self.console(c, args, progress),
            Run::TaskNext | Run::Window => Err(format!("`{name}` does not run here.")),
        }
    }

    /// Write the log line of a call and send its answer.
    fn finish(
        &mut self,
        tool: &str,
        result: Result<Value, String>,
        notices: &[Notice],
        undo_mark: Option<HistoryMark>,
        reply: tokio::sync::oneshot::Sender<Answer>,
    ) {
        let done = result.as_ref().map(|_| ()).map_err(Clone::clone);
        self.calls.add(tool, done, undo_mark);
        let answer = match result {
            Ok(value) => Answer::Json(super::envelope(tool, value, &messages(notices))),
            Err(message) => Answer::Error(message),
        };
        // The agent is gone if the receiver is gone: no answer is needed.
        let _ = reply.send(answer);
    }
}

#[cfg(test)]
pub(super) mod tests;
