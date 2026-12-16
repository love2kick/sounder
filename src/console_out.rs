//! The printed answers of the console commands (lists, `pos`, `info`).
//!
//! In the console mode the answers go to the standard output. The window and
//! the MCP agent run a command inside [`capture`], which keeps the text, so the
//! answer shows in the window or goes back to the agent.

use std::cell::RefCell;

thread_local! {
    /// The text of the running [`capture`], or `None` (print to the standard output).
    static CAPTURE: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Print one answer line of a console command, like `println!`.
macro_rules! say {
    () => {
        $crate::console_out::line(String::new())
    };
    ($($arg:tt)*) => {
        $crate::console_out::line(format!($($arg)*))
    };
}

/// Keep `text` and a line end in the running [`capture`], or print it.
pub fn line(text: String) {
    let kept = CAPTURE.with_borrow_mut(|buffer| match buffer {
        Some(buffer) => {
            buffer.push_str(&text);
            buffer.push('\n');
            true
        }
        None => false,
    });
    if !kept {
        println!("{text}");
    }
}

/// Run `run` and give its result and the lines that it printed with `say!`.
pub fn capture<R>(run: impl FnOnce() -> R) -> (R, String) {
    let outer = CAPTURE.replace(Some(String::new()));
    let result = run();
    let text = CAPTURE.replace(outer).unwrap_or_default();
    (result, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_keeps_lines_and_restores_the_outer_capture() {
        let (value, outer) = capture(|| {
            say!("outer {}", 1);
            let ((), inner) = capture(|| say!("inner"));
            assert_eq!(inner, "inner\n");
            say!();
            7
        });
        assert_eq!(value, 7);
        assert_eq!(outer, "outer 1\n\n");
    }
}
