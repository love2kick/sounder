//! The `--mcp` mode: Sounder without a window, an MCP server on the standard
//! input and output.
//!
//! The MCP messages need the standard output for themselves. At the start the
//! mode moves the real standard output to a new file descriptor for the
//! messages, and puts a pipe in its place. A reader thread copies each line of
//! the pipe to the standard error (the log of the agent client) and keeps it
//! for the answer of the `console` tool. So no `println!` of Sounder can break
//! the protocol.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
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
#[cfg(unix)]
pub fn run(mut controller: Controller, roots: Roots) -> anyhow::Result<()> {
    let (protocol, output) = pipe::redirect_stdout()?;
    let (calls, receiver) = mpsc::channel();
    let server = SounderServer::new(calls, std::sync::Arc::new(|| {}));
    let protocol = tokio::fs::File::from_std(protocol);
    let server_thread = thread::Builder::new()
        .name("sounder-mcp".into())
        .spawn(move || serve_stdio(server, tokio::io::stdin(), protocol))?;
    let mut agent = Agent::new(roots, Some(Box::new(output)));
    tracing::info!("MCP server ready on the standard input and output");
    loop {
        match receiver.recv_timeout(TICK) {
            Ok(call) => {
                if let Some(call) = agent.handle(&mut controller, call).window_call {
                    // The agent is gone if the receiver is gone: no answer is needed.
                    let _ = call.reply.send(super::Answer::Error(
                        "Sounder runs without a window: no screenshot.".into(),
                    ));
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        controller.tick();
    }
    controller.shutdown();
    match server_thread.join() {
        Ok(result) => result.map_err(anyhow::Error::msg),
        Err(_) => anyhow::bail!("The MCP thread stopped with a panic."),
    }
}

/// Run the MCP server. Only Unix systems have this mode.
///
/// # Errors
///
/// Always gives an error: use the server in the window.
#[cfg(not(unix))]
pub fn run(_controller: Controller, _roots: Roots) -> anyhow::Result<()> {
    anyhow::bail!(
        "`--mcp` needs a Unix system. Use Settings > Agents > Allow MCP connections in the window."
    )
}

#[cfg(unix)]
mod pipe {
    use std::fs::File;
    use std::io::{self, BufRead, BufReader, Write};
    use std::os::fd::FromRawFd;
    use std::sync::mpsc::{self, Receiver};
    use std::thread;
    use std::time::{Duration, Instant};

    use crate::mcp::agent::ConsoleOutput;

    /// The line that ends the output of one console command.
    const END_MARK: &str = "\u{1}sounder-console-end\u{1}";

    /// The longest wait for the output of a console command.
    const WAIT: Duration = Duration::from_secs(2);

    /// The lines that Sounder prints, from the pipe on the standard output.
    pub struct PipeOutput {
        lines: Receiver<String>,
    }

    impl ConsoleOutput for PipeOutput {
        fn collect(&self, run: &mut dyn FnMut()) -> String {
            // Lines from before the command (for example logs of the engine) do not belong to it.
            while self.lines.try_recv().is_ok() {}
            run();
            println!("{END_MARK}");
            // A failed flush loses only the output of this command.
            let _ = io::stdout().flush();
            let deadline = Instant::now() + WAIT;
            let mut text = String::new();
            while let Some(left) = deadline.checked_duration_since(Instant::now()) {
                match self.lines.recv_timeout(left) {
                    Ok(line) if line == END_MARK => break,
                    Ok(line) => {
                        text.push_str(&line);
                        text.push('\n');
                    }
                    Err(_) => break,
                }
            }
            text
        }
    }

    /// Move the standard output to a new file for the MCP messages, and put a
    /// pipe in its place. Give the file and the lines of the pipe.
    ///
    /// # Errors
    ///
    /// Gives an error if a file descriptor call fails.
    pub fn redirect_stdout() -> io::Result<(File, PipeOutput)> {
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
        let (sender, lines) = mpsc::channel();
        thread::Builder::new()
            .name("sounder-stdout".into())
            .spawn(move || {
                for line in BufReader::new(reader).lines().map_while(Result::ok) {
                    if line != END_MARK {
                        eprintln!("{line}");
                    }
                    if sender.send(line).is_err() {
                        break;
                    }
                }
            })?;
        Ok((protocol, PipeOutput { lines }))
    }
}
