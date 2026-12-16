//! The window side of the MCP server: start and stop, the agent log and screenshots.
//!
//! Settings → Agents turns the server on. Each frame [`AgentsUi::poll`] runs
//! the tool calls on the UI thread, which owns the controller. The status bar
//! shows "Agent" while an agent works, and a click opens the log of its last
//! actions.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use eframe::egui::{self, Color32, Ui};

use super::View;
use super::info::Hint;
use crate::controller::{Controller, Notice};
use crate::mcp::agent::Agent;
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
    /// Tells if the agent log window is open.
    pub show_log: bool,
}

/// What the window must do after the calls of one frame.
#[derive(Default)]
pub struct Polled {
    /// The messages of the controller during the calls.
    pub notices: Vec<Notice>,
    /// The view that a screenshot asks for.
    pub view: Option<View>,
}

impl AgentsUi {
    /// Make the state for the allowed folders of the settings.
    pub fn new(settings: &Settings) -> Self {
        Self {
            agent: Agent::new(
                Roots {
                    allowed: settings.agent_paths.clone(),
                },
                None,
            ),
            running: None,
            failed: None,
            show_log: false,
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
                polled.view = screenshot(ctx, call).or(polled.view);
            }
        }
        polled
    }

    /// Show "Agent" in the status bar while an agent works. A click opens the log.
    pub fn status(&mut self, ui: &mut Ui) {
        if self.running.is_none() {
            return;
        }
        ui.separator();
        let (text, color) = if self.agent.connected() {
            ("● Agent", Color32::LIGHT_GREEN)
        } else {
            ("Agent: waiting", ui.visuals().weak_text_color())
        };
        if ui
            .selectable_label(self.show_log, egui::RichText::new(text).color(color))
            .hint("An AI agent uses Sounder through the MCP server. Click to see its last actions.")
            .clicked()
        {
            self.show_log = !self.show_log;
        }
    }

    /// Show the window with the last actions of the agent.
    pub fn log_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_log;
        egui::Window::new("Agent")
            .open(&mut open)
            .default_width(360.0)
            .show(ctx, |ui| {
                ui.weak("The last 20 tool calls, the newest last. Each change is one undo step \"Agent: …\".");
                ui.separator();
                let mut empty = true;
                for line in self.agent.log() {
                    empty = false;
                    if line.failed {
                        ui.colored_label(ui.visuals().error_fg_color, format!("{}: {}", line.tool, line.result));
                    } else {
                        ui.label(&line.tool);
                    }
                }
                if empty {
                    ui.weak("No calls yet.");
                }
            });
        self.show_log = open;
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
