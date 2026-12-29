//! The timers and the file descriptors of one plugin.
//!
//! A plugin has no event loop of its own: it gives its timers and its file
//! descriptors (for example the connection to the X server) to the host. The
//! host asks this list what is due and calls the plugin on its main thread.
//! Nothing here waits, and nothing here knows a plugin format.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

/// The shortest timer period that a plugin gets.
const MIN_PERIOD: Duration = Duration::from_millis(10);

/// What can happen on a file descriptor: the events that a plugin asks for,
/// or the events that came.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct FdEvents {
    /// Data to read.
    pub(crate) read: bool,
    /// Room to write.
    pub(crate) write: bool,
    /// An error, or the other side is gone.
    pub(crate) error: bool,
}

/// One timer.
struct Timer {
    id: u32,
    period: Duration,
    next: Instant,
}

/// The timers and the file descriptors of one plugin.
///
/// The methods take `&self`: a plugin can add and remove entries while the
/// host calls it. Thus the caller asks [`Self::has_timer`] or
/// `has_fd` before each call.
#[derive(Default)]
pub(crate) struct RunLoop {
    timers: RefCell<Vec<Timer>>,
    last_timer: Cell<u32>,
    #[cfg(target_os = "linux")]
    fds: RefCell<Vec<(i32, FdEvents)>>,
}

impl RunLoop {
    /// Add a timer that is due each `period` (at least 10 ms). Give its ID.
    pub(crate) fn add_timer(&self, period: Duration) -> u32 {
        let id = self.last_timer.get().wrapping_add(1);
        self.last_timer.set(id);
        let period = period.max(MIN_PERIOD);
        self.timers.borrow_mut().push(Timer {
            id,
            period,
            next: Instant::now() + period,
        });
        id
    }

    /// Remove the timer `id`.
    pub(crate) fn remove_timer(&self, id: u32) {
        self.timers.borrow_mut().retain(|timer| timer.id != id);
    }

    /// Tell if the timer `id` is in the list.
    pub(crate) fn has_timer(&self, id: u32) -> bool {
        self.timers.borrow().iter().any(|timer| timer.id == id)
    }

    /// Give the timers that are due at `now`, and set their next time.
    ///
    /// The next time counts from the last one, so a timer keeps its rate if
    /// the calls come late. A timer that missed whole periods skips them.
    pub(crate) fn due_timers(&self, now: Instant) -> Vec<u32> {
        self.timers
            .borrow_mut()
            .iter_mut()
            .filter(|timer| timer.next <= now)
            .map(|timer| {
                timer.next += timer.period;
                if timer.next <= now {
                    timer.next = now + timer.period;
                }
                timer.id
            })
            .collect()
    }

    /// Watch the file descriptor `fd` for `events`, or change its events.
    #[cfg(target_os = "linux")]
    pub(crate) fn watch_fd(&self, fd: i32, events: FdEvents) {
        self.forget_fd(fd);
        self.fds.borrow_mut().push((fd, events));
    }

    /// Stop the watch of `fd`.
    #[cfg(target_os = "linux")]
    pub(crate) fn forget_fd(&self, fd: i32) {
        self.fds.borrow_mut().retain(|(known, _)| *known != fd);
    }

    /// Tell if the list watches `fd`.
    #[cfg(target_os = "linux")]
    pub(crate) fn has_fd(&self, fd: i32) -> bool {
        self.fds.borrow().iter().any(|(known, _)| *known == fd)
    }

    /// Give the file descriptors with events now. Does not wait.
    #[cfg(target_os = "linux")]
    pub(crate) fn ready_fds(&self) -> Vec<(i32, FdEvents)> {
        let mut polled: Vec<libc::pollfd> = self
            .fds
            .borrow()
            .iter()
            .map(|(fd, wanted)| libc::pollfd {
                fd: *fd,
                events: if wanted.read { libc::POLLIN } else { 0 }
                    | if wanted.write { libc::POLLOUT } else { 0 },
                revents: 0,
            })
            .collect();
        if polled.is_empty() {
            return Vec::new();
        }
        // SAFETY: the pointer and the length are those of a live vector, and
        // the timeout 0 returns at once. A closed descriptor gives an event,
        // not an error.
        let count = unsafe { libc::poll(polled.as_mut_ptr(), polled.len() as libc::nfds_t, 0) };
        if count <= 0 {
            // Nothing is ready, or a signal came: the next call asks again.
            return Vec::new();
        }
        polled
            .iter()
            .filter(|poll| poll.revents != 0)
            .map(|poll| {
                let has = |flags: libc::c_short| poll.revents & flags != 0;
                let events = FdEvents {
                    read: has(libc::POLLIN),
                    write: has(libc::POLLOUT),
                    error: has(libc::POLLERR | libc::POLLHUP | libc::POLLNVAL),
                };
                (poll.fd, events)
            })
            .collect()
    }

    /// Give the file descriptors with events now: none on this system.
    #[cfg(not(target_os = "linux"))]
    pub(crate) fn ready_fds(&self) -> Vec<(i32, FdEvents)> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timer_keeps_its_rate_and_skips_missed_periods() {
        let run_loop = RunLoop::default();
        let start = Instant::now();
        let id = run_loop.add_timer(Duration::from_millis(20));
        assert!(run_loop.due_timers(start).is_empty());
        let at = |ms| start + Duration::from_millis(ms);
        // 5 ms late: the next time still counts from the 20 ms.
        assert_eq!(run_loop.due_timers(at(25)), [id]);
        assert!(run_loop.due_timers(at(26)).is_empty());
        assert_eq!(run_loop.due_timers(at(41)), [id]);
        // Ten periods late: one call, not ten.
        assert_eq!(run_loop.due_timers(at(250)), [id]);
        assert!(run_loop.due_timers(at(255)).is_empty());
        run_loop.remove_timer(id);
        assert!(!run_loop.has_timer(id));
        assert!(run_loop.due_timers(at(900)).is_empty());
    }

    #[test]
    fn a_short_period_gets_the_shortest_one() {
        let run_loop = RunLoop::default();
        let start = Instant::now();
        run_loop.add_timer(Duration::ZERO);
        assert!(
            run_loop
                .due_timers(start + Duration::from_millis(5))
                .is_empty()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_descriptor_is_ready_when_data_or_the_end_comes() {
        use std::io::{Read, Write};
        use std::os::fd::AsRawFd;
        use std::os::unix::net::UnixStream;

        let (mut near, mut far) = UnixStream::pair().unwrap();
        let fd = near.as_raw_fd();
        let run_loop = RunLoop::default();
        let read = FdEvents {
            read: true,
            ..FdEvents::default()
        };
        run_loop.watch_fd(fd, read);
        assert_eq!(run_loop.ready_fds(), []);
        far.write_all(b"x").unwrap();
        assert_eq!(run_loop.ready_fds(), [(fd, read)]);
        near.read_exact(&mut [0]).unwrap();
        assert_eq!(run_loop.ready_fds(), []);

        // A second watch replaces the first one.
        run_loop.watch_fd(
            fd,
            FdEvents {
                write: true,
                ..FdEvents::default()
            },
        );
        let ready = run_loop.ready_fds();
        assert_eq!(ready.len(), 1);
        assert!(ready[0].1.write && !ready[0].1.read);

        run_loop.watch_fd(fd, read);
        // Not only a drop: a process that another test starts can hold a copy of `far` for a moment.
        far.shutdown(std::net::Shutdown::Both).unwrap();
        assert!(run_loop.ready_fds()[0].1.error);
        run_loop.forget_fd(fd);
        assert!(!run_loop.has_fd(fd));
        assert_eq!(run_loop.ready_fds(), []);
    }
}
