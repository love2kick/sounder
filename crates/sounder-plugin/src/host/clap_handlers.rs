//! The CLAP host of Sounder: the calls that a CLAP plugin makes, and the data they set.
//!
//! A call only notes a wish of the plugin. The next poll of the main thread does it (see
//! `clap_calls`).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::ThreadId;
use std::time::Duration;

use clack_extensions::audio_ports::PluginAudioPorts;
use clack_extensions::gui::{GuiSize, HostGui, HostGuiImpl, PluginGui};
use clack_extensions::latency::{HostLatency, HostLatencyImpl, PluginLatency};
use clack_extensions::params::{
    HostParams, HostParamsImplMainThread, HostParamsImplShared, ParamClearFlags, ParamRescanFlags,
    PluginParams,
};
#[cfg(target_os = "linux")]
use clack_extensions::posix_fd::{FdFlags, HostPosixFd, HostPosixFdImpl, PluginPosixFd};
use clack_extensions::state::{HostState, HostStateImpl, PluginState};
use clack_extensions::timer::{HostTimer, HostTimerImpl, PluginTimer, TimerId};
use clack_host::prelude::*;
use sounder_synths::live_step::PluginLiveStep;
use sounder_synths::live_view::PluginLiveView;

#[cfg(target_os = "linux")]
use crate::run_loop::FdEvents;
use crate::run_loop::RunLoop;
use crate::window::MAX_SIDE;

/// The host type of Sounder for `clack-host`.
pub struct SounderHost;

impl HostHandlers for SounderHost {
    type Shared<'a> = SharedState;
    type MainThread<'a> = MainState<'a>;
    type AudioProcessor<'a> = ();

    fn declare_extensions(builder: &mut HostExtensions<Self>, _shared: &SharedState) {
        builder
            .register::<HostParams>()
            .register::<HostState>()
            .register::<HostLatency>()
            .register::<HostTimer>()
            .register::<HostGui>();
        #[cfg(target_os = "linux")]
        builder.register::<HostPosixFd>();
    }
}

/// The plugin extensions that Sounder uses.
#[derive(Clone, Copy)]
pub(crate) struct Extensions {
    pub(super) params: Option<PluginParams>,
    pub(super) state: Option<PluginState>,
    pub(super) latency: Option<PluginLatency>,
    pub(super) audio_ports: Option<PluginAudioPorts>,
    pub(crate) gui: Option<PluginGui>,
    pub(super) timer: Option<PluginTimer>,
    pub(super) live_step: Option<PluginLiveStep>,
    pub(super) live_view: Option<PluginLiveView>,
    #[cfg(target_os = "linux")]
    pub(super) posix_fd: Option<PluginPosixFd>,
}

/// The host data that all threads of a plugin share.
pub struct SharedState {
    pub(super) main_thread: ThreadId,
    pub(super) callback: AtomicBool,
    pub(super) restart: AtomicBool,
    /// The plugin asked for a restart on the main thread (see
    /// [`super::clap_plugin::ClapPlugin`]).
    pub(super) restart_main: AtomicBool,
    pub(super) gui_closed: AtomicBool,
    /// The size that the plugin asks for its window (width, then height in the
    /// low half), or 0.
    pub(super) gui_size: AtomicU64,
    pub(super) gui_show: AtomicBool,
    pub(super) extensions: OnceLock<Extensions>,
}

impl SharedState {
    pub(super) fn new() -> Self {
        Self {
            main_thread: std::thread::current().id(),
            callback: AtomicBool::new(false),
            restart: AtomicBool::new(false),
            restart_main: AtomicBool::new(false),
            gui_closed: AtomicBool::new(false),
            gui_size: AtomicU64::new(0),
            gui_show: AtomicBool::new(false),
            extensions: OnceLock::new(),
        }
    }

    pub(super) fn extensions(&self) -> Option<Extensions> {
        self.extensions.get().copied()
    }
}

impl<'a> SharedHandler<'a> for SharedState {
    fn initializing(&self, instance: InitializingPluginHandle<'a>) {
        let _ = self.extensions.set(Extensions {
            params: instance.get_extension(),
            state: instance.get_extension(),
            latency: instance.get_extension(),
            audio_ports: instance.get_extension(),
            gui: instance.get_extension(),
            timer: instance.get_extension(),
            live_step: instance.get_extension(),
            live_view: instance.get_extension(),
            #[cfg(target_os = "linux")]
            posix_fd: instance.get_extension(),
        });
    }

    fn request_restart(&self) {
        if std::thread::current().id() == self.main_thread {
            self.restart_main.store(true, Ordering::Release);
        } else {
            self.restart.store(true, Ordering::Release);
        }
    }

    fn request_process(&self) {}

    fn request_callback(&self) {
        self.callback.store(true, Ordering::Release);
    }
}

impl HostParamsImplShared for SharedState {
    fn request_flush(&self) {}
}

impl HostGuiImpl for SharedState {
    fn resize_hints_changed(&self) {}

    fn request_resize(&self, size: GuiSize) -> Result<(), HostError> {
        let sides = 1..=MAX_SIDE;
        if !sides.contains(&size.width) || !sides.contains(&size.height) {
            return Err(HostError::Message("the window size is not possible"));
        }
        // Any thread can call this: the next poll of the main thread does it.
        let size = u64::from(size.width) << 32 | u64::from(size.height);
        self.gui_size.store(size, Ordering::Release);
        Ok(())
    }

    fn request_show(&self) -> Result<(), HostError> {
        self.gui_show.store(true, Ordering::Release);
        Ok(())
    }

    fn request_hide(&self) -> Result<(), HostError> {
        // A hidden window has no use here: it closes, and the user opens it again.
        self.gui_closed.store(true, Ordering::Release);
        Ok(())
    }

    fn closed(&self, _was_destroyed: bool) {
        self.gui_closed.store(true, Ordering::Release);
    }
}

/// The host data of the main (UI) thread of a plugin.
pub struct MainState<'a> {
    pub(super) shared: &'a SharedState,
    pub(super) run_loop: RunLoop,
}

impl<'a> MainThreadHandler<'a> for MainState<'a> {}

impl HostParamsImplMainThread for MainState<'_> {
    fn rescan(&self, _flags: ParamRescanFlags) {}

    fn clear(&self, _param_id: ClapId, _flags: ParamClearFlags) {}
}

impl HostStateImpl for MainState<'_> {
    fn mark_dirty(&self) {}
}

impl HostLatencyImpl for MainState<'_> {
    fn changed(&self) {
        // A new latency needs a new render graph: the host restarts the plugin.
        self.shared.restart_main.store(true, Ordering::Release);
    }
}

impl HostTimerImpl for MainState<'_> {
    fn register_timer(&self, period_ms: u32) -> Result<TimerId, HostError> {
        let period = Duration::from_millis(u64::from(period_ms));
        Ok(TimerId(self.run_loop.add_timer(period)))
    }

    fn unregister_timer(&self, timer_id: TimerId) -> Result<(), HostError> {
        self.run_loop.remove_timer(timer_id.0);
        Ok(())
    }
}

#[cfg(target_os = "linux")]
impl HostPosixFdImpl for MainState<'_> {
    fn register_fd(&self, fd: i32, flags: FdFlags) -> Result<(), HostError> {
        self.run_loop.watch_fd(fd, fd_events(flags));
        Ok(())
    }

    fn modify_fd(&self, fd: i32, flags: FdFlags) -> Result<(), HostError> {
        self.run_loop.watch_fd(fd, fd_events(flags));
        Ok(())
    }

    fn unregister_fd(&self, fd: i32) -> Result<(), HostError> {
        self.run_loop.forget_fd(fd);
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn fd_events(flags: FdFlags) -> FdEvents {
    FdEvents {
        read: flags.contains(FdFlags::READ),
        write: flags.contains(FdFlags::WRITE),
        error: flags.contains(FdFlags::ERROR),
    }
}
