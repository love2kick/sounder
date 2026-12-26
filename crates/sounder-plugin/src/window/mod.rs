//! The parent window of a plugin window.
//!
//! Most plugins draw their controls into a window that the host makes.
//! [`WindowSystem`] is the connection to the window system of the desktop, and
//! [`ParentWindow`] is the window: with a title, a size, a close button and
//! events that the host reads without a wait. This module knows no plugin
//! format.
//!
//! The windows work with X11 on Linux (also with XWayland in a Wayland
//! session), with Win32 on Windows and with Cocoa on macOS. On other systems
//! [`WindowSystem::connect`] gives an error with a text for the user.
//!
//! A size is in pixels on Linux and Windows and in points on macOS, which scales the
//! content of its windows itself.

#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "linux")]
pub(crate) use x11::{ParentWindow, WindowSystem};

#[cfg(windows)]
mod win32;
#[cfg(windows)]
pub(crate) use win32::{ParentWindow, WindowSystem};

#[cfg(target_os = "macos")]
mod cocoa;
#[cfg(target_os = "macos")]
pub use cocoa::main_window_number;
#[cfg(target_os = "macos")]
pub(crate) use cocoa::{ParentWindow, WindowSystem, main_handle};

#[cfg(any(test, target_os = "macos"))]
mod area;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod unsupported;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub(crate) use unsupported::{ParentWindow, WindowSystem};

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// Tells if Sounder makes windows for plugins on this system. Without them, only a plugin
/// that makes a full window itself (a floating window) can show it.
pub(crate) const EMBEDDED_WINDOWS: bool =
    cfg!(any(target_os = "linux", target_os = "macos", windows));

/// Give the waiting messages of this thread to its windows, on Windows and macOS. On macOS,
/// also run the timers and the other work of the plugins in the run loop, for about 1 ms.
///
/// A program without an event loop (the console, a plugin process) calls it again and
/// again while a plugin runs. The thread of the main window has its own loop.
pub fn pump_messages() {
    #[cfg(windows)]
    win32::pump_messages();
    #[cfg(target_os = "macos")]
    cocoa::pump_messages();
}

/// Prepare the process for the windows of plugins. Call it at the start of the program,
/// before the first plugin loads. On Windows, the process then draws with the real pixels
/// of each screen.
pub fn prepare_process() {
    #[cfg(windows)]
    win32::use_real_pixels();
}

/// Prepare a plugin process: [`prepare_process`], and on macOS the application object that
/// each process with windows needs.
pub(crate) fn prepare_plugin_process() {
    prepare_process();
    #[cfg(target_os = "macos")]
    cocoa::prepare_plugin_process();
}

/// Do `work` and free its temporary Objective-C objects, on macOS. A loop without an event
/// loop of the system must do each turn in this function.
pub(crate) fn with_pool<T>(work: impl FnOnce() -> T) -> T {
    #[cfg(target_os = "macos")]
    return objc2::rc::autoreleasepool(|_| work());
    #[cfg(not(target_os = "macos"))]
    work()
}

/// Give the main window `id` (see [`Desktop::main_window`]) in the form of the plugin formats.
#[cfg(not(target_os = "macos"))]
pub(crate) fn main_handle(id: u32) -> Option<*mut std::ffi::c_void> {
    Some(raw_handle(id))
}

/// Give the window `id` of [`Desktop::main_window`] or `ParentWindow::id` in the form of
/// the plugin formats: the X11 ID as a pointer, or the window handle of Windows. Only
/// the low 32 bits of a window handle count, and the sign fills the others.
#[cfg(not(target_os = "macos"))]
pub(crate) fn raw_handle(id: u32) -> *mut std::ffi::c_void {
    if cfg!(windows) {
        id.cast_signed() as isize as *mut _
    } else {
        id as usize as *mut _
    }
}

/// The size of a window whose plugin tells none.
pub(crate) const DEFAULT_SIZE: (u32, u32) = (640, 480);

/// The time without a new size after which the window takes the size that the
/// plugin chose. A drag of the window edge is over then.
const SETTLE_TIME: Duration = Duration::from_millis(200);

/// The largest side of a window, in pixels.
pub(crate) const MAX_SIDE: u32 = 16_384;

/// Where plugin windows open.
///
/// The host opens no window before it gets a desktop: a console run, an MCP
/// server and the tests have none.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Desktop {
    /// The X display, for example `:97`. `None` is the display of the
    /// environment (`DISPLAY`). On Windows, the name of a desktop of the user session:
    /// `None` is the desktop that the user sees. Tests use it. macOS ignores it.
    pub display: Option<String>,
    /// The X11 ID of the main window of Sounder, or the low 32 bits of its window
    /// handle on Windows, or its window number on macOS. The plugin windows stay over it.
    /// `None` on another window system.
    pub main_window: Option<u32>,
}

/// What the host needs to open a window.
#[derive(Debug, Clone)]
pub(crate) struct WindowRequest<'a> {
    pub(crate) title: &'a str,
    pub(crate) desktop: &'a Desktop,
    /// The place of the last window of this plugin.
    pub(crate) place: Option<(i32, i32)>,
}

/// What happened in a plugin window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct WindowNews {
    /// The user closed the window.
    pub(crate) closed: bool,
    /// The user pressed Space for the transport of Sounder.
    pub(crate) space: bool,
}

/// The size that a plugin has, and the size that its window must take after
/// the user dragged the edge to a size that the plugin does not take.
#[derive(Debug)]
pub(crate) struct SizeKeeper {
    size: (u32, u32),
    /// The end of the wait for the next size of the user.
    settle: Option<Instant>,
}

impl SizeKeeper {
    /// Start with the size `size` of the plugin.
    pub(crate) fn new(size: (u32, u32)) -> Self {
        Self { size, settle: None }
    }

    /// The size that the plugin has.
    pub(crate) fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Note that the plugin chose `size` and that the window has it.
    pub(crate) fn set(&mut self, size: (u32, u32)) {
        *self = Self::new(size);
    }

    /// Note that the user gave the window the size `wish` and that the plugin took `size`.
    pub(crate) fn wished(&mut self, wish: (u32, u32), size: (u32, u32)) {
        self.size = size;
        self.settle = (size != wish).then(|| Instant::now() + SETTLE_TIME);
    }

    /// Give the size that the window must take now, one time.
    pub(crate) fn settled(&mut self) -> Option<(u32, u32)> {
        let due = self.settle.take_if(|at| *at <= Instant::now());
        due.map(|_| self.size)
    }
}

/// How the user can change the size of a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResizeRule {
    /// The size is fixed.
    Fixed,
    /// Any size.
    Free,
    /// The size keeps this ratio of width to height.
    Ratio(u32, u32),
}

/// A window to open.
#[derive(Debug, Clone)]
#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos", windows)),
    expect(dead_code, reason = "no plugin windows on this system")
)]
pub(crate) struct WindowSpec<'a> {
    pub(crate) title: &'a str,
    /// The size of the content.
    pub(crate) size: (u32, u32),
    pub(crate) resize: ResizeRule,
    /// The main window (see [`Desktop::main_window`]).
    pub(crate) main_window: Option<u32>,
    /// The place of the content on the screen, or `None` for the middle of
    /// the main window.
    pub(crate) place: Option<(i32, i32)>,
}

/// An event of a [`ParentWindow`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(any(target_os = "linux", target_os = "macos", windows)),
    expect(dead_code, reason = "no plugin windows on this system")
)]
pub(crate) enum WindowEvent {
    /// The user closed the window, or the window is gone.
    Close,
    /// The content has this size now.
    Resized(u32, u32),
    /// The user pressed Space, and the plugin did not take the key.
    Space,
}

/// Give a size that a window can have.
pub(crate) fn checked_size((width, height): (u32, u32)) -> (u32, u32) {
    (width.clamp(1, MAX_SIDE), height.clamp(1, MAX_SIDE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wrong_size_becomes_a_size_that_x11_takes() {
        assert_eq!(checked_size((0, 300)), (1, 300));
        assert_eq!(checked_size((800, u32::MAX)), (800, MAX_SIDE));
    }

    #[test]
    fn a_window_takes_the_size_of_the_plugin_after_the_drag() {
        let mut keeper = SizeKeeper::new((200, 100));
        keeper.wished((210, 100), (210, 100));
        assert!(keeper.settle.is_none(), "the plugin took the size");
        keeper.wished((50, 20), (120, 60));
        assert_eq!(keeper.size(), (120, 60));
        assert_eq!(keeper.settled(), None, "the drag can go on");
        keeper.settle = Some(Instant::now());
        assert_eq!(keeper.settled(), Some((120, 60)));
        assert_eq!(keeper.settled(), None, "one time");
        keeper.wished((50, 20), (120, 60));
        keeper.set((320, 160));
        assert!(keeper.settle.is_none(), "the plugin chose another size");
    }
}
