//! The window side of the MCP server: start and stop, the agent panel, screenshots
//! and the window tools (see [`super::ui_driver`]).
//!
//! Settings → Agents turns the server on. Each frame [`AgentsUi::poll`] runs
//! the tool calls on the UI thread, which owns the controller. The status bar
//! shows the agent and its number of actions, and a click opens the agent
//! panel (Ctrl+Shift+G): the connection, "Pause agent" and the last actions
//! with "Undo to here".

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Ui};

use super::View;
use super::actions::{Action, HistoryAction, ShowAction, WindowAction};
use super::info::Hint;
use super::line_light;
use crate::controller::{Controller, Notice, NoticeKind};
use crate::mcp::agent::{Agent, LogLine};
use crate::mcp::companion::{self, Level, Scope, Side, TEMPLATES, Task, TaskState};
use crate::mcp::paths::Roots;
use crate::mcp::server::{HttpServer, SounderServer};
use crate::mcp::tools::ScreenshotArgs;
use crate::mcp::{Answer, Call};
use crate::settings::Settings;

/// The settings that a running server uses.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ServerKey {
    port: u16,
    token: String,
}

/// A running server and the channel of its calls.
struct Running {
    key: ServerKey,
    calls: Receiver<Call>,
    /// Stops the server on drop.
    _http: HttpServer,
}

/// The agent state of the window.
pub struct AgentsUi {
    agent: Agent,
    running: Option<Running>,
    /// The settings and the error of the last failed start, or `None`.
    failed: Option<(ServerKey, String)>,
    /// Tells if the agent panel is open.
    pub show_panel: bool,
    /// The "Ask the agent" form of the panel.
    form: AskForm,
    /// The pictures of the task reports as textures, by file.
    pictures: std::collections::HashMap<std::path::PathBuf, Option<egui::TextureHandle>>,
    /// The number of tasks in the agent history of the project, read at the
    /// first show of the panel for a project.
    history: Option<(Option<std::path::PathBuf>, usize)>,
}

/// A step of the companion mode from the panel or the proposal bar.
#[derive(Debug, Clone, PartialEq)]
pub enum AgentAction {
    /// Put the task of the form in the queue.
    Submit,
    /// Stop a task and undo its open edits.
    Stop(u32),
    /// Play the original (A) or the proposal (B).
    Listen(Side),
    /// Keep the proposal.
    Keep,
    /// Throw the proposal away.
    ThrowAway,
}

/// The "Ask the agent" form. A task is always for the whole project.
struct AskForm {
    text: String,
    template: Option<usize>,
    level: Level,
}

impl Default for AskForm {
    fn default() -> Self {
        Self {
            text: String::new(),
            template: None,
            level: Level::Suggest,
        }
    }
}

/// What the window must do after the calls of one frame.
#[derive(Default)]
pub struct Polled {
    /// The messages of the controller during the calls.
    pub notices: Vec<Notice>,
    /// The view that a screenshot asks for.
    pub view: Option<View>,
}

/// The color of the agent mark.
pub const MARK_COLOR: Color32 = Color32::from_rgb(170, 120, 255);

/// Paint the agent mark at the top right corner of `rect`: a small violet dot
/// on a track, a clip or a device that an agent changed since the last edit
/// of the person.
pub fn paint_mark(painter: &egui::Painter, rect: egui::Rect) {
    let center = egui::pos2(rect.right() - 5.0, rect.top() + 5.0);
    painter.circle_filled(center, 3.5, MARK_COLOR);
    painter.circle_stroke(center, 3.5, egui::Stroke::new(1.0, Color32::BLACK));
}

impl AgentsUi {
    /// Make the state for the allowed folders of the settings.
    pub fn new(settings: &Settings) -> Self {
        Self {
            agent: Agent::new(Roots {
                allowed: settings.agent_paths.clone(),
            }),
            running: None,
            failed: None,
            show_panel: false,
            form: AskForm::default(),
            pictures: std::collections::HashMap::new(),
            history: None,
        }
    }

    /// The tasks of the person for the agent.
    #[cfg(test)]
    pub fn companion(&self) -> &companion::Companion {
        self.agent.companion()
    }

    /// The tasks of the person for the agent, to change in a test.
    #[cfg(test)]
    pub fn companion_mut_for_tests(&mut self) -> &mut companion::Companion {
        self.agent.companion_mut()
    }

    /// Do a step of the companion mode. Give a message for the person.
    pub fn act(&mut self, action: AgentAction, controller: &mut Controller) -> Option<Notice> {
        let info = |text: String| Notice {
            kind: NoticeKind::Info,
            text,
        };
        let result = match action {
            AgentAction::Submit => {
                let text = self.form.text.trim().to_owned();
                if text.is_empty() {
                    return Some(Notice {
                        kind: NoticeKind::Error,
                        text: "Write the task first.".into(),
                    });
                }
                let template = self.form.template.map(|i| TEMPLATES[i].name);
                let id = self.agent.companion_mut().ask(
                    controller,
                    &text,
                    template,
                    self.form.level,
                    Scope::project(),
                );
                self.form.text.clear();
                self.form.template = None;
                self.agent.tick(controller);
                let waits = if self.agent.connected() || self.agent.companion().agent_waits() {
                    "The agent takes it."
                } else {
                    "It waits until an agent connects."
                };
                Ok(format!("Task {id} is in the queue. {waits}"))
            }
            AgentAction::Stop(id) => Ok(self.agent.companion_mut().stop(controller, id)),
            AgentAction::Listen(side) => self
                .agent
                .companion_mut()
                .listen(controller, side)
                .map(|()| String::new()),
            AgentAction::Keep => self.agent.companion_mut().keep(controller),
            AgentAction::ThrowAway => self.agent.companion_mut().throw_away(controller),
        };
        match result {
            Ok(text) if text.is_empty() => None,
            Ok(text) => Some(info(text)),
            Err(text) => Some(Notice {
                kind: NoticeKind::Error,
                text,
            }),
        }
    }

    /// Start, stop or restart the server for the settings. A failed start
    /// is not tried again until the port or the token changes.
    pub fn sync(&mut self, ctx: &egui::Context, settings: &Settings) {
        self.agent.set_allowed(settings.agent_paths.clone());
        let Some(key) = settings.agent_server.then(|| ServerKey {
            port: settings.agent_port,
            token: settings.agent_token.clone(),
        }) else {
            self.running = None;
            self.failed = None;
            return;
        };
        let current = self.running.as_ref().map(|r| &r.key);
        let failed = self.failed.as_ref().map(|(k, _)| k);
        if current == Some(&key) || failed == Some(&key) {
            return;
        }
        // The old server must free its port before a new one starts.
        self.running = None;
        let (sender, calls) = mpsc::channel();
        let repaint = ctx.clone();
        let server = SounderServer::new(sender, Arc::new(move || repaint.request_repaint()));
        match HttpServer::start(key.port, &key.token, server) {
            Ok(http) => {
                tracing::info!(port = http.port(), "MCP server on 127.0.0.1");
                self.running = Some(Running {
                    key,
                    calls,
                    _http: http,
                });
                self.failed = None;
            }
            Err(error) => self.failed = Some((key, error)),
        }
    }

    /// The text for the settings: the state of the server, and if it is an error.
    pub fn state_text(&self) -> (bool, String) {
        match (&self.running, &self.failed) {
            (Some(running), _) => (
                false,
                format!("Runs on http://127.0.0.1:{}/mcp", running.key.port),
            ),
            (None, Some((_, error))) => (true, error.clone()),
            (None, None) => (false, "Off".into()),
        }
    }

    /// Run the waiting tool calls.
    pub fn poll(&mut self, ctx: &egui::Context, controller: &mut Controller) -> Polled {
        let mut polled = Polled::default();
        super::ui_driver::check_waiting(ctx, |tool| self.agent.check_window_call(tool));
        let Some(running) = &self.running else {
            return polled;
        };
        self.agent.tick(controller);
        if self.agent.companion().agent_waits() {
            // A waiting `task_next` must end at its time even when nothing moves.
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        let calls: Vec<Call> = running.calls.try_iter().collect();
        for call in calls {
            let done = self.run_call(ctx, controller, call);
            polled.notices.extend(done.notices);
            polled.view = done.view.or(polled.view);
        }
        polled
    }

    /// The checks of the agent, for what an agent does with the window tools.
    pub(super) fn agent(&self) -> &Agent {
        &self.agent
    }

    /// Run one tool call, or start it in the window.
    pub(super) fn run_call(
        &mut self,
        ctx: &egui::Context,
        controller: &mut Controller,
        call: Call,
    ) -> Polled {
        let handled = self.agent.handle(controller, call);
        let mut view = None;
        if let Some(call) = handled.window_call {
            if call.tool == "screenshot" {
                view = screenshot(ctx, call);
            } else {
                super::ui_driver::start(ctx, call);
            }
        }
        Polled {
            notices: handled.notices,
            view,
        }
    }

    /// Show the agent in the status bar while the server runs: "● Agent · 3
    /// calls". The text is bright for a second after each call. A click opens
    /// the agent panel.
    pub fn status(&mut self, ui: &mut Ui) {
        if self.running.is_none() {
            return;
        }
        line_light::separator(ui);
        let calls = self.agent.calls();
        let since = self.agent.last_call().map(|at| at.elapsed());
        let text = if self.agent.paused() {
            "Agent: paused".to_owned()
        } else if self.agent.connected() {
            // The client name is in the panel: the status bar has little room.
            format!(
                "● Agent · {calls} {}",
                if calls == 1 { "call" } else { "calls" }
            )
        } else {
            "Agent: waiting".to_owned()
        };
        let color = match since {
            _ if self.agent.paused() => super::theme::Palette::of_ui(ui).warning,
            Some(since) if since < BLINK => {
                ui.ctx().request_repaint_after(BLINK - since);
                ui.visuals().strong_text_color()
            }
            _ if self.agent.connected() => super::theme::Palette::of_ui(ui).ok,
            _ => ui.visuals().weak_text_color(),
        };
        let renders = self.agent.renders_running();
        if renders > 0 {
            super::status_spinner(ui);
            ui.label(format!("Agent renders… {renders}")).hint(
                "An agent renders a copy of the project on a thread with a low priority. \
                 Your playback does not wait for it.",
            );
            // The render ends on its thread: look again soon.
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
        if ui
            .selectable_label(self.show_panel, egui::RichText::new(text).color(color))
            .hint("An AI agent uses Sounder through the MCP server. Click to see its last actions (Ctrl+Shift+G).")
            .clicked()
        {
            self.show_panel = !self.show_panel;
        }
    }

    /// Show the agent panel at the right side if it is open. `in_tab` tells
    /// that the agent tab is open: the panel then shows only there.
    pub fn panel(
        &mut self,
        ui: &mut Ui,
        controller: &Controller,
        in_tab: bool,
        actions: &mut Vec<Action>,
    ) {
        if !self.show_panel || in_tab {
            return;
        }
        let panel = egui::Panel::right("agent")
            .resizable(true)
            .default_size(300.0);
        line_light::show_sized_panel(panel, ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Agent");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("✕").hint("Close (Ctrl+Shift+G)").clicked() {
                        self.show_panel = false;
                    }
                    if ui
                        .small_button("Open as a tab")
                        .hint(
                            "Show the agent panel as a tab next to Session, Arrangement and Mixer",
                        )
                        .clicked()
                    {
                        actions.push(ShowAction::Tab(crate::settings::ViewTab::Agent).into());
                    }
                });
            });
            self.body(ui, controller, actions);
        });
    }

    /// Show the content of the agent panel: the connection, the pause switch,
    /// the tasks, the "Ask the agent" form and the log. The agent tab shows
    /// it in the central area. The window tools of an agent cannot use it.
    pub fn body(&mut self, ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
        super::ui_driver::person_only(ui, |ui| self.content(ui, controller, actions));
    }

    fn content(&mut self, ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
        ui.label(self.connection_text());
        let mut paused = self.agent.paused();
        if ui
            .checkbox(&mut paused, "Pause agent")
            .hint("Block new tool calls. The agent gets a message that you paused it.")
            .changed()
        {
            self.agent.set_paused(paused);
        }
        line_light::separator(ui);
        // The panel can be short above the detail area: one scroll
        // area holds the form, the tasks and the log.
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.connection_help(ui);
                self.task_list(ui, controller, actions);
                line_light::separator(ui);
                self.ask_form(ui, actions);
                line_light::separator(ui);
                ui.weak("The last 20 tool calls, the newest first. \"Undo to here\" puts back the project before the call.");
                let mut empty = true;
                for line in self.agent.log().collect::<Vec<_>>().into_iter().rev() {
                    empty = false;
                    log_line(ui, line, controller, actions);
                }
                if empty {
                    ui.weak("No calls yet.");
                }
            });
        // The times in the panel count up.
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }

    /// Tell the person how to connect an agent when none is connected.
    fn connection_help(&self, ui: &mut Ui) {
        let Some(running) = &self.running else {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "The MCP server is off. Turn on \"Allow MCP connections\" in Settings → Agents, then start an agent. Your tasks wait in the queue.",
            );
            return;
        };
        if self.agent.companion().agent_waits() {
            ui.colored_label(
                super::theme::Palette::of_ui(ui).ok,
                "The agent waits for your task.",
            );
        } else if !self.agent.connected() {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!(
                    "No agent is connected. Start an agent with the MCP server: http://127.0.0.1:{}/mcp with the header \"Authorization: Bearer <token>\" (the token is in Settings → Agents). Tell it to call task_next. Your tasks wait until it takes them.",
                    running.key.port
                ),
            );
        }
    }

    /// The "Ask the agent" form: a template, the text, the scope and the level.
    fn ask_form(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        ui.strong("Ask the agent");
        ui.horizontal(|ui| {
            ui.label("Task");
            let selected = self
                .form
                .template
                .map_or("Your own text", |i| TEMPLATES[i].name);
            egui::ComboBox::from_id_salt("agent template")
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    for (i, template) in TEMPLATES.iter().enumerate() {
                        if ui
                            .selectable_label(self.form.template == Some(i), template.name)
                            .clicked()
                        {
                            self.form.template = Some(i);
                            self.form.text = template.text.into();
                            self.form.level = template.level;
                        }
                    }
                });
        });
        let label = ui.label("What to do");
        let field = ui
            .add(
                egui::TextEdit::multiline(&mut self.form.text)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .hint_text("For example: master the song to -14 LUFS."),
            )
            .labelled_by(label.id);
        // The window tools of agents find the field by its name.
        ui.ctx().accesskit_node_builder(field.id, |node| {
            node.set_label("What to do");
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("Scope:");
            ui.strong(Scope::project().label).hint(
                "The agent can change the whole project. Name the track, the clip or the device in the text.",
            );
        });
        ui.horizontal(|ui| {
            for (level, hint) in [
                (Level::ReadOnly, "The agent answers with a report and pictures. It changes nothing."),
                (Level::Suggest, "The agent makes a proposal. You listen to A and B, then keep it or throw it away."),
                (Level::Apply, "The edits of the agent stay. They are one undo step."),
            ] {
                ui.radio_value(&mut self.form.level, level, level.name()).hint(hint);
            }
        });
        let empty = self.form.text.trim().is_empty();
        if ui
            .add_enabled(!empty, egui::Button::new("Ask"))
            .why("Ask: write the task first")
            .hint("Put the task in the queue for the agent")
            .clicked()
        {
            actions.push(Action::Window(WindowAction::Agent(AgentAction::Submit)));
        }
    }

    /// The tasks of this session, the newest first, with their progress,
    /// their reports and a "Stop" button.
    fn task_list(&mut self, ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
        let path = controller.project_path().map(std::path::Path::to_path_buf);
        if self.history.as_ref().is_none_or(|(p, _)| *p != path) {
            self.history = Some((path.clone(), companion::read_history(controller).len()));
        }
        let tasks: Vec<Task> = self.agent.companion().tasks().to_vec();
        if tasks.is_empty() {
            ui.weak("No tasks yet.");
        }
        for task in tasks.iter().rev() {
            self.task_box(ui, task, actions);
        }
        if let Some((_, count)) = &self.history
            && *count > 0
        {
            ui.weak(format!(
                "{count} finished tasks of this project are in Agent/{}.",
                companion::HISTORY_FILE
            ));
        }
    }

    /// One task of the list.
    fn task_box(&mut self, ui: &mut Ui, task: &Task, actions: &mut Vec<Action>) {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let state = match task.state {
                    TaskState::Waiting => "waits",
                    TaskState::Running => "runs",
                    TaskState::Done => "done",
                    TaskState::Stopped => "stopped",
                };
                ui.strong(format!("Task {} · {state}", task.id));
                ui.weak(format!("{} · {}", task.level.name(), task.scope.label));
                if matches!(task.state, TaskState::Waiting | TaskState::Running)
                    && ui
                        .small_button("Stop")
                        .hint("Stop the task and undo the edits of the agent for it")
                        .clicked()
                {
                    actions.push(Action::Window(WindowAction::Agent(AgentAction::Stop(
                        task.id,
                    ))));
                }
            });
            ui.label(&task.text);
            for line in task.progress.iter().rev().take(3).rev() {
                ui.weak(format!("· {line}"));
            }
            if let Some(report) = &task.report {
                ui.label(egui::RichText::new(&report.text).italics());
                for (name, value) in &report.numbers {
                    ui.monospace(format!("{name}: {value}"));
                }
                ui.horizontal_wrapped(|ui| {
                    for picture in &report.pictures {
                        self.thumbnail(ui, picture);
                    }
                });
            }
        });
    }

    /// Show a picture of a report as a small image, loaded once.
    fn thumbnail(&mut self, ui: &mut Ui, path: &std::path::Path) {
        let ctx = ui.ctx().clone();
        let texture = self
            .pictures
            .entry(path.to_path_buf())
            .or_insert_with(|| load_png(&ctx, path));
        match texture {
            Some(texture) => {
                let size = texture.resolution_vec2();
                let scale = (260.0 / size.x).min(1.0);
                ui.image((texture.id(), size * scale))
                    .hint(path.display().to_string());
            }
            None => {
                ui.weak(path.display().to_string());
            }
        }
    }

    /// Show the proposal bar above the views while a proposal is open: the
    /// task, "A Original", "B Proposal", "Keep" and "Throw away".
    pub fn proposal_bar(&self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let Some(proposal) = self.agent.companion().proposal() else {
            return;
        };
        let text = self
            .agent
            .companion()
            .task(proposal.task)
            .map(|t| t.text.clone())
            .unwrap_or_default();
        let done = self
            .agent
            .companion()
            .task(proposal.task)
            .is_some_and(|t| t.state == TaskState::Done);
        line_light::show_panel(egui::Panel::top("agent proposal"), ui, |ui| {
            super::ui_driver::person_only(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(MARK_COLOR, "●");
                    ui.strong(format!("Agent proposal (task {})", proposal.task));
                    ui.label(&text).hint(&text);
                    if !proposal.changes.is_empty() {
                        ui.label(format!("{} synth changes", proposal.changes.len()))
                            .hint(proposal.changes.join("\n"));
                    }
                    if !done {
                        ui.weak("The agent still works.");
                    }
                    line_light::separator(ui);
                    for (side, label, hint) in [
                        (
                            Side::Original,
                            "A Original",
                            "Play the project before the proposal",
                        ),
                        (
                            Side::Proposal,
                            "B Proposal",
                            "Play the proposal of the agent",
                        ),
                    ] {
                        if ui
                            .add_enabled(
                                proposal.has_edits,
                                egui::Button::selectable(proposal.side == side, label),
                            )
                            .why("A and B: the agent made no edit yet")
                            .hint(format!("{hint}. It switches while the transport plays."))
                            .clicked()
                        {
                            actions.push(Action::Window(WindowAction::Agent(AgentAction::Listen(
                                side,
                            ))));
                        }
                    }
                    if ui
                        .button("Keep")
                        .hint("Keep the proposal. It is one undo step.")
                        .clicked()
                    {
                        actions.push(Action::Window(WindowAction::Agent(AgentAction::Keep)));
                    }
                    if ui
                        .button("Throw away")
                        .hint("Remove the proposal: the project is as before it")
                        .clicked()
                    {
                        actions.push(Action::Window(WindowAction::Agent(AgentAction::ThrowAway)));
                    }
                })
            });
        });
    }

    /// The connection line of the panel.
    fn connection_text(&self) -> String {
        if self.running.is_none() {
            return "The server is off. Turn it on in Settings → Agents.".into();
        }
        let client = self.agent.client().unwrap_or("An agent");
        match self.agent.last_call() {
            Some(at) if self.agent.connected() => {
                format!("{client} is connected. Last call {}.", ago(at))
            }
            Some(at) => format!(
                "{client} made no call for {}.",
                ago(at).trim_end_matches(" ago")
            ),
            None => "Waiting for an agent.".into(),
        }
    }
}

/// The time that the status text stays bright after a call.
const BLINK: Duration = Duration::from_secs(1);

/// Show one line of the agent log with its "Undo to here" button.
fn log_line(ui: &mut Ui, line: &LogLine, controller: &Controller, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.weak(ago(line.at));
        if line.failed {
            ui.colored_label(ui.visuals().error_fg_color, &line.tool)
                .hint(&line.result);
        } else {
            ui.label(&line.tool);
        }
        if let Some(mark) = line.undo_mark {
            let steps = controller.history_steps_to(mark);
            if ui
                .add_enabled(
                    steps.is_some_and(|s| s > 0),
                    egui::Button::new("Undo to here").small(),
                )
                .hint(undo_hint(steps))
                .clicked()
                && let Some(steps) = steps
            {
                actions.push(HistoryAction::Step(-(steps as i32)).into());
            }
        }
    });
}

/// The hint of "Undo to here" for `steps` undo steps, or `None` if the
/// undo history no longer has the state before the call.
fn undo_hint(steps: Option<usize>) -> String {
    let Some(steps) = steps else {
        return format!(
            "The undo history no longer has the project before this call (it keeps {} steps, and a new or opened project clears it).",
            sounder_model::MAX_UNDO_STEPS
        );
    };
    match steps {
        0 => "The project is already before this call.".into(),
        1 => "Undo this call.".into(),
        n => format!("Undo this call and the {} steps after it.", n - 1),
    }
}

/// Give the time since `at` for people: "5 s ago", "3 min ago".
fn ago(at: Instant) -> String {
    let seconds = at.elapsed().as_secs();
    if seconds < 60 {
        format!("{seconds} s ago")
    } else {
        format!("{} min ago", seconds / 60)
    }
}

/// Take a screenshot for a call and give the view that it asks for.
fn screenshot(ctx: &egui::Context, call: Call) -> Option<View> {
    let args: Result<ScreenshotArgs, _> =
        serde_json::from_value(serde_json::Value::Object(call.args));
    let view = match args.as_ref().map(|a| a.view.as_deref()) {
        Ok(None) => None,
        Ok(Some("session")) => Some(View::Session),
        Ok(Some("arrangement")) => Some(View::Arrangement),
        Ok(Some("mixer")) => Some(View::Mixer),
        Ok(Some(other)) => {
            // The agent is gone if the receiver is gone: no answer is needed.
            let _ = call.reply.send(Answer::Error(format!(
                "`{other}` is not a view. Use session, arrangement or mixer."
            )));
            return None;
        }
        Err(error) => {
            let _ = call
                .reply
                .send(Answer::Error(format!("Incorrect input: {error}")));
            return None;
        }
    };
    let reply = call.reply;
    ctx.request_screenshot(move |image| {
        let answer =
            super::screenshot::encode_png(&image).map_or_else(Answer::Error, Answer::Image);
        // The agent is gone if the receiver is gone: no answer is needed.
        let _ = reply.send(answer);
    });
    ctx.request_repaint();
    view
}

/// Load a PNG file as a texture, or `None` if it cannot be read.
fn load_png(ctx: &egui::Context, path: &std::path::Path) -> Option<egui::TextureHandle> {
    let file = std::fs::File::open(path).ok()?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buffer).ok()?;
    let pixels = &buffer[..info.buffer_size()];
    let size = [info.width as usize, info.height as usize];
    let image = match info.color_type {
        png::ColorType::Rgba => egui::ColorImage::from_rgba_unmultiplied(size, pixels),
        png::ColorType::Rgb => egui::ColorImage::from_rgb(size, pixels),
        _ => return None,
    };
    Some(ctx.load_texture(
        path.display().to_string(),
        image,
        egui::TextureOptions::LINEAR,
    ))
}
