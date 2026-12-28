//! The CPU time of each thread of the process by its name, from `/proc`.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The time between two looks at the threads. The time of a thread that ends counts up to
/// the last look.
const LOOK_TIME: Duration = Duration::from_millis(20);

/// The name of the thread that watches the others.
const WATCHER: &str = "thread-clock";

/// The name and the CPU time in nanoseconds of each thread by its ID, also of the ended ones.
type Times = HashMap<String, (String, u64)>;

/// The CPU time of the threads at one moment.
pub(super) struct Look {
    at: Instant,
    times: Times,
}

/// The CPU time of each thread name as a part of one core.
pub(super) type Loads = BTreeMap<String, f32>;

impl Look {
    /// Give the load of each thread name from this look to `end`.
    pub(super) fn until(&self, end: &Self) -> Loads {
        let time = end.at.duration_since(self.at).as_nanos() as f32;
        let mut loads = Loads::new();
        for (id, (name, nanos)) in &end.times {
            let before = self.times.get(id).map_or(0, |(_, nanos)| *nanos);
            let used = nanos.saturating_sub(before) as f32 / time;
            *loads.entry(name.clone()).or_default() += used;
        }
        loads
    }
}

/// Reads the threads until its end.
pub(super) struct ThreadClock {
    times: Arc<Mutex<Times>>,
    /// The ID of the thread that runs the window.
    window: String,
    /// Its drop ends the watcher.
    end: Option<Sender<()>>,
    watcher: Option<JoinHandle<()>>,
}

/// Give the name of a thread without its number: the workers count together.
fn group(name: &str) -> String {
    let end = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-');
    end.replace(' ', "_")
}

/// Read the time of the threads of the process into `times`. `window` is the ID of the window
/// thread: a thread without a name has the name of the thread that started it.
fn read_threads(times: &mut Times, window: &str) {
    let window_name = std::fs::read_to_string(format!("/proc/self/task/{window}/comm"));
    let window_name = window_name.unwrap_or_default();
    for entry in std::fs::read_dir("/proc/self/task").into_iter().flatten() {
        let Ok(entry) = entry else { continue };
        let id = entry.file_name().to_string_lossy().into_owned();
        let read = |file: &str| std::fs::read_to_string(Path::new(&entry.path()).join(file));
        // A thread can end between the two reads: its last time stays.
        let (Ok(name), Ok(stat)) = (read("comm"), read("schedstat")) else {
            continue;
        };
        let nanos = stat.split(' ').next().and_then(|n| n.parse().ok());
        let name = match name.trim() {
            _ if id == window => "window".to_owned(),
            name if name == window_name.trim() => "no-name".to_owned(),
            name => group(name),
        };
        times.insert(id, (name, nanos.unwrap_or(0)));
    }
}

impl ThreadClock {
    /// Start to watch the threads. Call this in the thread of the window.
    pub(super) fn start() -> Self {
        let window = sounder_io::realtime::current_thread_id().to_string();
        let times = Arc::new(Mutex::new(Times::new()));
        let (end, ended) = channel::<()>();
        let (shared, id) = (Arc::clone(&times), window.clone());
        let watch = move || {
            // The wait ends at once when the clock goes away.
            while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                ended.recv_timeout(LOOK_TIME)
            {
                let mut times = shared.lock().unwrap_or_else(PoisonError::into_inner);
                read_threads(&mut times, &id);
            }
        };
        let watcher = std::thread::Builder::new().name(WATCHER.to_owned());
        Self {
            times,
            window,
            end: Some(end),
            watcher: watcher.spawn(watch).ok(),
        }
    }

    /// Give the times of the threads now.
    pub(super) fn now(&self) -> Look {
        let mut times = self.times.lock().unwrap_or_else(PoisonError::into_inner);
        read_threads(&mut times, &self.window);
        let mut times = times.clone();
        times.retain(|_, (name, _)| name != WATCHER);
        Look {
            at: Instant::now(),
            times,
        }
    }
}

impl Drop for ThreadClock {
    fn drop(&mut self) {
        self.end = None;
        if let Some(watcher) = self.watcher.take() {
            let _ = watcher.join();
        }
    }
}

/// The work of a thread counts for its name, also after its end.
#[test]
fn the_clock_sees_a_thread_that_ended() {
    let clock = ThreadClock::start();
    let start = clock.now();
    let work = || {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(200) {
            std::hint::spin_loop();
        }
    };
    let thread = std::thread::Builder::new().name("busy-7".to_owned());
    thread.spawn(work).unwrap().join().unwrap();
    let loads = start.until(&clock.now());
    assert!(loads["busy"] > 0.1, "{loads:?}");
    assert!(loads["busy"] > loads["window"], "{loads:?}");
    assert!(!loads.contains_key(WATCHER));
}
