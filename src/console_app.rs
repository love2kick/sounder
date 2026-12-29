//! The console mode: reads text commands, calls the controller and prints the results.

use std::io::{BufRead, IsTerminal};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use crate::console;
use crate::controller::{Controller, NoticeKind};
use crate::stop_watch::{self, Stage};

/// The time between two runs of the control loop.
const TICK: Duration = Duration::from_millis(50);

/// The time between two runs of the control loop while a plugin window is open.
const WINDOW_TICK: Duration = Duration::from_millis(5);

/// The longest wait for the signal of a closed terminal after the end of its input.
const HANGUP_WAIT: Duration = Duration::from_millis(500);

/// Run the console until the user types `quit` or closes the console input.
pub fn run(mut controller: Controller) {
    let terminal = std::io::stdin().is_terminal();
    // The loop below looks for the stop in each tick.
    stop_watch::start(|| {});
    let lines = spawn_console_reader();
    say!("Type `help` to see the commands.");
    if let Some(autosave) = controller.recovery() {
        say!(
            "Sounder did not stop correctly. An autosave exists: {}. Type `recover` to open it, or `discard` to delete it.",
            autosave.display()
        );
    }
    let mut quit_warned = false;
    loop {
        if stop_watch::take_request() {
            stop_for_system(controller);
            return;
        }
        sounder_plugin::pump_messages();
        let tick = if controller.pump_plugin_windows().open {
            WINDOW_TICK
        } else {
            TICK
        };
        match lines.recv_timeout(tick) {
            Ok(line) => {
                if !handle_line(&mut controller, &line, &mut quit_warned) {
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if terminal && stop_watch::take_request_within(HANGUP_WAIT) {
                    stop_for_system(controller);
                    return;
                }
                break;
            }
        }
        controller.tick();
        print_notices(&mut controller);
    }
    // The console input can close right after `export`: the file is done first (D104).
    if controller.export_progress().is_some() {
        say!("Waiting for the export to end.");
        controller.wait_export(false);
        print_notices(&mut controller);
    }
    if controller.pack_progress().is_some() {
        say!("Waiting for the packed project.");
        controller.wait_pack(false);
        print_notices(&mut controller);
    }
    controller.shutdown();
}

/// Stop at the word of the system: write the autosave of unsaved changes. It prints
/// nothing, because the terminal can be gone.
fn stop_for_system(mut controller: Controller) {
    controller.autosave_now();
    stop_watch::reach(Stage::Saved);
    controller.shutdown();
    stop_watch::reach(Stage::Stopped);
}

fn print_notices(controller: &mut Controller) {
    for notice in controller.take_notices() {
        match notice.kind {
            NoticeKind::Info | NoticeKind::Log => say!("{}", notice.text),
            NoticeKind::Error => say!("Error: {}", notice.text),
        }
    }
}

/// Handle one console line. Give `false` if the user wants to stop.
fn handle_line(controller: &mut Controller, line: &str, quit_warned: &mut bool) -> bool {
    let command = match console::parse(line) {
        Ok(Some(command)) => command,
        Ok(None) => return true,
        Err(message) => {
            say!("{message}");
            return true;
        }
    };
    if command.is_quit() {
        if controller.is_dirty() && !*quit_warned {
            *quit_warned = true;
            say!(
                "The project has unsaved changes. Type `save`, or `quit` again to stop without a save."
            );
            return true;
        }
        return false;
    }
    if let Err(message) = command.run(controller) {
        say!("{message}");
    }
    true
}

/// Run one console line from the command palette of the window.
///
/// Gives the printed answer of the command (empty for most commands). The
/// notices of the controller show in the window.
///
/// # Errors
///
/// Gives the text of a parse error or of a failed command. `quit` is an
/// error: the window closes Sounder.
pub fn run_window_line(controller: &mut Controller, line: &str) -> Result<String, String> {
    match console::parse(line)? {
        None => Ok(String::new()),
        Some(command) if command.is_quit() => Err("Close the window to stop Sounder.".to_owned()),
        Some(command) => {
            let (result, text) = crate::console_out::capture(|| command.run(controller));
            result.map(|()| text)
        }
    }
}

/// Read console lines in a separate thread, because a read blocks.
///
/// The channel closes when the console input ends.
fn spawn_console_reader() -> Receiver<String> {
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    rx
}

#[cfg(test)]
mod tests;
