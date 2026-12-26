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
//! On Windows (MMCSS) and macOS (time constraint policy) a thread raises only its own
//! priority. The workers do it at their start, and the audio thread does it in a callback after a
//! request of the UI thread ([`OwnPriority`]). These systems have no CPU time limit.
//! On all other systems the functions give an error and change nothing.

#[cfg(any(target_os = "macos", test))]
mod constraint;
#[cfg(target_os = "macos")]
mod macos;
mod own;
#[cfg(windows)]
mod windows;

pub use own::OwnPriority;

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
    #[cfg(any(windows, target_os = "macos"))]
    {
        raise_own().map_err(refusal)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        promote_thread(current_thread_id())
    }
}

/// Raise the priority of the calling thread, for [`OwnPriority::answer`]. It does
/// not allocate or lock in the program, so the audio thread can call it.
///
/// # Errors
///
/// Gives the error code of the system.
#[cfg(any(windows, target_os = "macos"))]
pub fn raise_own() -> Result<(), u32> {
    #[cfg(windows)]
    {
        windows::raise()
    }
    #[cfg(target_os = "macos")]
    {
        macos::raise()
    }
}

/// Give the text of an error code of [`OwnPriority`].
pub fn refusal(code: u32) -> String {
    if cfg!(windows) {
        // Windows has a text for each of its codes.
        std::io::Error::from_raw_os_error(code.cast_signed()).to_string()
    } else {
        format!("the system refused it (code {code})")
    }
}

/// Give the thread `thread` (a system thread ID of this process, see
/// [`current_thread_id`]) real-time priority. Only for Linux: on the other systems a
/// thread raises its own priority.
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
        Err("this system does not change the priority of another thread".into())
    }
}

/// Give the logical CPUs of each physical core that this process may use,
/// one list for each core, in the order of the first CPU of each core.
///
/// On Linux this reads the topology in `/sys/devices/system/cpu`: the SMT
/// siblings of a core (two threads of one core) are in one list. Gives an
/// empty list on other systems or if the topology is not readable. Call it
/// outside the audio thread: it reads files and allocates.
pub fn physical_cores() -> Vec<Vec<usize>> {
    #[cfg(target_os = "linux")]
    {
        linux::physical_cores()
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

/// Give the number of physical cores, or `None` if the system does not tell.
pub fn physical_core_count() -> Option<usize> {
    let cores = physical_cores().len();
    (cores > 0).then_some(cores)
}

/// Keep worker thread `index` (from 0) on the logical CPUs of one physical
/// core, so that two workers never share the two threads of one core. Worker
/// 0 gets the second core, worker 1 the third, and so on: the first core
/// stays free for the audio thread and the window. With more workers than
/// cores, the count starts again at the second core.
///
/// Call it at the start of the worker thread. It is only a hint for the
/// scheduler: a refusal of the system changes nothing.
///
/// # Errors
///
/// Gives the reason if the system has one core, does not tell its topology
/// or refuses the CPU set.
pub fn keep_worker_apart(index: usize) -> Result<(), String> {
    let cores = physical_cores();
    if cores.len() < 2 {
        return Err("one core or an unknown topology".into());
    }
    let core = 1 + index % (cores.len() - 1);
    #[cfg(target_os = "linux")]
    {
        linux::set_affinity(&cores[core])
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = core;
        Err("thread affinity is only available on Linux".into())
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
            let micros = property(connection, "RTTimeUSecMax")?;
            set_time_limit(micros)?;
            tracing::info!(
                limit_ms = micros / 1000,
                "RTKit gives real-time priority with a CPU limit: a real-time thread \
                 that runs half of this time without a pause gets its normal priority back, \
                 and the system stops the process at the full time"
            );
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

    /// Give the CPU lists of the physical cores. See [`super::physical_cores`].
    pub(super) fn physical_cores() -> Vec<Vec<usize>> {
        // SAFETY: an all-zero `cpu_set_t` is a valid empty set.
        let mut allowed: libc::cpu_set_t = unsafe { std::mem::zeroed() };
        // SAFETY: `allowed` is a valid set of the size that the call gets.
        let known = unsafe {
            libc::sched_getaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &mut allowed)
        } == 0;
        let Ok(entries) = std::fs::read_dir("/sys/devices/system/cpu") else {
            return Vec::new();
        };
        let mut cores: Vec<Vec<usize>> = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(cpu) = name
                .to_str()
                .and_then(|n| n.strip_prefix("cpu"))
                .and_then(|n| n.parse::<usize>().ok())
            else {
                continue;
            };
            if cpu >= libc::CPU_SETSIZE as usize {
                continue;
            }
            // SAFETY: `cpu` is below `CPU_SETSIZE`, and `allowed` is a valid set.
            if known && !unsafe { libc::CPU_ISSET(cpu, &allowed) } {
                continue;
            }
            let topology = entry.path().join("topology");
            let Some(siblings) = ["core_cpus_list", "thread_siblings_list"]
                .iter()
                .find_map(|file| std::fs::read_to_string(topology.join(file)).ok())
                .and_then(|text| parse_cpu_list(text.trim()))
            else {
                continue;
            };
            if let Some(core) = cores
                .iter_mut()
                .find(|core| core.first().is_some_and(|first| siblings.contains(first)))
            {
                if !core.contains(&cpu) {
                    core.push(cpu);
                    core.sort_unstable();
                }
            } else {
                cores.push(vec![cpu]);
            }
        }
        cores.sort_unstable();
        cores
    }

    /// Read a CPU list such as `0-3,8,10-11`.
    pub(super) fn parse_cpu_list(text: &str) -> Option<Vec<usize>> {
        let mut cpus = Vec::new();
        for part in text.split(',').filter(|p| !p.is_empty()) {
            match part.split_once('-') {
                Some((from, to)) => cpus.extend(from.parse::<usize>().ok()?..=to.parse().ok()?),
                None => cpus.push(part.parse().ok()?),
            }
        }
        (!cpus.is_empty()).then_some(cpus)
    }

    /// Keep the calling thread on the logical CPUs `cpus`.
    pub(super) fn set_affinity(cpus: &[usize]) -> Result<(), String> {
        // SAFETY: an all-zero `cpu_set_t` is a valid empty set.
        let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
        for &cpu in cpus.iter().filter(|&&cpu| cpu < libc::CPU_SETSIZE as usize) {
            // SAFETY: `cpu` is below `CPU_SETSIZE`.
            unsafe { libc::CPU_SET(cpu, &mut set) };
        }
        // SAFETY: `set` is a valid set of the size that the call gets. The
        // call changes only the calling thread.
        if unsafe { libc::sched_setaffinity(0, std::mem::size_of::<libc::cpu_set_t>(), &set) } != 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(())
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
    fn physical_cores_have_each_cpu_once() {
        let cores = physical_cores();
        let mut all: Vec<usize> = cores.iter().flatten().copied().collect();
        let count = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), count);
        if cfg!(target_os = "linux") {
            let logical = std::thread::available_parallelism().map_or(1, |n| n.get());
            assert!((1..=logical).contains(&cores.len()), "{cores:?}");
            assert!(count <= logical);
            // Each core is one sibling list of the system.
            let lists: std::collections::BTreeSet<String> = (0..logical)
                .filter_map(|cpu| {
                    std::fs::read_to_string(format!(
                        "/sys/devices/system/cpu/cpu{cpu}/topology/core_cpus_list"
                    ))
                    .ok()
                })
                .collect();
            if !lists.is_empty() {
                assert_eq!(cores.len(), lists.len(), "{cores:?} {lists:?}");
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn cpu_lists_read_ranges_and_single_cpus() {
        assert_eq!(
            linux::parse_cpu_list("0-3,8,10-11"),
            Some(vec![0, 1, 2, 3, 8, 10, 11])
        );
        assert_eq!(linux::parse_cpu_list("5"), Some(vec![5]));
        assert_eq!(linux::parse_cpu_list(""), None);
        assert_eq!(linux::parse_cpu_list("x"), None);
    }

    #[test]
    fn a_worker_kept_apart_stays_on_one_core() {
        let cores = physical_cores();
        let result = std::thread::spawn(|| keep_worker_apart(0)).join().unwrap();
        if cores.len() >= 2 && cfg!(target_os = "linux") {
            assert_eq!(result, Ok(()));
        } else {
            assert!(result.is_err());
        }
    }

    /// A computer without a sound card can have no MMCSS service: then a text tells it.
    #[test]
    fn a_thread_raises_its_priority_or_tells_why_not() {
        let result = std::thread::spawn(promote_current_thread).join().unwrap();
        if let Err(text) = result {
            assert!(!text.is_empty());
        }
        assert!(!refusal(5).is_empty());
    }

    #[test]
    fn promote_without_thread_id_fails() {
        assert!(promote_thread(0).is_err());
    }
}
