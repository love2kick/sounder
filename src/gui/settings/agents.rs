//! The tab "Agents" of the Settings window: the MCP server for AI agents.

use std::path::PathBuf;

use eframe::egui::{self, DragValue, RichText, Ui};

use super::SettingsUi;
use crate::gui::info::Hint;

impl SettingsUi {
    /// Show the MCP server for AI agents. A change applies and saves at once.
    pub(super) fn agent_section(&mut self, ui: &mut Ui, (error, state): &(bool, String)) {
        ui.strong("Agents");
        ui.weak(
            "AI agents (for example Claude Code) can use Sounder through the Model Context \
             Protocol (MCP). The server listens only on this computer and needs the token.",
        );
        let mut on = self.saved.agent_server;
        if ui
            .checkbox(&mut on, "Allow MCP connections")
            .hint("Start a server on 127.0.0.1. Agents can change and render the project.")
            .changed()
        {
            let token = if self.saved.agent_token.is_empty() {
                match crate::mcp::server::new_token() {
                    Ok(token) => token,
                    Err(error) => {
                        self.message = Some((true, error));
                        return;
                    }
                }
            } else {
                self.saved.agent_token.clone()
            };
            let result = self.update(|s| {
                s.agent_server = on;
                s.agent_token.clone_from(&token);
            });
            self.report(result);
        }
        let mut port = self.saved.agent_port;
        ui.horizontal(|ui| {
            ui.label("Port");
            if ui
                .add(DragValue::new(&mut port).range(1_024..=65_535))
                .changed()
            {
                let result = self.update(|s| s.agent_port = port);
                self.report(result);
            }
            let text = RichText::new(state);
            ui.label(if *error {
                text.color(crate::gui::theme::Palette::of_ui(ui).error)
            } else {
                text
            });
        });
        if self.saved.agent_token.is_empty() {
            return;
        }
        let config = format!(
            "claude mcp add --transport http sounder http://127.0.0.1:{}/mcp --header \"Authorization: Bearer {}\"",
            self.saved.agent_port, self.saved.agent_token
        );
        ui.horizontal(|ui| {
            if ui
                .button("Copy the command for Claude Code")
                .hint(
                    "Copy the command that connects Claude Code to this server. It has the token.",
                )
                .clicked()
            {
                ui.ctx().copy_text(config.clone());
            }
            if ui
                .button("New token")
                .hint("Make a new token. Agents with the old token cannot connect.")
                .clicked()
            {
                let result = crate::mcp::server::new_token()
                    .and_then(|token| self.update(|s| s.agent_token.clone_from(&token)));
                self.report(result);
            }
        });
        if ui
            .button("Test connection")
            .hint("Send a test request with the token to the server, like an agent does")
            .clicked()
        {
            self.message = Some(
                match crate::mcp::server::test_connection(
                    self.saved.agent_port,
                    &self.saved.agent_token,
                ) {
                    Ok(text) => (false, text),
                    Err(text) if !self.saved.agent_server => (
                        true,
                        format!("{text} Turn on \"Allow MCP connections\" first."),
                    ),
                    Err(text) => (true, text),
                },
            );
        }
        ui.weak("Agents can use files in the project folder, the Sounder data folder and these folders:");
        let mut remove = None;
        for (index, folder) in self.saved.agent_paths.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui
                    .small_button("✕")
                    .hint("Agents cannot use this folder")
                    .clicked()
                {
                    remove = Some(index);
                }
                ui.monospace(folder.display().to_string());
            });
        }
        if let Some(index) = remove {
            let result = self.update(|s| {
                s.agent_paths.remove(index);
            });
            self.report(result);
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.agent_folder_text)
                    .hint_text("Folder path for agents")
                    .desired_width(220.0),
            );
            if ui.button("Allow").clicked() && !self.agent_folder_text.trim().is_empty() {
                let path = PathBuf::from(self.agent_folder_text.trim());
                if path.is_dir() {
                    self.agent_folder_text.clear();
                    let result = self.update(|s| {
                        if !s.agent_paths.contains(&path) {
                            s.agent_paths.push(path.clone());
                        }
                    });
                    self.report(result);
                } else {
                    self.message = Some((true, format!("{} is not a folder.", path.display())));
                }
            }
            if ui
                .button("Allow the browser folders")
                .hint("Agents can also use the folders of the tab Folders.")
                .clicked()
            {
                let result = self.update(|s| {
                    for folder in &s.user_folders {
                        if !s.agent_paths.contains(folder) {
                            s.agent_paths.push(folder.clone());
                        }
                    }
                });
                self.report(result);
            }
        });
    }
}
