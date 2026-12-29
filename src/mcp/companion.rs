//! Companion mode: the person asks an external agent for one task in the
//! running Sounder.
//!
//! The person makes the music in the window. "Ask the agent" puts a task in a
//! queue with its text, a scope (the project, the master or some tracks) and a
//! level. An agent that is connected to the MCP server of the window takes the
//! task with `task_next`, reads the context with `context_read`, works with
//! the normal tools and ends with `task_done` and a report. Sounder keeps no
//! API key and calls no model: the agent is an external program.
//!
//! The levels:
//! - Read only: an edit of the agent is undone and refused.
//! - Suggest: the edits become a proposal, one undo step. The person listens
//!   to the original (A) and the proposal (B) and keeps or throws it away.
//! - Apply: the edits stay. At the end they become one undo step.
//!
//! An edit of a track outside the scope is undone and refused. "Stop" undoes
//! the open edits of a task.
//!
//! See the section "Companion mode" in the plan and "Ask the agent" in
//! `docs/user-guide.md`.

mod window;

use super::tools::{self, Effect};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sounder_model::{HistoryMark, TrackId};
use tokio::sync::oneshot;

use super::Answer;
use crate::controller::{Controller, Fingerprints};

/// The longest wait of `task_next` in seconds.
const MAX_WAIT_SECONDS: f64 = 50.0;

/// The file of the finished tasks in the agent folder of the project.
pub const HISTORY_FILE: &str = "tasks.jsonl";

/// The answer to an edit while the person listens to the original side of a proposal.
const LISTENS_TO_ORIGINAL: &str =
    "The person listens to the original (A) of your proposal now. Wait, then try again.";

/// Give the answer to each call after the person stopped task `id`.
fn stopped_text(id: u32) -> String {
    format!(
        "The person stopped task {id}, and its edits are undone. Call task_next for the next task."
    )
}

/// What an agent can do in a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// An answer and pictures only: no edit.
    ReadOnly,
    /// The edits become a proposal that the person keeps or throws away.
    #[default]
    Suggest,
    /// The edits stay. At the end they are one undo step.
    Apply,
}

impl Level {
    /// The name for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::ReadOnly => "Read only",
            Self::Suggest => "Suggest",
            Self::Apply => "Apply",
        }
    }
}

/// The part of the project that a task can change.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Scope {
    /// The scope for people, for example "Track 3 Bass".
    pub label: String,
    /// The tracks that the agent can change. `None` allows every track.
    pub tracks: Option<Vec<TrackId>>,
    /// Tells if the agent can change the return tracks and the master.
    pub buses: bool,
}

impl Scope {
    /// The whole project: the scope of each task of the window.
    pub fn project() -> Self {
        Self {
            label: "The project".into(),
            tracks: None,
            buses: true,
        }
    }
}

/// The state of a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskState {
    /// In the queue: no agent took it yet.
    Waiting,
    /// An agent works on it.
    Running,
    /// The agent ended it with a report.
    Done,
    /// The person stopped it.
    Stopped,
}

/// The report of a finished task.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Report {
    /// What the agent did, for people.
    pub text: String,
    /// Numbers before and after, for example `{"loudness_lufs": [-12.4, -14.0]}`.
    pub numbers: serde_json::Map<String, Value>,
    /// Pictures of the agent folder that go with the report.
    pub pictures: Vec<PathBuf>,
}

/// One task of the person for the agent.
#[derive(Debug, Clone)]
pub struct Task {
    /// The task number, from 1.
    pub id: u32,
    /// The words of the person.
    pub text: String,
    /// The name of the template, or `None`.
    pub template: Option<&'static str>,
    /// What the agent can do.
    pub level: Level,
    /// The part of the project that the agent can change.
    pub scope: Scope,
    /// The context at the ask: tempo, key, the selected things.
    pub context: Value,
    /// The state.
    pub state: TaskState,
    /// The progress lines of the agent, the oldest first.
    pub progress: Vec<String>,
    /// The report, when the task is done.
    pub report: Option<Report>,
    /// The undo depth when the agent took the task.
    start_depth: usize,
    /// The undo mark when the agent took the task.
    start_mark: Option<HistoryMark>,
    /// The undo depth after the last call of the agent.
    agent_depth: usize,
    /// Tells if the person edited the project while the agent worked: then
    /// the edits of the agent cannot be one undo step.
    mixed: bool,
    /// Tells if the archive has the project from before the first change of the task.
    archived: bool,
}

/// The side of a proposal that plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The project before the proposal (A).
    Original,
    /// The proposal of the agent (B).
    Proposal,
}

/// An open proposal: the edits of a Suggest task as one undo step.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    /// The task of the proposal.
    pub task: u32,
    /// The undo depth before the proposal.
    depth: usize,
    /// The side that plays.
    pub side: Side,
    /// Tells if the proposal has edits.
    pub has_edits: bool,
    /// The synth changes of the proposal for people, one line each (see
    /// [`Companion::note_synth_change`]).
    pub changes: Vec<String>,
}

/// A task template: a common task with its text and level.
#[derive(Debug, Clone, Copy)]
pub struct Template {
    /// The name for people.
    pub name: &'static str,
    /// The text of the task. The person changes it and puts names in place of
    /// words such as `<TRACK>`.
    pub text: &'static str,
    /// The level that fits the task.
    pub level: Level,
}

/// The factory task templates.
pub const TEMPLATES: [Template; 11] = [
    Template {
        name: "Master",
        text: "Master the song to -14 LUFS with a true peak at or under -1 dBTP. Keep the dynamics of the style.",
        level: Level::Suggest,
    },
    Template {
        name: "Slice a sample",
        text: "Slice the sample <FILE> at its transients onto the pads of a new drum machine track.",
        level: Level::Apply,
    },
    Template {
        name: "Bass line",
        text: "Make a bass line for the chords of the clip <CLIP> on a new MIDI track.",
        level: Level::Suggest,
    },
    Template {
        name: "Drum variations",
        text: "Make three variations of the drum clip <CLIP> in new clips after it.",
        level: Level::Suggest,
    },
    Template {
        name: "Fix the mix",
        text: "Find why the mix is muddy or harsh. Give a report with the masking and the balance. Do not change the project.",
        level: Level::ReadOnly,
    },
    Template {
        name: "Tidy",
        text: "Give the tracks clear names and colors and add locators at the sections.",
        level: Level::Apply,
    },
    Template {
        name: "Quantize a recording",
        text: "Quantize the recording <CLIP> to the grid with a natural feel (strength about 70 %).",
        level: Level::Suggest,
    },
    Template {
        name: "Loop from a selection",
        text: "Make a clean loop from bars <START> to <END> of track <TRACK>: cut it to whole bars and remove clicks at the seam.",
        level: Level::Suggest,
    },
    Template {
        name: "Reese bass",
        text: "Make a reese bass on a new Synth v2 track: two or three detuned saws with unison, a low-pass filter and a slow LFO on the detune or the cutoff. Use synth_patch_write, mod_route and wavetable_make. Check it with sound_check and render, and give the numbers.",
        level: Level::Suggest,
    },
    Template {
        name: "Brighter lead",
        text: "Make the lead on track <TRACK> brighter but not harsh. Read it with synth_patch_read, try 2 to 6 patches with render_variants (change \"patch\"), and write the best one with synth_patch_write. Give the brightness before and after.",
        level: Level::Suggest,
    },
    Template {
        name: "Pad like a sample",
        text: "Design a pad like the sample <FILE> on a new Synth v2 track. Compare it with timbre_compare, try its moves with render_variants and the sample as reference, and repeat while the distance goes down. Give the MFCC distance before and after.",
        level: Level::Suggest,
    },
];

/// A tool call that waits in `task_next` for a task.
struct Waiter {
    reply: oneshot::Sender<Answer>,
    until: Instant,
}

/// The checks of one agent call, from [`Companion::before_call`] to
/// [`Companion::after_call`].
pub struct CallGuard {
    /// The depth of the undo history before the call.
    depth: usize,
    /// What the tool can change.
    effect: Effect,
}

impl CallGuard {
    /// The depth of the undo history before the call.
    pub(super) fn depth(&self) -> usize {
        self.depth
    }
}

/// The companion state on the controller thread.
#[derive(Default)]
pub struct Companion {
    tasks: Vec<Task>,
    next_id: u32,
    waiters: VecDeque<Waiter>,
    /// The task that the agent works on now.
    active: Option<u32>,
    proposal: Option<Proposal>,
    /// A task that the person stopped: the agent gets an error until it calls
    /// `task_next` again.
    stopped: Option<u32>,
}

impl Companion {
    /// The tasks, the oldest first.
    pub fn tasks(&self) -> &[Task] {
        &self.tasks
    }

    /// The open proposal, or `None`.
    pub fn proposal(&self) -> Option<&Proposal> {
        self.proposal.as_ref()
    }

    /// The task with the number `id`.
    pub fn task(&self, id: u32) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }

    fn task_mut(&mut self, id: u32) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|t| t.id == id)
    }

    /// Tell if an agent waits in `task_next`.
    pub fn agent_waits(&self) -> bool {
        !self.waiters.is_empty()
    }

    /// Put a new task in the queue. Give its number.
    pub fn ask(
        &mut self,
        c: &Controller,
        text: &str,
        template: Option<&'static str>,
        level: Level,
        scope: Scope,
    ) -> u32 {
        self.next_id += 1;
        let id = self.next_id;
        let context = context_of(c, &scope);
        self.tasks.push(Task {
            id,
            text: text.trim().to_owned(),
            template,
            level,
            scope,
            context,
            state: TaskState::Waiting,
            progress: Vec::new(),
            report: None,
            start_depth: 0,
            start_mark: None,
            agent_depth: 0,
            mixed: false,
            archived: false,
        });
        id
    }

    /// Answer a `task_next` call: give the next task at once, or keep the
    /// call until a task comes or `wait_seconds` pass.
    pub fn task_next(&mut self, c: &Controller, wait_seconds: f64, reply: oneshot::Sender<Answer>) {
        self.stopped = None;
        if let Some(answer) = self.take_next(c) {
            // The agent is gone if the receiver is gone: no answer is needed.
            let _ = reply.send(answer);
            return;
        }
        let wait = wait_seconds.clamp(0.0, MAX_WAIT_SECONDS);
        if wait.is_nan() || wait <= 0.0 {
            // The agent does not want to wait: answer at once.
            let _ = reply.send(no_task());
            return;
        }
        self.waiters.push_back(Waiter {
            reply,
            until: Instant::now() + Duration::from_secs_f64(wait),
        });
    }

    /// Give the next waiting task to the agent and make it the active task.
    fn take_next(&mut self, c: &Controller) -> Option<Answer> {
        let depth = c.history_depth();
        let mark = c.history_mark();
        let task = self
            .tasks
            .iter_mut()
            .find(|t| t.state == TaskState::Waiting)?;
        task.state = TaskState::Running;
        task.start_depth = depth;
        task.start_mark = Some(mark);
        task.agent_depth = depth;
        task.mixed = false;
        let id = task.id;
        let answer = Answer::Json(task_json(task, true));
        self.active = Some(id);
        Some(answer)
    }

    /// Answer the waiting `task_next` calls that have a task or that waited
    /// long enough. Call it often (each frame of the window).
    pub fn tick(&mut self, c: &Controller) {
        while let Some(waiter) = self.waiters.front() {
            if waiter.reply.is_closed() {
                self.waiters.pop_front();
                continue;
            }
            let has_task = self.tasks.iter().any(|t| t.state == TaskState::Waiting);
            if !has_task && waiter.until > Instant::now() {
                break;
            }
            let Some(waiter) = self.waiters.pop_front() else {
                break;
            };
            let answer = self.take_next(c).unwrap_or_else(no_task);
            // The agent is gone if the receiver is gone: no answer is needed.
            let _ = waiter.reply.send(answer);
        }
    }

    /// Tell if a call with this effect is the first change of the active task: the archive
    /// keeps the project before it.
    pub(super) fn starts_to_change(&mut self, effect: Effect) -> bool {
        let changes = matches!(
            effect,
            Effect::Edits | Effect::EditsSynth | Effect::WindowInput
        );
        let task = self.active.and_then(|id| self.task_mut(id));
        let task = task.filter(|task| {
            changes && task.state == TaskState::Running && task.level != Level::ReadOnly
        });
        task.is_some_and(|task| !std::mem::replace(&mut task.archived, true))
    }

    /// Check an agent call before it runs. Gives an error text when the call
    /// must not run.
    ///
    /// # Errors
    ///
    /// Gives a message after a stop of the person, or while the person
    /// listens to the original side of a proposal.
    pub fn before_call(&mut self, c: &Controller, tool: &str) -> Result<CallGuard, String> {
        let depth = c.history_depth();
        let effect = tools::effect_of(tool);
        let guard = CallGuard { depth, effect };
        if effect == Effect::Companion {
            return Ok(guard);
        }
        if let Some(id) = self.stopped {
            return Err(stopped_text(id));
        }
        if let Some(id) = self.active
            && let Some(task) = self.task_mut(id)
            && task.state == TaskState::Running
            && depth != task.agent_depth
        {
            task.mixed = true;
        }
        if !effect.only_reads()
            && self
                .proposal
                .as_ref()
                .is_some_and(|p| p.side == Side::Original && self.active == Some(p.task))
        {
            return Err(LISTENS_TO_ORIGINAL.into());
        }
        Ok(guard)
    }

    /// Check an agent call after it ran: undo and refuse an edit that the
    /// level or the scope of the active task does not allow, and keep the
    /// edits of a Suggest task in one proposal step.
    ///
    /// # Errors
    ///
    /// Gives a message when the edit was undone.
    pub fn after_call(
        &mut self,
        c: &mut Controller,
        guard: &CallGuard,
        before: &Fingerprints,
        tool: &str,
    ) -> Result<(), String> {
        if guard.effect == Effect::Companion {
            return Ok(());
        }
        let Some(id) = self.active else {
            return Ok(());
        };
        let Some(task) = self.task(id).filter(|t| t.state == TaskState::Running) else {
            return Ok(());
        };
        let depth = c.history_depth();
        if depth <= guard.depth {
            return Ok(());
        }
        let (level, scope, text) = (task.level, task.scope.clone(), task.text.clone());
        let after = Fingerprints::of(c.project());
        let refusal = if level == Level::ReadOnly {
            Some(format!(
                "Task {id} is read only: `{tool}` changed the project, so Sounder undid it. Give your answer in task_done."
            ))
        } else {
            after
                .change_outside(before, scope.tracks.as_deref(), scope.buses)
                .map(|what| {
                    format!(
                        "`{tool}` changed {what}, which is outside the scope of task {id} ({}). Sounder undid it.",
                        scope.label
                    )
                })
        };
        if let Some(refusal) = refusal {
            c.step_history(-((depth - guard.depth) as i32));
            if let Some(task) = self.task_mut(id) {
                task.agent_depth = c.history_depth();
            }
            return Err(refusal);
        }
        if level == Level::Suggest {
            let mixed = self.task(id).is_some_and(|t| t.mixed);
            let proposal = self.proposal.get_or_insert(Proposal {
                task: id,
                depth: guard.depth,
                side: Side::Proposal,
                has_edits: false,
                changes: Vec::new(),
            });
            if proposal.task == id {
                proposal.has_edits = true;
                // The person did not edit since the proposal began: one step.
                if c.history_depth() > proposal.depth && !mixed {
                    c.squash_history(proposal.depth, &format!("Agent proposal: {text}"));
                }
            }
        }
        if let Some(task) = self.task_mut(id) {
            task.agent_depth = c.history_depth();
            // A track that the agent makes for the task stays in its scope.
            if let Some(tracks) = &mut task.scope.tracks {
                tracks.extend(after.new_tracks(before));
            }
        }
        Ok(())
    }

    /// Add the synth changes of the answer `answer` of a call to the
    /// open proposal of the active task, so that the person sees them next
    /// to A and B. A dry run changes nothing.
    pub(super) fn note_synth_change(&mut self, guard: &CallGuard, answer: &Value) {
        if guard.effect != Effect::EditsSynth || answer["dry_run"] == json!(true) {
            return;
        }
        let active = self.active;
        let Some(proposal) = self.proposal.as_mut().filter(|p| Some(p.task) == active) else {
            return;
        };
        match answer["changes"].as_array() {
            Some(list) => proposal
                .changes
                .extend(list.iter().filter_map(Value::as_str).map(str::to_owned)),
            None => proposal
                .changes
                .extend(answer["summary"].as_str().map(str::to_owned)),
        }
    }

    /// Give all tasks as JSON (`task_list`, the resource `sounder://tasks`).
    pub fn list(&self) -> Value {
        json!(
            self.tasks
                .iter()
                .map(|t| task_json(t, false))
                .collect::<Vec<_>>()
        )
    }

    /// Give the context of a task (`context_read`): the context at the ask
    /// and the live values. `None` is the task that runs now.
    ///
    /// # Errors
    ///
    /// Gives a message if the task does not exist.
    pub fn context(&self, c: &Controller, task: Option<u32>) -> Result<Value, String> {
        let id = match task {
            Some(id) => id,
            None => self.active.ok_or("No task runs. Call task_next first.")?,
        };
        let task = self.task(id).ok_or_else(|| format!("No task {id}."))?;
        let mut context = task.context.clone();
        if let Value::Object(map) = &mut context {
            // The live values: the person can change them after the ask.
            map.insert("now".into(), live_context(c));
        }
        Ok(context)
    }

    /// Add a progress line to a running task (`task_progress`).
    ///
    /// # Errors
    ///
    /// Gives a message if the task does not run.
    pub fn progress(&mut self, id: u32, text: &str) -> Result<Value, String> {
        self.running_mut(id)?.progress.push(text.trim().to_owned());
        Ok(json!("The person sees the progress."))
    }

    /// End a task with a report (`task_done`). `pictures` are files of the
    /// agent folder. An Apply task becomes one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the task does not run.
    pub fn done(
        &mut self,
        c: &mut Controller,
        id: u32,
        text: &str,
        numbers: serde_json::Map<String, Value>,
        pictures: &[String],
    ) -> Result<Value, String> {
        let report = Report {
            text: text.trim().to_owned(),
            numbers,
            pictures: pictures_of(c, pictures),
        };
        self.finish(c, id, report)
    }

    /// Open a proposal for a Suggest task (`proposal_begin`).
    ///
    /// # Errors
    ///
    /// Gives a message if the task does not run or is not a Suggest task.
    pub fn proposal_begin(&mut self, c: &Controller, id: u32) -> Result<Value, String> {
        let task = self.running_mut(id)?;
        if task.level != Level::Suggest {
            return Err(format!(
                "Task {id} is {}: a proposal is only for a Suggest task.",
                task.level.name()
            ));
        }
        if self.proposal.as_ref().is_some_and(|p| p.task == id) {
            return Ok(json!("The proposal is open."));
        }
        self.proposal = Some(Proposal {
            task: id,
            depth: c.history_depth(),
            side: Side::Proposal,
            has_edits: false,
            changes: Vec::new(),
        });
        Ok(json!(
            "The proposal is open: your edits are one undo step that the person keeps or throws away."
        ))
    }

    /// Throw away the own proposal of a running task (`proposal_drop`).
    ///
    /// # Errors
    ///
    /// Gives a message if the task does not run or has no proposal.
    pub fn proposal_drop(&mut self, c: &mut Controller, id: u32) -> Result<Value, String> {
        self.running_mut(id)?;
        match &self.proposal {
            Some(p) if p.task == id => {
                self.throw_away(c)?;
                Ok(json!("Your proposal is gone. The project is as before."))
            }
            _ => Err(format!("Task {id} has no open proposal.")),
        }
    }

    /// Refuse `proposal_commit`: the person keeps or throws away a proposal.
    ///
    /// # Errors
    ///
    /// Always gives the reason.
    pub fn proposal_commit(&mut self, id: u32) -> Result<Value, String> {
        let level = self.running_mut(id)?.level;
        if level == Level::Suggest {
            return Err(
                "The person keeps or throws away the proposal of a Suggest task. End with task_done."
                    .into(),
            );
        }
        Err(format!(
            "Task {id} is {}: it has no proposal.",
            level.name()
        ))
    }

    fn running_mut(&mut self, id: u32) -> Result<&mut Task, String> {
        let task = self.task_mut(id).ok_or_else(|| format!("No task {id}."))?;
        match task.state {
            TaskState::Running => Ok(task),
            TaskState::Stopped => Err(format!("The person stopped task {id}.")),
            TaskState::Waiting => Err(format!("Task {id} waits: take it with task_next.")),
            TaskState::Done => Err(format!("Task {id} is done.")),
        }
    }

    /// End a task with a report. An Apply task becomes one undo step.
    fn finish(&mut self, c: &mut Controller, id: u32, report: Report) -> Result<Value, String> {
        let task = self.running_mut(id)?;
        task.state = TaskState::Done;
        task.report = Some(report);
        let (level, mixed, start, text) =
            (task.level, task.mixed, task.start_depth, task.text.clone());
        if level == Level::Apply && !mixed && c.history_depth() > start {
            c.squash_history(start, &format!("Agent task: {text}"));
        }
        if self.active == Some(id) {
            self.active = None;
        }
        if let Some(task) = self.task(id) {
            save_history(c, task);
        }
        let open = self.proposal.as_ref().is_some_and(|p| p.task == id);
        Ok(json!(if open {
            "The task is done. The person listens to your proposal and keeps it or throws it away."
        } else {
            "The task is done. The person sees your report."
        }))
    }

    /// Stop a task for the person: undo its open edits.
    pub fn stop(&mut self, c: &mut Controller, id: u32) -> String {
        let Some(task) = self.task_mut(id) else {
            return format!("No task {id}.");
        };
        let state = task.state;
        task.state = TaskState::Stopped;
        let (mark, mixed) = (task.start_mark, task.mixed);
        if state == TaskState::Waiting {
            return format!("Task {id} is removed from the queue.");
        }
        if state != TaskState::Running {
            return format!("Task {id} is over.");
        }
        if self.proposal.as_ref().is_some_and(|p| p.task == id) {
            self.proposal = None;
        }
        self.active = None;
        self.stopped = Some(id);
        let undone = match mark.and_then(|m| c.history_steps_to(m)) {
            Some(steps) if !mixed && steps > 0 => c.step_history(-(steps as i32)),
            _ => 0,
        };
        if let Some(task) = self.task(id) {
            save_history(c, task);
        }
        if mixed {
            format!(
                "Task {id} is stopped. You edited the project while the agent worked, so its edits stay: use Undo."
            )
        } else {
            format!("Task {id} is stopped, and {undone} edits of the agent are undone.")
        }
    }

    /// Play the original (A) or the proposal (B).
    ///
    /// # Errors
    ///
    /// Gives a message if no proposal is open or the person edited the
    /// project after the proposal.
    pub fn listen(&mut self, c: &mut Controller, side: Side) -> Result<(), String> {
        let proposal = self.proposal.as_mut().ok_or("No proposal is open.")?;
        if proposal.side == side || !proposal.has_edits {
            return Ok(());
        }
        let expected = match proposal.side {
            Side::Proposal => proposal.depth + 1,
            Side::Original => proposal.depth,
        };
        if c.history_depth() != expected {
            return Err(
                "The project changed after the proposal: A and B are not two undo states now. Keep or throw it away."
                    .into(),
            );
        }
        match side {
            Side::Original => c.undo()?,
            Side::Proposal => c.redo()?,
        };
        proposal.side = side;
        Ok(())
    }

    /// Keep the proposal: it stays one undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if no proposal is open.
    pub fn keep(&mut self, c: &mut Controller) -> Result<String, String> {
        if self
            .proposal
            .as_ref()
            .is_some_and(|p| p.side == Side::Original)
        {
            self.listen(c, Side::Proposal)?;
        }
        let proposal = self.proposal.take().ok_or("No proposal is open.")?;
        Ok(format!(
            "You kept the proposal of task {}. Undo takes it back.",
            proposal.task
        ))
    }

    /// Throw the proposal away: the project is as before it.
    ///
    /// # Errors
    ///
    /// Gives a message if no proposal is open or the person edited the
    /// project after the proposal.
    pub fn throw_away(&mut self, c: &mut Controller) -> Result<String, String> {
        let proposal = self.proposal.clone().ok_or("No proposal is open.")?;
        if proposal.side == Side::Proposal && proposal.has_edits {
            if c.history_depth() != proposal.depth + 1 {
                return Err(
                    "The project changed after the proposal. Use Undo to take back the steps of the agent."
                        .into(),
                );
            }
            c.undo()?;
        }
        self.proposal = None;
        Ok(format!(
            "The proposal of task {} is gone. The project is as before.",
            proposal.task
        ))
    }
}

/// The answer of `task_next` when no task came.
fn no_task() -> Answer {
    Answer::Json(json!({
        "task": null,
        "message": "No task yet. Call task_next again to wait for the next task of the person."
    }))
}

/// Give the context of a task at the ask: the target (the project), the scope
/// and the tracks of the scope as `project_info` gives them.
fn context_of(c: &Controller, scope: &Scope) -> Value {
    let info = crate::mcp::tools::project_info::project_info(c);
    let tracks: Vec<Value> = info["tracks"]
        .as_array()
        .map(|all| {
            all.iter()
                .filter(|t| {
                    let id = t["track"].as_u64().unwrap_or(0);
                    scope
                        .tracks
                        .as_ref()
                        .is_none_or(|ids| ids.iter().any(|i| u64::from(i.0) == id))
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    json!({
        "target": { "kind": "project" },
        "scope": scope,
        "at_ask": live_context(c),
        "tracks": tracks,
    })
}

/// The values that can change at any time: tempo, key, loudness.
fn live_context(c: &Controller) -> Value {
    let info = crate::mcp::tools::project_info::project_info(c);
    let loudness = c.meters().master_loudness.map(|l| {
        json!({
            "integrated_lufs": l.integrated,
            "short_term_lufs": l.short_term,
            "true_peak_dbtp": l.true_peak,
            "range_lu": l.range,
        })
    });
    json!({
        "tempo": info["tempo"],
        "time_signature": info["time_signature"],
        "scale": info["scale"],
        "playing": info["playing"],
        "master_loudness": loudness,
    })
}

/// Give the JSON of a task for the agent. `full` adds the context.
fn task_json(task: &Task, full: bool) -> Value {
    let mut value = json!({
        "task": task.id,
        "text": task.text,
        "template": task.template,
        "level": task.level,
        "scope": task.scope,
        "state": task.state,
        "progress": task.progress,
        "report": task.report.as_ref().map(|r| &r.text),
    });
    if full && let Value::Object(map) = &mut value {
        map.insert("context".into(), task.context.clone());
        map.insert(
            "rules".into(),
            json!(match task.level {
                Level::ReadOnly => "Read only: do not edit the project. Give your findings in task_done (report, numbers, pictures from render or analyze_file).",
                Level::Suggest => "Suggest: your edits become one proposal. The person listens to A and B and keeps or throws it away. Edit only the tracks of the scope.",
                Level::Apply => "Apply: your edits stay and become one undo step at task_done. Edit only the tracks of the scope.",
            }),
        );
    }
    value
}

/// Give the pictures of a `task_done` call that are in the agent folder, also after the links
/// in their paths.
fn pictures_of(c: &Controller, names: &[String]) -> Vec<PathBuf> {
    let folder = crate::mcp::ears::agent_folder(c);
    names
        .iter()
        .map(|name| {
            let path = Path::new(name);
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                folder.join(path)
            }
        })
        // Only the pictures of the agent folder: no other file shows.
        .filter(|p| !p.components().any(|c| c == std::path::Component::ParentDir))
        .filter(|p| p.starts_with(&folder) && p.is_file())
        .filter(|p| match (p.canonicalize(), folder.canonicalize()) {
            (Ok(file), Ok(folder)) => file.starts_with(folder),
            _ => false,
        })
        .collect()
}

/// Add a finished or stopped task to the agent history of the project.
fn save_history(c: &Controller, task: &Task) {
    let folder = crate::mcp::ears::agent_folder(c);
    let line = json!({
        "task": task.id,
        "text": task.text,
        "level": task.level,
        "scope": task.scope.label,
        "state": task.state,
        "progress": task.progress,
        "report": task.report,
        "unix_seconds": crate::mcp::paths::unix_seconds(),
    });
    let result = std::fs::create_dir_all(&folder).and_then(|()| {
        use std::io::Write as _;
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(folder.join(HISTORY_FILE))?;
        writeln!(file, "{line}")
    });
    if let Err(error) = result {
        tracing::warn!(%error, "Cannot write the agent history");
    }
}

/// Read the agent history of the project: the finished tasks, the newest last.
pub fn read_history(c: &Controller) -> Vec<Value> {
    std::fs::read_to_string(crate::mcp::ears::agent_folder(c).join(HISTORY_FILE))
        .map(|text| {
            text.lines()
                .filter_map(|line| serde_json::from_str(line).ok())
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;

/// The companion mode through the HTTP server, as an external agent uses it.
#[cfg(test)]
mod http_tests;
