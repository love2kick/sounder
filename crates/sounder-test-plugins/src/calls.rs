//! The log of the calls that the host makes to the test plugins, for the tests of their order.
//!
//! The plugins write it only if the environment variable [`CALLS_FILE`] names a file. The file
//! works for a plugin in the program, for one in a plugin process and for each copy of the
//! library. Each line has the process ID, the thread and the call.

use std::fs::File;
use std::io::Write;
use std::sync::OnceLock;

/// The environment variable with the path of the log.
pub const CALLS_FILE: &str = "SOUNDER_TEST_CALLS";

/// The open log and the thread that loaded the library (see [`this_thread`]).
static LOG: OnceLock<Option<(File, usize)>> = OnceLock::new();

/// Give a number for this thread.
///
/// `std::thread::current` leaves work for the end of the thread. The host can unload the
/// library before, and the thread would then call code that is gone.
fn this_thread() -> usize {
    thread_local!(static MARK: u8 = const { 0 });
    MARK.with(|mark| std::ptr::from_ref(mark).addr())
}

/// Write `call` into the log, if there is one.
///
/// The first call comes from the load of the library, on the main thread. Without a log, the
/// later calls allocate nothing.
pub(crate) fn note(call: &str) {
    let log = LOG.get_or_init(|| {
        let file = File::options()
            .create(true)
            .append(true)
            .open(std::env::var_os(CALLS_FILE)?);
        Some((file.ok()?, this_thread()))
    });
    if let Some((file, main)) = log {
        let thread = if this_thread() == *main {
            "main"
        } else {
            "audio"
        };
        let line = format!("{} {thread} {call}\n", std::process::id());
        // One write for each line: two processes then never mix their lines.
        let mut file: &File = file;
        let _ = file.write_all(line.as_bytes());
    }
}
