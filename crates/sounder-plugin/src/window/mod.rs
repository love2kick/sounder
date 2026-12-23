//! The parent window of a plugin window.
//!
//! Most plugins draw their controls into a window that the host makes.
//! [`WindowSystem`] is the connection to the window system of the desktop, and
//! [`ParentWindow`] is the window: with a title, a size, a close button and
//! events that the host reads without a wait. This module knows no plugin
//! format.
//!
//! The windows work with X11 on Linux (also with XWayland in a Wayland
//! session). On other systems [`WindowSystem::connect`] gives an error with
//! a text for the user.

#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "linux")]
pub(crate) use x11::{ParentWindow, WindowSystem};

#[cfg(not(target_os = "linux"))]
mod unsupported;
#[cfg(not(target_os = "linux"))]
pub(crate) use unsupported::{ParentWindow, WindowSystem};

/// The largest side of a window, in pixels.
pub(crate) const MAX_SIDE: u32 = 16_384;

/// Where plugin windows open.
///
/// The host opens no window before it gets a desktop: a console run, an MCP
/// server and the tests have none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Desktop {
    /// The X display, for example `:97`. `None` is the display of the
    /// environment (`DISPLAY`). Tests use it.
    pub display: Option<String>,
    /// The X11 ID of the main window of Sounder. The plugin windows stay over
    /// it. `None` if Sounder is not an X11 window.
    pub main_window: Option<u32>,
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
pub(crate) struct WindowSpec<'a> {
    pub(crate) title: &'a str,
    /// The size of the content in pixels.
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
pub(crate) enum WindowEvent {
    /// The user closed the window, or the window is gone.
    Close,
    /// The window has this size now, in pixels.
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
}
