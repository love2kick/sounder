//! The console window of Sounder on Windows.
//!
//! Sounder is a console program. A program for windows (`windows_subsystem = "windows"`) gets
//! a console only with `AttachConsole`, and that is worse for the text modes: a shell
//! does not wait for the program, so `--console` and the shell read the same keyboard, a script
//! does not get the exit code of `--export`, and the text of `--help` comes after the next prompt.
//! With a console program, the standard input and output of `--mcp` are the ones that the
//! client gives, and no code of Sounder touches them.
//!
//! The price is a console window at a double-click. Two steps prevent it:
//!
//! - The manifest of the program (`assets/windows/sounder.manifest`) has the console
//!   policy "detached". Windows 11 24H2 and later then makes no console, unless Sounder starts
//!   in a console.
//! - On older systems [`leave`] closes the console if no other process uses it. The
//!   console can show for a moment.

/// What the start does with the console.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Nothing,
    /// Leave the console: Windows closes its window.
    Leave,
    /// Make a console.
    Open,
}

/// Select the step for the start.
///
/// `processes` is the number of processes on the console of Sounder, 0 without a console. A
/// shell counts too, so only a console that Windows made for Sounder has one process.
/// `input` tells if Sounder has a standard input, for example a pipe.
fn step(window: bool, processes: u32, input: bool) -> Step {
    match (window, processes) {
        (true, 1) => Step::Leave,
        (false, 0) if !input => Step::Open,
        _ => Step::Nothing,
    }
}

#[cfg(windows)]
pub use system::{prepare, show_error};

#[cfg(windows)]
mod system {
    use std::ptr::null_mut;

    use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Console::{
        AllocConsole, FreeConsole, GetConsoleMode, GetConsoleProcessList, GetStdHandle,
        STD_ERROR_HANDLE, STD_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    use windows_sys::core::w;

    use super::{Step, step};

    /// Give the number of processes on the console of Sounder, 0 without a console. A
    /// number over 2 can be too large, which does not matter here.
    fn processes() -> u32 {
        let mut ids = [0_u32; 2];
        // SAFETY: the list has room for the number of IDs that the call gets.
        unsafe { GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) }
    }

    /// Give a standard handle, or `None` if Sounder does not have it.
    fn handle(which: STD_HANDLE) -> Option<HANDLE> {
        // SAFETY: a call without pointers.
        let handle = unsafe { GetStdHandle(which) };
        (!handle.is_null() && handle != INVALID_HANDLE_VALUE).then_some(handle)
    }

    /// Tell if a handle is a console, not a pipe or a file.
    fn is_console(handle: HANDLE) -> bool {
        let mut mode = 0;
        // SAFETY: `mode` is valid to write into. A wrong handle gives an error.
        unsafe { GetConsoleMode(handle, &mut mode) != 0 }
    }

    /// Prepare the console: `window` for the mode with the window, else for the console mode.
    ///
    /// Call it before the first thread starts and before the first text.
    pub fn prepare(window: bool) {
        match step(window, processes(), handle(STD_INPUT_HANDLE).is_some()) {
            Step::Nothing => {}
            Step::Leave => leave(),
            // SAFETY: a call without arguments. It also sets the standard handles. After a
            // failure the console mode ends at its first read, as without input.
            Step::Open => unsafe {
                AllocConsole();
            },
        }
    }

    /// Leave the console. A standard handle of the console becomes empty: a text then goes
    /// nowhere, without an error. Pipes and files stay.
    fn leave() {
        for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            if handle(which).is_some_and(is_console) {
                // SAFETY: an empty handle is a valid value. No other thread runs.
                unsafe { SetStdHandle(which, null_mut()) };
            }
        }
        // SAFETY: a call without arguments. No handle of the console is in use.
        unsafe { FreeConsole() };
    }

    /// Show an error that stops the program, if nobody can see the error output.
    pub fn show_error(text: &str) {
        if handle(STD_ERROR_HANDLE).is_some() {
            return;
        }
        let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
        // SAFETY: both texts end with 0 and live during the call. No parent window.
        unsafe {
            MessageBoxW(
                null_mut(),
                text.as_ptr(),
                w!("Sounder"),
                MB_OK | MB_ICONERROR,
            )
        };
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The console of the test program belongs to all its threads: it only reads.
        #[test]
        fn a_pipe_is_no_console() {
            use std::os::windows::io::AsRawHandle;
            let (reader, _writer) = std::io::pipe().unwrap();
            assert!(!is_console(reader.as_raw_handle()));
            assert!(!is_console(null_mut()));
            assert!(processes() <= 64_000);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_leaves_only_its_own_console() {
        assert_eq!(step(true, 1, true), Step::Leave, "a double-click");
        assert_eq!(step(true, 2, true), Step::Nothing, "a shell");
        assert_eq!(step(true, 3, true), Step::Nothing, "a script in a shell");
        assert_eq!(step(true, 0, false), Step::Nothing, "Windows made none");
    }

    #[test]
    fn the_console_mode_gets_a_console_only_without_an_input() {
        assert_eq!(step(false, 0, false), Step::Open, "a shortcut");
        assert_eq!(step(false, 0, true), Step::Nothing, "a pipe");
        assert_eq!(step(false, 1, true), Step::Nothing, "its own console");
        assert_eq!(step(false, 2, true), Step::Nothing, "a shell");
    }
}
