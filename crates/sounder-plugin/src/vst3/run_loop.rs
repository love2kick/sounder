//! The run loop of the host for VST3 plugins on Linux (`IRunLoop`).
//!
//! A plugin asks the frame of its window or the host context for this
//! interface. It registers its timers and its file descriptors, for example
//! the connection to the X server, and the host calls it on the main thread.
//! Without it, most plugin windows stay empty.

use std::cell::{Cell, RefCell};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use vst3::ComPtr;
use vst3::Steinberg::Linux::{
    FileDescriptor, IEventHandler, IEventHandlerTrait, ITimerHandler, ITimerHandlerTrait,
    TimerInterval,
};
use vst3::Steinberg::{kInvalidArgument, kResultFalse, kResultOk, tresult};

use crate::run_loop::RunLoop;

/// The timers and the file descriptors of one VST3 plugin with their handlers.
///
/// The list keeps a reference to each handler. No list is borrowed while a
/// handler runs or while its last reference goes: the plugin can then
/// call the list again.
pub(crate) struct HostRunLoop {
    /// The thread of the plugin window. The list is only for this thread.
    main_thread: ThreadId,
    run_loop: RunLoop,
    timers: RefCell<Vec<(u32, ComPtr<ITimerHandler>)>>,
    events: RefCell<Vec<(FileDescriptor, ComPtr<IEventHandler>)>>,
    closed: Cell<bool>,
}

impl HostRunLoop {
    /// Make a run loop for this thread.
    pub(crate) fn new() -> Self {
        Self {
            main_thread: std::thread::current().id(),
            run_loop: RunLoop::default(),
            timers: RefCell::default(),
            events: RefCell::default(),
            closed: Cell::new(false),
        }
    }

    /// Tell if this is the thread of the run loop. A plugin that calls from
    /// another thread breaks the VST3 API: the caller must refuse it.
    pub(crate) fn on_main_thread(&self) -> bool {
        std::thread::current().id() == self.main_thread
    }

    /// Tell if the plugin can register a handler now.
    fn takes_handlers(&self) -> bool {
        self.on_main_thread() && !self.closed.get()
    }

    /// Call `handler` when `fd` has data (`IRunLoop::registerEventHandler`).
    pub(crate) fn add_events(
        &self,
        handler: Option<ComPtr<IEventHandler>>,
        fd: FileDescriptor,
    ) -> tresult {
        let Some(handler) = handler else {
            return kInvalidArgument;
        };
        if !self.takes_handlers() {
            return kResultFalse;
        }
        #[cfg(target_os = "linux")]
        self.run_loop.watch_fd(
            fd,
            crate::run_loop::FdEvents {
                read: true,
                ..Default::default()
            },
        );
        self.events.borrow_mut().push((fd, handler));
        kResultOk
    }

    /// Forget `handler` for all its descriptors (`IRunLoop::unregisterEventHandler`).
    pub(crate) fn remove_events(&self, handler: *mut IEventHandler) -> tresult {
        if !self.on_main_thread() {
            return kResultFalse;
        }
        let gone = take_where(&self.events, |(_, known)| known.as_ptr() == handler);
        #[cfg(target_os = "linux")]
        for (fd, _) in &gone {
            // Another handler can watch the same descriptor.
            if !self.events.borrow().iter().any(|(known, _)| known == fd) {
                self.run_loop.forget_fd(*fd);
            }
        }
        if gone.is_empty() {
            kInvalidArgument
        } else {
            kResultOk
        }
    }

    /// Call `handler` each `period` (`IRunLoop::registerTimer`).
    pub(crate) fn add_timer(
        &self,
        handler: Option<ComPtr<ITimerHandler>>,
        period: TimerInterval,
    ) -> tresult {
        let Some(handler) = handler else {
            return kInvalidArgument;
        };
        if !self.takes_handlers() {
            return kResultFalse;
        }
        // A period of more than a day is as good as this one, and cannot overflow.
        let period = Duration::from_millis(period.min(86_400_000));
        let id = self.run_loop.add_timer(period);
        self.timers.borrow_mut().push((id, handler));
        kResultOk
    }

    /// Stop all timers of `handler` (`IRunLoop::unregisterTimer`).
    pub(crate) fn remove_timer(&self, handler: *mut ITimerHandler) -> tresult {
        if !self.on_main_thread() {
            return kResultFalse;
        }
        let gone = take_where(&self.timers, |(_, known)| known.as_ptr() == handler);
        for (id, _) in &gone {
            self.run_loop.remove_timer(*id);
        }
        if gone.is_empty() {
            kInvalidArgument
        } else {
            kResultOk
        }
    }

    /// Call the handlers of the timers that are due and of the descriptors
    /// with data. Does not wait.
    pub(crate) fn service(&self) {
        for id in self.run_loop.due_timers(Instant::now()) {
            // The call before can remove this timer. The copy keeps a handler
            // alive that removes itself.
            let handler = (self.timers.borrow().iter())
                .find(|(known, _)| *known == id)
                .map(|(_, handler)| handler.clone());
            if let Some(handler) = handler {
                // SAFETY: a valid handler of the plugin, on its main thread.
                unsafe { handler.onTimer() };
            }
        }
        for (fd, _) in self.run_loop.ready_fds() {
            let handlers: Vec<_> = (self.events.borrow().iter())
                .filter(|(known, _)| *known == fd)
                .map(|(_, handler)| handler.clone())
                .collect();
            for handler in handlers {
                let stays = (self.events.borrow().iter())
                    .any(|(known, other)| *known == fd && other.as_ptr() == handler.as_ptr());
                if stays {
                    // SAFETY: a valid handler of the plugin, on its main thread.
                    unsafe { handler.onFDIsSet(fd) };
                }
            }
        }
    }

    /// Let all handlers go and take no new ones. Call this before the plugin
    /// ends: a plugin that forgets to remove a handler gets no more calls.
    pub(crate) fn close(&self) {
        self.closed.set(true);
        for (id, _) in take_where(&self.timers, |_| true) {
            self.run_loop.remove_timer(id);
        }
        #[cfg(target_os = "linux")]
        for (fd, _) in take_where(&self.events, |_| true) {
            self.run_loop.forget_fd(fd);
        }
    }
}

/// Take the entries that `gone` names out of `list`. They are dropped after
/// the borrow ends.
fn take_where<T>(list: &RefCell<Vec<T>>, gone: impl FnMut(&mut T) -> bool) -> Vec<T> {
    list.borrow_mut().extract_if(.., gone).collect()
}

/// Implement `IRunLoop` for a COM object with a field `run_loop`.
macro_rules! forward_run_loop {
    ($object:ty) => {
        impl vst3::Steinberg::Linux::IRunLoopTrait for $object {
            unsafe fn registerEventHandler(
                &self,
                handler: *mut vst3::Steinberg::Linux::IEventHandler,
                fd: vst3::Steinberg::Linux::FileDescriptor,
            ) -> vst3::Steinberg::tresult {
                // SAFETY: the plugin gives a valid handler or null (VST3 API).
                // The list gets its own reference.
                let handler = unsafe { vst3::ComRef::from_raw(handler) };
                self.run_loop
                    .add_events(handler.map(|h| h.to_com_ptr()), fd)
            }

            unsafe fn unregisterEventHandler(
                &self,
                handler: *mut vst3::Steinberg::Linux::IEventHandler,
            ) -> vst3::Steinberg::tresult {
                self.run_loop.remove_events(handler)
            }

            unsafe fn registerTimer(
                &self,
                handler: *mut vst3::Steinberg::Linux::ITimerHandler,
                milliseconds: vst3::Steinberg::Linux::TimerInterval,
            ) -> vst3::Steinberg::tresult {
                // SAFETY: see `registerEventHandler`.
                let handler = unsafe { vst3::ComRef::from_raw(handler) };
                (self.run_loop).add_timer(handler.map(|h| h.to_com_ptr()), milliseconds)
            }

            unsafe fn unregisterTimer(
                &self,
                handler: *mut vst3::Steinberg::Linux::ITimerHandler,
            ) -> vst3::Steinberg::tresult {
                self.run_loop.remove_timer(handler)
            }
        }
    };
}
pub(super) use forward_run_loop;

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::io::Write as _;
    use std::os::fd::AsRawFd as _;
    use std::os::unix::net::UnixStream;
    use std::rc::Rc;

    use vst3::{Class, ComWrapper};

    use super::*;

    /// A handler that counts its calls and can remove itself.
    struct Handler {
        run_loop: Rc<HostRunLoop>,
        calls: Cell<u32>,
        leaves: bool,
        me: Cell<*mut ITimerHandler>,
        alive: Rc<()>,
    }

    impl Class for Handler {
        type Interfaces = (IEventHandler, ITimerHandler);
    }

    impl IEventHandlerTrait for Handler {
        unsafe fn onFDIsSet(&self, _fd: FileDescriptor) {
            self.calls.set(self.calls.get() + 1);
        }
    }

    impl ITimerHandlerTrait for Handler {
        unsafe fn onTimer(&self) {
            self.calls.set(self.calls.get() + 1);
            if self.leaves {
                assert_eq!(self.run_loop.remove_timer(self.me.get()), kResultOk);
            }
        }
    }

    /// Make a handler. The counter tells how many handlers live.
    fn handler(run_loop: &Rc<HostRunLoop>, leaves: bool, alive: &Rc<()>) -> ComWrapper<Handler> {
        let handler = ComWrapper::new(Handler {
            run_loop: Rc::clone(run_loop),
            calls: Cell::new(0),
            leaves,
            me: Cell::new(std::ptr::null_mut()),
            alive: Rc::clone(alive),
        });
        assert_eq!(Rc::strong_count(&handler.alive), Rc::strong_count(alive));
        if let Some(timer) = handler.as_com_ref::<ITimerHandler>() {
            handler.me.set(timer.as_ptr());
        }
        handler
    }

    #[test]
    fn a_timer_can_remove_itself_and_the_list_frees_it() {
        let run_loop = Rc::new(HostRunLoop::new());
        let alive = Rc::new(());
        let [stays, leaves] = [false, true].map(|leaves| handler(&run_loop, leaves, &alive));
        for handler in [&stays, &leaves] {
            assert_eq!(run_loop.add_timer(handler.to_com_ptr(), 1), kResultOk);
        }
        let start = Instant::now();
        while stays.calls.get() < 3 {
            assert!(start.elapsed() < Duration::from_secs(10), "no timer call");
            std::thread::sleep(Duration::from_millis(5));
            run_loop.service();
        }
        assert_eq!(leaves.calls.get(), 1);
        // The host has the only references to a handler that stays.
        drop(leaves);
        drop(stays);
        assert_eq!(Rc::strong_count(&alive), 2);
        run_loop.close();
        assert_eq!(Rc::strong_count(&alive), 1);
    }

    #[test]
    fn handlers_share_a_descriptor() {
        let run_loop = Rc::new(HostRunLoop::new());
        let alive = Rc::new(());
        let (mut near, far) = UnixStream::pair().unwrap();
        let [first, second] = [(); 2].map(|()| handler(&run_loop, false, &alive));
        for handler in [&first, &second] {
            assert_eq!(
                run_loop.add_events(handler.to_com_ptr(), far.as_raw_fd()),
                kResultOk
            );
        }
        run_loop.service();
        assert_eq!(first.calls.get(), 0, "no data");
        near.write_all(b"x").unwrap();
        run_loop.service();
        let events = first.to_com_ptr::<IEventHandler>().unwrap();
        assert_eq!(run_loop.remove_events(events.as_ptr()), kResultOk);
        assert_eq!(run_loop.remove_events(events.as_ptr()), kInvalidArgument);
        run_loop.service();
        assert_eq!((first.calls.get(), second.calls.get()), (1, 2));
    }

    #[test]
    fn a_closed_run_loop_and_other_threads_get_nothing() {
        let run_loop = Rc::new(HostRunLoop::new());
        let alive = Rc::new(());
        let late = handler(&run_loop, false, &alive);
        assert_eq!(run_loop.add_timer(None, 1), kInvalidArgument);
        run_loop.close();
        assert_eq!(run_loop.add_timer(late.to_com_ptr(), 1), kResultFalse);
        assert_eq!(run_loop.add_events(late.to_com_ptr(), 0), kResultFalse);

        // The run loop of a thread that ended has another main thread.
        let foreign = HostRunLoop {
            main_thread: std::thread::spawn(|| std::thread::current().id())
                .join()
                .unwrap(),
            ..HostRunLoop::new()
        };
        assert!(!foreign.on_main_thread());
        assert_eq!(foreign.add_timer(late.to_com_ptr(), 1), kResultFalse);
        assert_eq!(foreign.remove_timer(late.me.get()), kResultFalse);
    }
}
