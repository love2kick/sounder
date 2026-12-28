//! The tool `console`: a console line of an agent, with the checks of its paths and of the
//! transport.

use serde_json::{Map, Value, json};

use super::{Agent, PERSON_PLAYS};
use crate::console::{self, Access, ConsoleCommand, ProjectCommand};
use crate::controller::Controller;

impl Agent {
    /// Run a console line. Paths must be in the allowed folders. No plugin scan.
    pub(super) fn console(&mut self, c: &mut Controller, line: &str) -> Result<Value, String> {
        let Some(command) = self.console_command(c, line)? else {
            return Ok(json!(""));
        };
        let (result, printed) = crate::console_out::capture(|| command.run(c));
        result.map(|()| json!(printed.trim_end()))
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
            // The command runs with the checked paths: a relative path must not
            // resolve against the working folder of the process.
            Access::Paths(paths) => {
                for path in paths {
                    *path = self.path(c, &path.to_string_lossy())?;
                }
            }
        }
        Ok(Some(command))
    }
}

/// Tell if a tool call is a console `export`: it runs on a worker thread
/// and answers when the file is done.
pub(super) fn is_console_export(tool: &str, args: &Map<String, Value>) -> bool {
    tool == "console"
        && args
            .get("line")
            .and_then(Value::as_str)
            .is_some_and(|line| {
                let command = console::parse(line);
                matches!(
                    command,
                    Ok(Some(ConsoleCommand::Project(ProjectCommand::Export(_))))
                )
            })
}
