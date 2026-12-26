//! The window of the test plugins: one slider, for CLAP and for VST3.
//!
//! The window does what the windows of real plugins do: it lives inside the
//! window of the host and draws in a timer. On Linux it reads its own X11 connection
//! when the host calls the file descriptor. On Windows it gets its events from the
//! message loop of the host. On macOS it is an `NSView`, and its VST3 form draws in a timer of
//! the run loop.
//!
//! It shows a slider, a scale and the level as a text.
//!
//! - Drag with button 1: move the slider.
//! - Button 2: stop the process at once, like a crash.
//! - Button 3: the plugin asks the host for the size [`BIG_SIZE`].

use std::sync::atomic::AtomicU32;

#[cfg(target_os = "macos")]
mod cocoa;
#[cfg(windows)]
mod win32;
#[cfg(target_os = "linux")]
mod x11;

#[cfg(target_os = "macos")]
pub(crate) use cocoa::{ParentId, RunLoopTimer, SliderWindow};
#[cfg(windows)]
pub use win32::hidden_desktop;
#[cfg(windows)]
pub(crate) use win32::{ParentId, SliderWindow};
#[cfg(target_os = "linux")]
pub(crate) use x11::{ParentId, SliderWindow};

/// The size of a new window in pixels, or in points on macOS.
pub const START_SIZE: (u32, u32) = (360, 150);

/// The size that the plugin asks for after a click with button 3.
pub const BIG_SIZE: (u32, u32) = (480, 200);

/// The smallest size of the window.
pub const SMALL_SIZE: (u32, u32) = (120, 60);

/// The color of the slider (RGB).
pub const SLIDER_COLOR: u32 = 0x00_ff_80_00;

/// The exit code after a click with button 2.
pub const WINDOW_EXIT_CODE: i32 = 42;

/// The environment variable with the X display of the tests (Linux). The plugins use
/// it before `DISPLAY`: a test never draws on the display of the user.
pub const TEST_DISPLAY: &str = "SOUNDER_TEST_DISPLAY";

/// The number of open slider windows of this library in this process.
pub static OPEN_WINDOWS: AtomicU32 = AtomicU32::new(0);

/// An action of the user in the window.
#[derive(Clone, Copy)]
pub(crate) enum SliderEvent {
    /// Button 1 is down at this place (pixels from the left).
    Press(i16),
    /// The pointer moved to this place with button 1 down.
    Move(i16),
    /// Button 1 is up.
    Release,
    /// Button 3 is down.
    Big,
}
