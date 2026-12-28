//! The `--mcp` mode: Sounder without a window, an MCP server on the standard
//! input and output.
//!
//! The MCP messages need the standard output for themselves. The log of
//! Sounder goes to the standard error, and the `console` tool keeps the
//! answers of its commands with `console_out::capture`. On Unix the mode also
//! moves the real standard output to a new file descriptor for the messages,
//! and puts a pipe in its place. A reader thread copies each line of the pipe
//! to the standard error (the log of the agent client). So no `println!` of
//! Sounder or of a plugin can break the protocol.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use super::agent::Agent;
use super::paths::Roots;
use super::server::{SounderServer, serve_stdio};
use crate::controller::Controller;

/// The time between two runs of the control loop.
const TICK: Duration = Duration::from_millis(20);

/// Run the MCP server until the client closes the standard input.
///
/// # Errors
///
/// Gives a message if the standard output cannot be moved or the server
/// cannot start.
pub fn run(mut controller: Controller, roots: Roots) -> anyhow::Result<()> {
    let (calls, receiver) = mpsc::channel();
    let server = SounderServer::new(calls, std::sync::Arc::new(|| {}));
    let server_thread = start_server(server)?;
    let mut agent = Agent::new(roots).without_person();
    tracing::info!("MCP server ready on the standard input and output");
    loop {
        match receiver.recv_timeout(TICK) {
            Ok(call) => {
                if let Some(call) = agent.handle(&mut controller, call).window_call {
                    // The agent is gone if the receiver is gone: no answer is needed.
                    let _ = call.reply.send(super::Answer::Error(format!(
                        "Sounder runs without a window: `{}` needs the window.",
                        call.tool
                    )));
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        // On macOS, plugins do a part of their work in the run loop of the main thread.
        #[cfg(target_os = "macos")]
        sounder_plugin::pump_messages();
        agent.tick(&controller);
        controller.tick();
    }
    // The client can close the session right after an export or a render:
    // they end first and leave no temporary file (D104).
    controller.wait_export(false);
    while agent.renders_running() > 0 {
        thread::sleep(TICK);
    }
    controller.shutdown();
    crate::mcp::ears::clear_cache();
    match server_thread.join() {
        Ok(result) => result.map_err(anyhow::Error::msg),
        Err(_) => anyhow::bail!("The MCP thread stopped with a panic."),
    }
}

/// Start the thread of the MCP server on the moved standard output.
#[cfg(unix)]
fn start_server(server: SounderServer) -> std::io::Result<JoinHandle<Result<(), String>>> {
    let protocol = tokio::fs::File::from_std(pipe::redirect_stdout()?);
    thread::Builder::new()
        .name("sounder-mcp".into())
        .spawn(move || serve_stdio(server, tokio::io::stdin(), protocol))
}

/// Start the thread of the MCP server on the standard output.
///
/// This system has no `dup2` path: a plugin that prints to the standard
/// output can break the protocol.
#[cfg(not(unix))]
fn start_server(server: SounderServer) -> std::io::Result<JoinHandle<Result<(), String>>> {
    thread::Builder::new()
        .name("sounder-mcp".into())
        .spawn(move || serve_stdio(server, tokio::io::stdin(), tokio::io::stdout()))
}

#[cfg(unix)]
mod pipe {
    use std::fs::File;
    use std::io::{self, BufRead, BufReader, Write};
    use std::os::fd::FromRawFd;
    use std::thread;

    /// Move the standard output to a new file for the MCP messages, and put a
    /// pipe in its place. A thread copies the lines of the pipe to the
    /// standard error. Give the file for the messages.
    ///
    /// # Errors
    ///
    /// Gives an error if a file descriptor call fails.
    pub fn redirect_stdout() -> io::Result<File> {
        io::stdout().flush()?;
        // SAFETY: `dup` has no memory effects. File descriptor 1 is open in a
        // normal process, and a failure gives -1, which is checked.
        let protocol = unsafe { libc::dup(1) };
        if protocol < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut fds = [0; 2];
        // SAFETY: `fds` has room for the two descriptors that `pipe` writes.
        if unsafe { libc::pipe(fds.as_mut_ptr()) } < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fds[1]` is the open write end of the new pipe. `dup2`
        // replaces descriptor 1, and the copy in `protocol` keeps the real output.
        if unsafe { libc::dup2(fds[1], 1) } < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: descriptor 1 now holds the write end, so the old number is
        // not needed. Nothing else owns it.
        unsafe { libc::close(fds[1]) };
        // SAFETY: `fds[0]` and `protocol` are open descriptors that nothing
        // else owns. Each `File` takes the ownership of one of them.
        let (reader, protocol) =
            unsafe { (File::from_raw_fd(fds[0]), File::from_raw_fd(protocol)) };
        thread::Builder::new()
            .name("sounder-stdout".into())
            .spawn(move || {
                for line in BufReader::new(reader).lines().map_while(Result::ok) {
                    eprintln!("{line}");
                }
            })?;
        Ok(protocol)
    }
}
