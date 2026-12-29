//! The tool `console`: a console line of an agent, with the checks of its paths and of the
//! transport.

use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::{Agent, PERSON_PLAYS, Started};
use crate::console::{self, Access, BrowserFolders, ConsoleCommand, ProjectCommand};
use crate::controller::{Controller, packed_text, unpacked_text};
use crate::mcp::args::input;
use crate::mcp::ears;
use crate::mcp::tools::console::ConsoleArgs;
use crate::project_io::{ExportProgress, ExportRequest, PackRequest, unpack};

impl Agent {
    /// Run a console line. Paths must be in the allowed folders. No plugin scan. `export`,
    /// `pack` and `unpack` give a task for a worker thread: the answer comes when the file is done.
    pub(super) fn console(
        &mut self,
        c: &mut Controller,
        args: Map<String, Value>,
        progress: Arc<ExportProgress>,
    ) -> Result<Started, String> {
        let line = input::<ConsoleArgs>(args)?.line;
        match self.console_command(c, &line)? {
            None => Ok(Started::Answer(json!(""))),
            Some(ConsoleCommand::Project(ProjectCommand::Export(request))) => {
                export(c, request, progress).map(Started::Task)
            }
            Some(ConsoleCommand::Project(ProjectCommand::Pack(path, skip_missing))) => {
                let request = PackRequest {
                    path,
                    skip_missing,
                    replace: false,
                };
                let pack = c.pack_task(request, progress);
                Ok(Started::Task(Box::new(move || {
                    Ok((json!(packed_text(&pack()?)), ears::Pictures::new()))
                })))
            }
            Some(ConsoleCommand::Project(ProjectCommand::Unpack(path))) => {
                Ok(Started::Task(Box::new(move || {
                    let folder = path.parent().unwrap_or(&path);
                    let unpacked = unpack(&path, folder, &progress)?;
                    Ok((json!(unpacked_text(&unpacked)), ears::Pictures::new()))
                })))
            }
            Some(command) => {
                let (result, printed) = crate::console_out::capture(|| command.run(c));
                result.map(|()| Started::Answer(json!(printed.trim_end())))
            }
        }
    }

    /// Run a console line that an agent typed in the window, with the same checks as the
    /// tool `console`. Give the printed answer.
    ///
    /// # Errors
    ///
    /// Gives the message of a refused line or of a command that failed.
    pub fn run_window_line(&self, c: &mut Controller, line: &str) -> Result<String, String> {
        let Some(command) = self.console_command(c, line)? else {
            return Ok(String::new());
        };
        let (result, printed) = crate::console_out::capture(|| command.run(c));
        result.map(|()| printed)
    }

    /// Read a console line for an agent. Give `None` for an empty line.
    ///
    /// # Errors
    ///
    /// Gives a message for a command that agents cannot use, or a path outside
    /// the allowed folders.
    pub(super) fn console_command(
        &self,
        c: &Controller,
        line: &str,
    ) -> Result<Option<ConsoleCommand>, String> {
        let Some(mut command) = console::parse(line)? else {
            return Ok(None);
        };
        match command.access() {
            Access::Free => {}
            Access::Transport => {
                if self.person && c.person_has_transport() {
                    return Err(PERSON_PLAYS.into());
                }
            }
            Access::Refused(reason) => return Err(reason.into()),
            Access::Browser(folders) => {
                *folders = BrowserFolders::Only(self.files.allowed().to_vec());
            }
            // The command runs with the checked paths: a relative path must not
            // resolve against the working folder of the process.
            Access::Paths(paths) => {
                for path in paths {
                    *path = self
                        .files
                        .path(c, &path.to_string_lossy().as_ref().into())?;
                }
            }
        }
        Ok(Some(command))
    }
}

/// Prepare the console command `export`.
fn export(
    c: &mut Controller,
    request: ExportRequest,
    progress: Arc<ExportProgress>,
) -> Result<ears::Task, String> {
    if let Some(parent) = request.path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Cannot make {}: {e}", parent.display()))?;
    }
    // The answer comes when the file is done (D104).
    let export = c.export_task(request, progress);
    Ok(Box::new(move || {
        let summary = export()?;
        let text = crate::controller::export_text(&summary);
        Ok((json!(text), ears::Pictures::new()))
    }))
}
