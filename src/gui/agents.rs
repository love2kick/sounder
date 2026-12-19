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
use super::actions::Action;
use super::info::Hint;
use crate::controller::{Controller, Notice};
use crate::mcp::agent::{Agent, LogLine};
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
        let Some(running) = &self.running else {
            return polled;
        };
        let calls: Vec<Call> = running.calls.try_iter().collect();
        for call in calls {
            let handled = self.agent.handle(controller, call);
            polled.notices.extend(handled.notices);
            if let Some(call) = handled.window_call {
                if call.tool == "screenshot" {
                    polled.view = screenshot(ctx, call).or(polled.view);
                } else {
                    super::ui_driver::start(ctx, call);
                }
            }
        }
        polled
    }

    /// Show the agent in the status bar while the server runs: "● Agent · 3
    /// calls". The text is bright for a second after each call. A click opens
    /// the agent panel.
    pub fn status(&mut self, ui: &mut Ui) {
        if self.running.is_none() {
            return;
        }
        ui.separator();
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
            _ if self.agent.paused() => Color32::from_rgb(230, 180, 60),
            Some(since) if since < BLINK => {
                ui.ctx().request_repaint_after(BLINK - since);
                Color32::WHITE
            }
            _ if self.agent.connected() => Color32::LIGHT_GREEN,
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

    /// Show the agent panel at the right side if it is open.
    pub fn panel(&mut self, ui: &mut Ui, controller: &Controller, actions: &mut Vec<Action>) {
        if !self.show_panel {
            return;
        }
        egui::Panel::right("agent")
            .resizable(true)
            .default_size(300.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Agent");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("✕").hint("Close (Ctrl+Shift+G)").clicked() {
                            self.show_panel = false;
                        }
                    });
                });
                ui.label(self.connection_text());
                let mut paused = self.agent.paused();
                if ui
                    .checkbox(&mut paused, "Pause agent")
                    .hint("Block new tool calls. The agent gets a message that you paused it.")
                    .changed()
                {
                    self.agent.set_paused(paused);
                }
                ui.separator();
                ui.weak("The last 20 tool calls, the newest first. \"Undo to here\" puts back the project before the call.");
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let mut empty = true;
                    for line in self.agent.log().collect::<Vec<_>>().into_iter().rev() {
                        empty = false;
                        log_line(ui, line, controller, actions);
                    }
                    if empty {
                        ui.weak("No calls yet.");
                    }
                });
            });
        if self.show_panel {
            // The times in the panel count up.
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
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
                actions.push(Action::StepHistory(-(steps as i32)));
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
