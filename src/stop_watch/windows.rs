//! The watch for the end on Windows.
//!
//! Windows sends `WM_QUERYENDSESSION` and `WM_ENDSESSION` to each top-level window at a log
//! off, a restart and a shutdown, and ends the program after the answer. The window of
//! `winit` does not tell these messages, and the console mode has no window. So a thread
//! of its own has a window that never shows. Its answer waits for the main thread.
//!
//! A closed console calls the handler of the console. The handler gets no message at the end of the
//! session: Windows gives it only to services.

use std::ptr::null_mut;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Console::{CTRL_CLOSE_EVENT, SetConsoleCtrlHandler};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MSG, RegisterClassExW,
    WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSEXW, WS_POPUP,
};
use windows_sys::core::{BOOL, w};

use super::{SAVE_TIME, STOP, STOP_TIME};

/// The function that wakes the main thread.
static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Ask the main thread to stop and wait for it.
fn hold() {
    if let Some(wake) = WAKE.get() {
        STOP.hold(wake, SAVE_TIME, STOP_TIME);
    }
}

/// Start the watch for the end of the session and for a closed console.
pub(super) fn start(wake: Box<dyn Fn() + Send + Sync>) {
    if WAKE.set(wake).is_err() {
        return;
    }
    // SAFETY: the handler is a function of the program, which lives as long as the process.
    if unsafe { SetConsoleCtrlHandler(Some(on_console), 1) } == 0 {
        let error = std::io::Error::last_os_error();
        tracing::warn!(%error, "No watch for a closed console");
    }
    let spawned = std::thread::Builder::new()
        .name("sounder-stop".into())
        .spawn(|| match hidden_window() {
            Ok(_) => run_messages(),
            Err(error) => tracing::warn!(%error, "No watch for the end of the session"),
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "No watch for the end of the session");
    }
}

/// The handler of the console. The system calls it on a new thread and ends the process
/// after a closed console. Ctrl+C keeps its usual effect.
unsafe extern "system" fn on_console(event: u32) -> BOOL {
    if event != CTRL_CLOSE_EVENT {
        return 0;
    }
    hold();
    1
}

/// Make the window for the messages about the session. A message-only window does not get
/// them, so it is a normal window without `WS_VISIBLE`.
fn hidden_window() -> std::io::Result<HWND> {
    let name = w!("SounderStopWatch");
    // SAFETY: the name is a constant, all pointers live during the calls, and the window
    // procedure is a function of the program.
    let window = unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let mut class: WNDCLASSEXW = std::mem::zeroed();
        class.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        class.lpfnWndProc = Some(on_message);
        class.hInstance = module;
        class.lpszClassName = name;
        // A second registration fails, and the window then uses the first one.
        RegisterClassExW(&class);
        CreateWindowExW(
            0,
            name,
            w!("Sounder"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            module,
            std::ptr::null(),
        )
    };
    if window.is_null() {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(window)
    }
}

/// Give the messages of this thread to its window until the end of the process.
fn run_messages() {
    // SAFETY: the message is a plain structure that the system fills.
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    }
}

/// The window procedure. The session ends only after `WM_ENDSESSION` with a `wparam` that
/// is not 0: another program can stop the end after `WM_QUERYENDSESSION`.
unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_QUERYENDSESSION => 1,
        WM_ENDSESSION => {
            if wparam != 0 {
                hold();
            }
            0
        }
        // SAFETY: the arguments come from the system without a change.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stop_watch::{Stage, reach, take_request};
    use std::sync::mpsc;
    use windows_sys::Win32::System::Console::CTRL_C_EVENT;
    use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;

    /// The variable that tells the test that it runs in its own process.
    const OWN_PROCESS: &str = "SOUNDER_TEST_STOP_WATCH";

    /// One test for the full way. The state belongs to the process, and the window tests set its
    /// stage when they close the program. So the test starts itself again in its own process.
    #[test]
    fn the_end_of_the_session_and_a_closed_console_wait_for_the_autosave() {
        if std::env::var_os(OWN_PROCESS).is_some() {
            return check_the_full_way();
        }
        let name = "stop_watch::windows::tests::\
            the_end_of_the_session_and_a_closed_console_wait_for_the_autosave";
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"])
            .env(OWN_PROCESS, "1")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{text}{errors}");
        assert!(text.contains("1 passed"), "{text}{errors}");
    }

    /// Send the messages only to the own window: the session of the computer goes on.
    fn check_the_full_way() {
        let (sender, woken) = mpsc::channel();
        assert!(WAKE.set(Box::new(move || sender.send(()).unwrap())).is_ok());
        let main = std::thread::spawn(move || {
            for _ in 0..2 {
                woken.recv().unwrap();
                assert!(take_request());
                reach(Stage::Saved);
                reach(Stage::Stopped);
            }
        });
        let window = hidden_window().unwrap();
        // SAFETY: the window belongs to this thread. The handler gets numbers only.
        unsafe {
            assert_eq!(SendMessageW(window, WM_QUERYENDSESSION, 0, 0), 1);
            // The end was cancelled.
            assert_eq!(SendMessageW(window, WM_ENDSESSION, 0, 0), 0);
            assert!(!take_request());
            assert_eq!(on_console(CTRL_C_EVENT), 0);
            assert!(!take_request());
            assert_eq!(SendMessageW(window, WM_ENDSESSION, 1, 0), 0);
            assert_eq!(on_console(CTRL_CLOSE_EVENT), 1);
        }
        main.join().unwrap();
    }
}
