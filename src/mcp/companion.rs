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

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sounder_model::{ChannelTarget, DeviceId, HistoryMark, TrackId};
use tokio::sync::oneshot;

use super::Answer;
use crate::controller::{ClipRef, Controller, Fingerprints};

/// The longest wait of `task_next` in seconds.
pub const MAX_WAIT_SECONDS: f64 = 50.0;

/// The file of the finished tasks in the agent folder of the project.
pub const HISTORY_FILE: &str = "tasks.jsonl";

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

/// The thing that the person asks about.
#[derive(Debug, Clone, PartialEq)]
pub enum AskTarget {
    /// The whole project.
    Project,
    /// The master channel and its chain.
    Master,
    /// One track.
    Track(TrackId),
    /// One clip.
    Clip(ClipRef),
    /// One device of a chain.
    Device(ChannelTarget, DeviceId),
    /// A time selection on tracks: the tracks, the start and the end in ticks.
    Range(Vec<TrackId>, f64, f64),
    /// A file from the browser, for example a sample to slice.
    File(PathBuf),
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
    /// The text of the task. The person can change it.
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
        text: "Slice this sample at its transients onto the pads of a new drum machine track.",
        level: Level::Apply,
    },
    Template {
        name: "Bass line",
        text: "Make a bass line for the chords of this clip on a new MIDI track.",
        level: Level::Suggest,
    },
    Template {
        name: "Drum variations",
        text: "Make three variations of this drum clip in new clips after it.",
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
        text: "Quantize this recording to the grid with a natural feel (strength about 70 %).",
        level: Level::Suggest,
    },
    Template {
        name: "Loop from a selection",
        text: "Make a clean loop from this time selection: cut it to whole bars and remove clicks at the seam.",
        level: Level::Suggest,
    },
    Template {
        name: "Reese bass",
        text: "Make a reese bass on a new Synth v2 track: two or three detuned saws with unison, a low-pass filter and a slow LFO on the detune or the cutoff. Use synth_patch_write, mod_route and wavetable_make. Check it with sound_check and render, and give the numbers.",
        level: Level::Suggest,
    },
    Template {
        name: "Brighter lead",
        text: "Make this lead brighter but not harsh. Read it with synth_patch_read, try 2 to 6 patches with render_variants (change \"patch\"), and write the best one with synth_patch_write. Give the brightness before and after.",
        level: Level::Suggest,
    },
    Template {
        name: "Pad like a sample",
        text: "Design a pad like this sample on a new Synth v2 track. Compare it with timbre_compare, try its moves with render_variants and the sample as reference, and repeat while the distance goes down. Give the MFCC distance before and after.",
        level: Level::Suggest,
    },
];

/// The tools that change a synth: a proposal lists their changes.
const SYNTH_TOOLS: [&str; 3] = ["synth_patch_write", "mod_route", "wavetable_make"];

/// A tool call that waits in `task_next` for a task.
struct Waiter {
    reply: oneshot::Sender<Answer>,
    until: Instant,
}

/// The checks of one agent call, from [`Companion::before_call`] to
/// [`Companion::after_call`].
pub struct CallGuard {
    depth: usize,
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

/// The tools of the companion mode, always allowed (also after a stop).
pub const TOOLS: [&str; 8] = [
    "task_next",
    "task_progress",
    "task_done",
    "context_read",
    "proposal_begin",
    "proposal_commit",
    "proposal_drop",
    "task_list",
];

/// The tools that never edit the music and make no undo step: no level or scope check.
const READ_TOOLS: [&str; 9] = [
    "project_info",
    "synth_patch_read",
    "notes_read",
    "params_read",
    "automation_read",
    "browser_search",
    "candidates",
    "notes",
    "preset_info",
];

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
        target: AskTarget,
    ) -> u32 {
        self.next_id += 1;
        let id = self.next_id;
        let scope = scope_of(c, &target);
        let context = context_of(c, &target, &scope);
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

    /// Check an agent call before it runs. Gives an error text when the call
    /// must not run.
    ///
    /// # Errors
    ///
    /// Gives a message after a stop of the person, or while the person
    /// listens to the original side of a proposal.
    pub fn before_call(&mut self, c: &Controller, tool: &str) -> Result<CallGuard, String> {
        let depth = c.history_depth();
        if TOOLS.contains(&tool) {
            return Ok(CallGuard { depth });
        }
        if let Some(id) = self.stopped {
            return Err(format!(
                "The person stopped task {id}, and its edits are undone. Call task_next for the next task."
            ));
        }
        if let Some(id) = self.active
            && let Some(task) = self.task_mut(id)
            && task.state == TaskState::Running
            && depth != task.agent_depth
        {
            task.mixed = true;
        }
        if !READ_TOOLS.contains(&tool)
            && self
                .proposal
                .as_ref()
                .is_some_and(|p| p.side == Side::Original && self.active == Some(p.task))
        {
            return Err("The person listens to the original (A) of your proposal now. Wait, then try again.".into());
        }
        Ok(CallGuard { depth })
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
        if TOOLS.contains(&tool) {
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

    /// Add the synth changes of the answer `answer` of tool `tool` to the
    /// open proposal of the active task, so that the person sees them next
    /// to A and B. A dry run changes nothing.
    pub fn note_synth_change(&mut self, tool: &str, answer: &Value) {
        if !SYNTH_TOOLS.contains(&tool) || answer["dry_run"] == json!(true) {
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

/// Give the scope of a target.
pub fn scope_of(c: &Controller, target: &AskTarget) -> Scope {
    let track_label = |id: TrackId| {
        c.project().track(id).map_or_else(
            || format!("Track {id}"),
            |t| format!("Track {id} {}", t.name),
        )
    };
    let tracks = |ids: Vec<TrackId>, label: String| Scope {
        label,
        tracks: Some(ids),
        buses: false,
    };
    match target {
        AskTarget::Project | AskTarget::File(_) => Scope {
            label: "The project".into(),
            tracks: None,
            buses: true,
        },
        AskTarget::Master => Scope {
            label: "The master".into(),
            tracks: Some(Vec::new()),
            buses: true,
        },
        AskTarget::Track(id) => tracks(vec![*id], track_label(*id)),
        AskTarget::Clip(ClipRef::Timeline(clip)) => match c.project().clip(*clip) {
            Some((track, _)) => tracks(
                vec![track],
                format!("Clip {clip} on {}", track_label(track)),
            ),
            None => tracks(Vec::new(), format!("Clip {clip}")),
        },
        AskTarget::Clip(ClipRef::Slot(track, scene)) => tracks(
            vec![*track],
            format!("Slot {}:{} on {}", track, scene + 1, track_label(*track)),
        ),
        AskTarget::Device(ChannelTarget::Track(track), device) => tracks(
            vec![*track],
            format!("Device {device} on {}", track_label(*track)),
        ),
        AskTarget::Device(_, device) => Scope {
            label: format!("Device {device} of a return or the master"),
            tracks: Some(Vec::new()),
            buses: true,
        },
        AskTarget::Range(ids, start, end) => tracks(
            ids.clone(),
            format!(
                "Bars {:.1} to {:.1} on {} track(s)",
                start / f64::from(sounder_core::time::TICKS_PER_QUARTER) / 4.0 + 1.0,
                end / f64::from(sounder_core::time::TICKS_PER_QUARTER) / 4.0 + 1.0,
                ids.len()
            ),
        ),
    }
}

/// Give the context of a task at the ask: the target, the scope and the
/// tracks of the scope as `project_info` gives them.
fn context_of(c: &Controller, target: &AskTarget, scope: &Scope) -> Value {
    let info = super::agent::project_info_json(c);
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
    let ticks = f64::from(sounder_core::time::TICKS_PER_QUARTER);
    let target = match target {
        AskTarget::Project => json!({ "kind": "project" }),
        AskTarget::Master => json!({ "kind": "master", "devices": info["master_devices"] }),
        AskTarget::Track(id) => json!({ "kind": "track", "track": id.0 }),
        AskTarget::Clip(ClipRef::Timeline(clip)) => json!({ "kind": "clip", "clip": clip.0 }),
        AskTarget::Clip(ClipRef::Slot(track, scene)) => {
            json!({ "kind": "slot", "track": track.0, "scene": scene + 1 })
        }
        AskTarget::Device(chain, device) => json!({
            "kind": "device",
            "device": device.0,
            "channel": match chain {
                ChannelTarget::Track(t) => json!(t.0),
                ChannelTarget::Return(r) => json!(format!("r{}", r.0)),
                ChannelTarget::Master => json!("master"),
            },
        }),
        AskTarget::Range(ids, start, end) => json!({
            "kind": "range",
            "tracks": ids.iter().map(|t| t.0).collect::<Vec<_>>(),
            "start_beat": start / ticks,
            "end_beat": end / ticks,
        }),
        AskTarget::File(path) => json!({ "kind": "file", "path": path.display().to_string() }),
    };
    json!({
        "target": target,
        "scope": scope,
        "at_ask": live_context(c),
        "tracks": tracks,
    })
}

/// The values that can change at any time: tempo, key, loudness.
fn live_context(c: &Controller) -> Value {
    let info = super::agent::project_info_json(c);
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

/// Give the pictures of a `task_done` call that are in the agent folder.
fn pictures_of(c: &Controller, names: &[String]) -> Vec<PathBuf> {
    let folder = super::ears::agent_folder(c);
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
        .collect()
}

/// Add a finished or stopped task to the agent history of the project.
fn save_history(c: &Controller, task: &Task) {
    let folder = super::ears::agent_folder(c);
    let line = json!({
        "task": task.id,
        "text": task.text,
        "level": task.level,
        "scope": task.scope.label,
        "state": task.state,
        "progress": task.progress,
        "report": task.report,
        "unix_seconds": super::agent::unix_seconds(),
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
    std::fs::read_to_string(super::ears::agent_folder(c).join(HISTORY_FILE))
        .map(|text| {
            text.lines()
                .filter_map(|line| serde_json::from_str(line).ok())
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::controller::{NewTrack, offline_controller};
    use crate::mcp::Call;
    use crate::mcp::agent::Agent;
    use crate::mcp::paths::Roots;

    /// Send one tool call and give the receiver of its answer.
    fn send(
        agent: &mut Agent,
        c: &mut Controller,
        tool: &str,
        args: Value,
    ) -> oneshot::Receiver<Answer> {
        let (reply, answer) = oneshot::channel();
        let Value::Object(args) = args else {
            panic!("the input is an object");
        };
        agent.handle(
            c,
            Call {
                tool: tool.into(),
                args,
                client: Some("Test agent".into()),
                reply,
                progress: Arc::default(),
            },
        );
        answer
    }

    /// Run one tool call and give its answer.
    fn call(agent: &mut Agent, c: &mut Controller, tool: &str, args: Value) -> Answer {
        crate::mcp::unwrap_answer(
            send(agent, c, tool, args)
                .blocking_recv()
                .expect("an answer"),
        )
    }

    /// A project with two audio tracks, "One" and "Two".
    fn two_tracks() -> Controller {
        let mut c = offline_controller();
        for name in ["One", "Two"] {
            let id = c.add_track(NewTrack::Audio, None).unwrap();
            c.rename_track(id, name).unwrap();
        }
        c
    }

    fn name(c: &Controller, track: u32) -> String {
        c.project().track(TrackId(track)).unwrap().name.clone()
    }

    /// Ask a task about track 1 and let the agent take it.
    fn take(agent: &mut Agent, c: &mut Controller, level: Level) -> u32 {
        let id = agent
            .companion_mut()
            .ask(c, "Rename", None, level, AskTarget::Track(TrackId(1)));
        let answer = call(agent, c, "task_next", json!({ "wait_seconds": 0 }));
        let Answer::Json(task) = answer else {
            panic!("a task: {answer:?}");
        };
        assert_eq!(task["task"], id);
        assert_eq!(task["context"]["target"]["kind"], "track");
        id
    }

    fn rename(agent: &mut Agent, c: &mut Controller, track: u32, to: &str) -> Answer {
        call(agent, c, "track_set", json!({ "track": track, "name": to }))
    }

    #[test]
    fn task_next_waits_until_the_person_asks() {
        let mut c = two_tracks();
        let mut agent = Agent::new(Roots::default());
        let mut answer = send(
            &mut agent,
            &mut c,
            "task_next",
            json!({ "wait_seconds": 30 }),
        );
        agent.tick(&c);
        assert!(answer.try_recv().is_err(), "no task yet: the call waits");
        assert!(agent.companion().agent_waits());
        agent.companion_mut().ask(
            &c,
            "Master the song",
            None,
            Level::Suggest,
            AskTarget::Master,
        );
        agent.tick(&c);
        let Ok(Answer::Json(task)) = answer.try_recv() else {
            panic!("the waiting call gets the task");
        };
        assert_eq!(task["text"], "Master the song");
        assert_eq!(task["scope"]["buses"], true);
        // Without a task a short wait ends with no task.
        let answer = call(
            &mut agent,
            &mut c,
            "task_next",
            json!({ "wait_seconds": 0 }),
        );
        agent.tick(&c);
        assert!(
            matches!(answer, Answer::Json(ref v) if v["task"].is_null()),
            "{answer:?}"
        );
    }

    #[test]
    fn a_read_only_task_refuses_and_undoes_an_edit() {
        let mut c = two_tracks();
        let mut agent = Agent::new(Roots::default());
        take(&mut agent, &mut c, Level::ReadOnly);
        let depth = c.history_depth();
        let answer = rename(&mut agent, &mut c, 1, "Agent");
        assert!(
            matches!(answer, Answer::Error(ref e) if e.contains("read only")),
            "{answer:?}"
        );
        assert_eq!(name(&c, 1), "One");
        assert_eq!(c.history_depth(), depth);
    }

    #[test]
    fn an_edit_outside_the_scope_is_refused_and_a_new_track_is_allowed() {
        let mut c = two_tracks();
        let mut agent = Agent::new(Roots::default());
        take(&mut agent, &mut c, Level::Apply);
        let answer = rename(&mut agent, &mut c, 2, "Agent");
        assert!(
            matches!(answer, Answer::Error(ref e) if e.contains("outside the scope")),
            "{answer:?}"
        );
        assert_eq!(name(&c, 2), "Two");
        let answer = call(&mut agent, &mut c, "track_add", json!({ "kind": "audio" }));
        assert!(
            matches!(answer, Answer::Json(_)),
            "a new track is allowed: {answer:?}"
        );
        assert!(matches!(
            rename(&mut agent, &mut c, 1, "Agent"),
            Answer::Json(_)
        ));
    }

    #[test]
    fn an_apply_task_is_one_undo_step_at_the_end() {
        let mut c = two_tracks();
        let mut agent = Agent::new(Roots::default());
        let id = take(&mut agent, &mut c, Level::Apply);
        let depth = c.history_depth();
        rename(&mut agent, &mut c, 1, "First");
        rename(&mut agent, &mut c, 1, "Second");
        assert_eq!(c.history_depth(), depth + 2);
        let answer = call(
            &mut agent,
            &mut c,
            "task_done",
            json!({ "task": id, "report": "Renamed twice", "numbers": { "steps": 2 } }),
        );
        assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
        assert_eq!(c.history_depth(), depth + 1);
        assert_eq!(c.undo_label(), Some("Agent task: Rename"));
        let task = agent.companion().task(id).unwrap();
        assert_eq!(task.state, TaskState::Done);
        assert_eq!(task.report.as_ref().unwrap().numbers["steps"], 2);
        // The task is in the agent history of the project.
        assert!(read_history(&c).iter().any(|t| t["text"] == "Rename"));
    }

    #[test]
    fn a_synth_proposal_is_one_a_b_step_with_its_changes() {
        let mut c = two_tracks();
        let mut agent = Agent::new(Roots::default());
        let id = take(&mut agent, &mut c, Level::Suggest);
        let depth = c.history_depth();
        let Answer::Json(added) = call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }))
        else {
            panic!("track_add");
        };
        let track = added["track"].as_u64().unwrap() as u32;
        let cutoff = |c: &Controller| {
            let instrument = c
                .project()
                .track(TrackId(track))
                .unwrap()
                .instrument
                .clone();
            instrument.unwrap().params[sounder_dsp::synth2::FILTER1 + sounder_dsp::synth2::CUTOFF]
        };
        let write = json!({ "track": track, "patch": { "params": { "Filter 1 cutoff": 700 } } });
        call(&mut agent, &mut c, "synth_patch_write", write);
        let route = json!({ "track": track, "source": "LFO 3", "target": "Filter 1 cutoff" });
        call(&mut agent, &mut c, "mod_route", route);
        assert_eq!(c.history_depth(), depth + 1, "the proposal is one step");
        let changes = &agent.companion().proposal().unwrap().changes;
        assert!(
            changes.iter().any(|l| l.starts_with("Filter 1 cutoff")),
            "{changes:?}"
        );
        assert!(changes.iter().any(|l| l.contains("LFO 3")), "{changes:?}");
        call(
            &mut agent,
            &mut c,
            "task_done",
            json!({ "task": id, "report": "Done" }),
        );
        let companion = agent.companion_mut();
        companion.listen(&mut c, Side::Original).unwrap();
        assert!(
            c.project().track(TrackId(track)).is_none(),
            "A has no new synth"
        );
        companion.listen(&mut c, Side::Proposal).unwrap();
        assert_eq!(cutoff(&c), 700.0, "B has the synth change");
        companion.throw_away(&mut c).unwrap();
        assert_eq!(c.history_depth(), depth);
    }

    #[test]
    fn a_suggest_task_makes_one_proposal_that_the_person_keeps_or_throws_away() {
        for keep in [true, false] {
            let mut c = two_tracks();
            let mut agent = Agent::new(Roots::default());
            let id = take(&mut agent, &mut c, Level::Suggest);
            let depth = c.history_depth();
            rename(&mut agent, &mut c, 1, "First");
            rename(&mut agent, &mut c, 1, "Second");
            assert_eq!(c.history_depth(), depth + 1, "the proposal is one step");
            let commit = call(&mut agent, &mut c, "proposal_commit", json!({ "task": id }));
            assert!(matches!(commit, Answer::Error(_)), "the person decides");
            call(
                &mut agent,
                &mut c,
                "task_done",
                json!({ "task": id, "report": "Done" }),
            );
            let companion = agent.companion_mut();
            companion.listen(&mut c, Side::Original).unwrap();
            assert_eq!(name(&c, 1), "One", "A plays the original");
            companion.listen(&mut c, Side::Proposal).unwrap();
            assert_eq!(name(&c, 1), "Second", "B plays the proposal");
            if keep {
                companion.keep(&mut c).unwrap();
                assert_eq!(name(&c, 1), "Second");
                assert_eq!(c.history_depth(), depth + 1);
            } else {
                companion.throw_away(&mut c).unwrap();
                assert_eq!(name(&c, 1), "One");
                assert_eq!(c.history_depth(), depth);
            }
            assert!(companion.proposal().is_none());
        }
    }

    #[test]
    fn an_agent_edit_waits_while_the_person_listens_to_the_original() {
        let mut c = two_tracks();
        let mut agent = Agent::new(Roots::default());
        take(&mut agent, &mut c, Level::Suggest);
        rename(&mut agent, &mut c, 1, "First");
        agent
            .companion_mut()
            .listen(&mut c, Side::Original)
            .unwrap();
        let answer = rename(&mut agent, &mut c, 1, "Second");
        assert!(
            matches!(answer, Answer::Error(ref e) if e.contains("original (A)")),
            "{answer:?}"
        );
        // Reading is still allowed.
        assert!(matches!(
            call(&mut agent, &mut c, "project_info", json!({})),
            Answer::Json(_)
        ));
    }

    #[test]
    fn stop_undoes_the_edits_and_blocks_the_agent_until_task_next() {
        let mut c = two_tracks();
        let mut agent = Agent::new(Roots::default());
        let id = take(&mut agent, &mut c, Level::Apply);
        let depth = c.history_depth();
        rename(&mut agent, &mut c, 1, "First");
        call(
            &mut agent,
            &mut c,
            "task_progress",
            json!({ "task": id, "text": "Half done" }),
        );
        let text = agent.companion_mut().stop(&mut c, id);
        assert!(text.contains("1 edits"), "{text}");
        assert_eq!(name(&c, 1), "One");
        assert_eq!(c.history_depth(), depth);
        let answer = rename(&mut agent, &mut c, 1, "Again");
        assert!(
            matches!(answer, Answer::Error(ref e) if e.contains("stopped")),
            "{answer:?}"
        );
        let answer = call(
            &mut agent,
            &mut c,
            "task_done",
            json!({ "task": id, "report": "x" }),
        );
        assert!(matches!(answer, Answer::Error(_)));
        call(
            &mut agent,
            &mut c,
            "task_next",
            json!({ "wait_seconds": 0 }),
        );
        agent.tick(&c);
        assert!(matches!(
            rename(&mut agent, &mut c, 1, "Again"),
            Answer::Json(_)
        ));
    }

    #[test]
    fn context_read_gives_the_scope_tracks_and_the_live_values() {
        let mut c = two_tracks();
        let mut agent = Agent::new(Roots::default());
        let id = take(&mut agent, &mut c, Level::ReadOnly);
        let Answer::Json(context) = call(&mut agent, &mut c, "context_read", json!({})) else {
            panic!("a context");
        };
        let tracks = context["tracks"].as_array().unwrap();
        assert_eq!(tracks.len(), 1, "only the track of the scope");
        assert_eq!(tracks[0]["name"], "One");
        assert_eq!(context["now"]["tempo"], 120.0);
        let Answer::Json(list) = call(&mut agent, &mut c, "task_list", json!({})) else {
            panic!("a list");
        };
        assert_eq!(list["tasks"][0]["task"], id);
    }
}

/// The companion mode through the HTTP server, as an external agent uses it.
#[cfg(test)]
mod http_tests {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    use serde_json::{Value, json};

    use super::*;
    use crate::controller::{NewTrack, offline_controller};
    use crate::mcp::agent::Agent;
    use crate::mcp::paths::Roots;
    use crate::mcp::server::{HttpServer, SounderServer, new_token};

    /// Remove the chunk lines of a chunked HTTP body.
    fn dechunk(mut body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        while let Some(end) = body.windows(2).position(|w| w == b"\r\n") {
            let size =
                usize::from_str_radix(std::str::from_utf8(&body[..end]).unwrap_or("0").trim(), 16)
                    .unwrap_or(0);
            if size == 0 {
                break;
            }
            let start = end + 2;
            out.extend_from_slice(&body[start..(start + size).min(body.len())]);
            body = &body[(start + size + 2).min(body.len())..];
        }
        out
    }

    /// POST one JSON-RPC message to the MCP server. Give the session ID of
    /// the answer and the JSON-RPC answer, if any.
    fn post(
        port: u16,
        token: &str,
        session: Option<&str>,
        body: &Value,
    ) -> (Option<String>, Option<Value>) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(60)))
            .unwrap();
        let body = body.to_string();
        let session = session
            .map(|s| format!("Mcp-Session-Id: {s}\r\n"))
            .unwrap_or_default();
        let request = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\n{session}\
             Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&raw[..split]).to_lowercase();
        let mut payload = raw[split + 4..].to_vec();
        if head.contains("transfer-encoding: chunked") {
            payload = dechunk(&payload);
        }
        let session = head
            .lines()
            .find_map(|l| l.strip_prefix("mcp-session-id:"))
            .map(|s| {
                // The header value keeps its case in the raw answer.
                let raw = String::from_utf8_lossy(&raw[..split]).into_owned();
                raw.lines()
                    .find_map(|l| {
                        l.split_once(':')
                            .filter(|(k, _)| k.eq_ignore_ascii_case("mcp-session-id"))
                            .map(|(_, v)| v.trim().to_owned())
                    })
                    .unwrap_or_else(|| s.trim().to_owned())
            });
        let text = String::from_utf8_lossy(&payload).into_owned();
        let answer = text
            .lines()
            .filter_map(|l| l.strip_prefix("data:"))
            .chain(std::iter::once(text.as_str()))
            .filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
            .find(|v| v.get("id").is_some());
        (session, answer)
    }

    /// Call a tool and give its text and the error flag.
    fn tool(
        port: u16,
        token: &str,
        session: &str,
        id: u64,
        name: &str,
        args: Value,
    ) -> (String, bool) {
        let body = json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": { "name": name, "arguments": args }
        });
        let (_, answer) = post(port, token, Some(session), &body);
        let result = &answer.expect("an answer")["result"];
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        (text, result["isError"].as_bool().unwrap_or(false))
    }

    #[test]
    fn an_external_agent_takes_a_task_over_http_and_the_person_keeps_the_proposal() {
        let (calls_in, calls) = mpsc::channel();
        let token = new_token().unwrap();
        let http =
            HttpServer::start(0, &token, SounderServer::new(calls_in, Arc::new(|| {}))).unwrap();
        let port = http.port();
        let agent_token = token.clone();
        // The external agent: a program that speaks MCP over HTTP.
        let client = std::thread::spawn(move || {
            let token = agent_token;
            let init = json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": { "protocolVersion": "2025-06-18", "capabilities": {},
                            "clientInfo": { "name": "Test agent", "version": "1" } }
            });
            let (session, _) = post(port, &token, None, &init);
            let session = session.expect("a session");
            post(
                port,
                &token,
                Some(&session),
                &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            );
            let (task, failed) = tool(
                port,
                &token,
                &session,
                2,
                "task_next",
                json!({ "wait_seconds": 20 }),
            );
            assert!(!failed, "{task}");
            let task = crate::mcp::unwrap_envelope(serde_json::from_str(&task).unwrap());
            let id = task["task"].as_u64().unwrap();
            assert_eq!(task["level"], "suggest");
            let (_, failed) = tool(
                port,
                &token,
                &session,
                3,
                "track_set",
                json!({ "track": 1, "name": "Agent" }),
            );
            assert!(!failed);
            let (text, failed) = tool(
                port,
                &token,
                &session,
                4,
                "track_set",
                json!({ "track": 2, "name": "Agent" }),
            );
            assert!(failed && text.contains("outside the scope"), "{text}");
            let (text, failed) = tool(
                port,
                &token,
                &session,
                5,
                "render",
                json!({ "range": "1-1", "tail_seconds": 0 }),
            );
            assert!(!failed, "{text}");
            let (text, failed) = tool(
                port,
                &token,
                &session,
                6,
                "task_done",
                json!({ "task": id, "report": "Renamed track 1" }),
            );
            assert!(!failed, "{text}");
        });
        let mut c = offline_controller();
        for name in ["One", "Two"] {
            let id = c.add_track(NewTrack::Audio, None).unwrap();
            c.rename_track(id, name).unwrap();
        }
        // The person plays while the agent works.
        c.set_playing_for_tests(true);
        let depth = c.history_depth();
        let mut agent = Agent::new(Roots::default());
        let mut asked = false;
        let until = Instant::now() + Duration::from_secs(120);
        while !client.is_finished() && Instant::now() < until {
            if let Ok(call) = calls.recv_timeout(Duration::from_millis(10)) {
                agent.handle(&mut c, call);
            }
            if !asked && agent.companion().agent_waits() {
                agent.companion_mut().ask(
                    &c,
                    "Rename track one",
                    None,
                    Level::Suggest,
                    AskTarget::Track(TrackId(1)),
                );
                asked = true;
            }
            agent.tick(&c);
        }
        client.join().expect("the agent steps pass");
        assert!(
            c.person_has_transport(),
            "the playback of the person goes on"
        );
        assert_eq!(c.project().track(TrackId(1)).unwrap().name, "Agent");
        assert_eq!(c.project().track(TrackId(2)).unwrap().name, "Two");
        assert!(agent.companion().proposal().is_some());
        agent.companion_mut().keep(&mut c).unwrap();
        assert_eq!(
            c.history_depth(),
            depth + 1,
            "the proposal is one undo step"
        );
        assert_eq!(c.undo_label(), Some("Agent proposal: Rename track one"));
        drop(http);
    }
}
