//! Real-time priority for the audio thread and the worker threads.
//!
//! On Linux, Sounder first asks the kernel for `SCHED_FIFO` directly. That
//! works when the user has a real-time limit (`ulimit -r`, for example in
//! the `audio` or `pipewire` group). Otherwise Sounder asks RTKit, the
//! real-time service of the desktop, through the system D-Bus. RTKit
//! requires a CPU time limit for real-time threads (`RLIMIT_RTTIME`), so
//! Sounder sets that limit for its own process before the first request.
//!
//! A real-time thread that runs longer than the limit without a pause gets
//! `SIGKILL` from the kernel. To prevent this, Sounder sets the soft limit
//! to half of the hard limit. At the soft limit the kernel sends `SIGXCPU`,
//! and the signal handler of Sounder gives all promoted threads their normal
//! priority back ([`demoted`]). The audio thread and the workers pause at the
//! end of each block, so only a hang or an output device that never waits
//! (for example `alsa:null`) reaches the soft limit.
//!
//! On other systems the functions give an error and change nothing.

/// The real-time priority that Sounder asks for. RTKit allows at most 20
/// by default. The audio server keeps a higher priority.
pub const PRIORITY: i32 = 10;

/// Tell if the signal handler took the real-time priority back from the
/// promoted threads, because one of them ran too long without a pause.
pub fn demoted() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::DEMOTED.load(std::sync::atomic::Ordering::Relaxed)
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Give the system thread ID of the calling thread (Linux `gettid`), or 0
/// on other systems. Real-time safe: one system call that does not block.
pub fn current_thread_id() -> i32 {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: `gettid` has no arguments and cannot fail.
        unsafe { libc::gettid() }
    }
    #[cfg(not(target_os = "linux"))]
    {
        0
    }
}

/// Give the calling thread real-time priority. Call this once at the start
/// of the thread, before its real-time loop.
///
/// # Errors
///
/// Gives the reason if the system refuses the priority. Then the thread
/// keeps its normal priority.
pub fn promote_current_thread() -> Result<(), String> {
    promote_thread(current_thread_id())
}

/// Give the thread `thread` (a system thread ID of this process, see
/// [`current_thread_id`]) real-time priority.
///
/// # Errors
///
/// Gives the reason if the system refuses the priority.
pub fn promote_thread(thread: i32) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        linux::promote(thread)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = thread;
        Err("real-time priority is only available on Linux".into())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
    use std::sync::{Mutex, OnceLock};

    use zbus::blocking::Connection;
    use zbus::zvariant::OwnedValue;

    use super::PRIORITY;

    /// Set by the `SIGXCPU` handler.
    pub(super) static DEMOTED: AtomicBool = AtomicBool::new(false);

    /// The threads that RTKit promoted. The signal handler reads them.
    static PROMOTED: [AtomicI32; 64] = [const { AtomicI32::new(0) }; 64];

    const SERVICE: &str = "org.freedesktop.RealtimeKit1";
    const PATH: &str = "/org/freedesktop/RealtimeKit1";

    /// Give `thread` real-time priority: the kernel first, then RTKit.
    pub(super) fn promote(thread: i32) -> Result<(), String> {
        if thread == 0 {
            return Err("no thread ID".into());
        }
        let param = libc::sched_param {
            sched_priority: PRIORITY,
        };
        // SAFETY: `param` is a valid `sched_param`. The call changes only the
        // policy of `thread`, a thread of this process.
        if unsafe { libc::sched_setscheduler(thread, libc::SCHED_FIFO, &param) } == 0 {
            return Ok(());
        }
        rtkit(thread)
    }

    /// The system bus connection, made once. RTKit calls come from the UI
    /// thread and from new worker threads, never from the audio thread.
    fn connection() -> Result<&'static Connection, String> {
        static CONNECTION: OnceLock<Result<Connection, String>> = OnceLock::new();
        CONNECTION
            .get_or_init(|| Connection::system().map_err(|e| format!("system D-Bus: {e}")))
            .as_ref()
            .map_err(Clone::clone)
    }

    /// Ask RTKit for real-time priority for `thread`.
    fn rtkit(thread: i32) -> Result<(), String> {
        // One request at a time: the limit below is set once for the process.
        static LIMIT: Mutex<bool> = Mutex::new(false);
        let connection = connection()?;
        let mut limited = LIMIT.lock().map_err(|_| "RTKit lock poisoned".to_owned())?;
        if !*limited {
            set_time_limit(property(connection, "RTTimeUSecMax")?)?;
            *limited = true;
        }
        let max = i32::try_from(property(connection, "MaxRealtimePriority")?).unwrap_or(PRIORITY);
        let priority = PRIORITY.min(max).max(1) as u32;
        connection
            .call_method(
                Some(SERVICE),
                PATH,
                Some(SERVICE),
                "MakeThreadRealtime",
                &(thread as u64, priority),
            )
            .map_err(|e| format!("RTKit: {e}"))?;
        remember(thread);
        Ok(())
    }

    /// Add `thread` to the promoted threads. A full list overwrites the
    /// first place: the oldest threads usually ended.
    fn remember(thread: i32) {
        let free = PROMOTED
            .iter()
            .find(|slot| slot.load(Ordering::Relaxed) == 0)
            .unwrap_or(&PROMOTED[0]);
        free.store(thread, Ordering::Relaxed);
    }

    /// The `SIGXCPU` handler: give all promoted threads the normal policy.
    /// Async-signal safe: atomics and `sched_setscheduler` only.
    extern "C" fn on_cpu_limit(_signal: libc::c_int) {
        let normal = libc::sched_param { sched_priority: 0 };
        for slot in &PROMOTED {
            let thread = slot.swap(0, Ordering::Relaxed);
            if thread != 0 {
                // RTKit sets `SCHED_RESET_ON_FORK`, and a normal user cannot
                // clear it: without the flag the call fails with `EPERM`.
                let policy = libc::SCHED_OTHER | libc::SCHED_RESET_ON_FORK;
                // SAFETY: a plain system call with a valid `sched_param`. A
                // thread that ended gives an error, which does not matter here.
                unsafe { libc::sched_setscheduler(thread, policy, &normal) };
            }
        }
        DEMOTED.store(true, Ordering::Relaxed);
    }

    /// Install the `SIGXCPU` handler.
    fn install_handler() -> Result<(), String> {
        // SAFETY: an all-zero `sigaction` is valid. The handler is an
        // `extern "C"` function that is async-signal safe.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = on_cpu_limit as extern "C" fn(libc::c_int) as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            if libc::sigaction(libc::SIGXCPU, &action, std::ptr::null_mut()) != 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
        }
        Ok(())
    }

    /// Read an integer property of RTKit.
    fn property(connection: &Connection, name: &str) -> Result<i64, String> {
        let reply = connection
            .call_method(
                Some(SERVICE),
                PATH,
                Some("org.freedesktop.DBus.Properties"),
                "Get",
                &(SERVICE, name),
            )
            .map_err(|e| format!("RTKit {name}: {e}"))?;
        let value: OwnedValue = reply
            .body()
            .deserialize()
            .map_err(|e| format!("RTKit {name}: {e}"))?;
        i64::try_from(&value)
            .or_else(|_| i32::try_from(&value).map(i64::from))
            .map_err(|e| format!("RTKit {name}: {e}"))
    }

    /// Set the CPU time limit of real-time threads (`RLIMIT_RTTIME`): the
    /// hard limit to at most `micros`, the soft limit to half of it. RTKit
    /// refuses a process without this limit. Install the `SIGXCPU` handler
    /// first.
    fn set_time_limit(micros: i64) -> Result<(), String> {
        install_handler()?;
        let micros = libc::rlim_t::try_from(micros).map_err(|e| e.to_string())?;
        let mut limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: `limit` is a valid `rlimit` to write into.
        if unsafe { libc::getrlimit(libc::RLIMIT_RTTIME, &mut limit) } != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let max = limit.rlim_max.min(micros);
        let limit = libc::rlimit {
            rlim_cur: max / 2,
            rlim_max: max,
        };
        // SAFETY: `limit` is a valid `rlimit`. A lower limit is always allowed.
        if unsafe { libc::setrlimit(libc::RLIMIT_RTTIME, &limit) } != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thread_ids_differ_between_threads() {
        let main = current_thread_id();
        let other = std::thread::spawn(current_thread_id).join().unwrap();
        if cfg!(target_os = "linux") {
            assert!(main > 0 && other > 0);
            assert_ne!(main, other);
        }
    }

    #[test]
    fn promote_without_thread_id_fails() {
        assert!(promote_thread(0).is_err());
    }
}
