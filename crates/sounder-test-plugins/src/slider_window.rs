//! The X11 window of the test plugins: one slider, for CLAP and for VST3.
//!
//! The window does what the windows of real plugins do: it lives inside the
//! window of the host, reads its own X11 connection when the host calls the
//! file descriptor, and draws in a timer.
//!
//! - Drag with button 1: move the slider.
//! - Button 2: stop the process at once, like a crash.
//! - Button 3: the plugin asks the host for the size [`BIG_SIZE`].

use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicU32, Ordering};

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    ButtonIndex, ConfigureWindowAux, ConnectionExt, CreateGCAux, CreateWindowAux, EventMask,
    Rectangle, WindowClass,
};
use x11rb::rust_connection::RustConnection;

/// The size of a new window in pixels.
pub const START_SIZE: (u32, u32) = (200, 100);

/// The size that the plugin asks for after a click with button 3.
pub const BIG_SIZE: (u32, u32) = (320, 160);

/// The smallest size of the window.
pub const SMALL_SIZE: (u32, u32) = (120, 60);

/// The color of the slider (RGB).
pub const SLIDER_COLOR: u32 = 0x00_ff_80_00;

/// The exit code after a click with button 2.
pub const WINDOW_EXIT_CODE: i32 = 42;

/// The environment variable with the X display of the tests. The plugins use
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

/// An open window. It closes when it drops.
pub(crate) struct SliderWindow {
    connection: RustConnection,
    window: u32,
    gc: u32,
    /// The size and the position of the last picture.
    drawn: Option<((u32, u32), f64)>,
}

impl SliderWindow {
    /// Open the window inside the X11 window `parent`.
    pub(crate) fn open(parent: u32, (width, height): (u32, u32)) -> Option<Self> {
        let display = std::env::var(TEST_DISPLAY).ok();
        let (connection, screen) = x11rb::connect(display.as_deref()).ok()?;
        let root = &connection.setup().roots[screen];
        let window = connection.generate_id().ok()?;
        let gc = connection.generate_id().ok()?;
        let events = EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::BUTTON_MOTION
            | EventMask::EXPOSURE;
        let look = CreateWindowAux::new()
            .background_pixel(0)
            .event_mask(events);
        connection
            .create_window(
                root.root_depth,
                window,
                parent,
                0,
                0,
                width as u16,
                height as u16,
                0,
                WindowClass::INPUT_OUTPUT,
                root.root_visual,
                &look,
            )
            .ok()?
            .check()
            .ok()?;
        connection
            .create_gc(gc, window, &CreateGCAux::new().foreground(SLIDER_COLOR))
            .ok()?;
        connection.map_window(window).ok()?;
        connection.flush().ok()?;
        OPEN_WINDOWS.fetch_add(1, Ordering::SeqCst);
        Some(Self {
            connection,
            window,
            gc,
            drawn: None,
        })
    }

    /// The file descriptor that has the events of the window.
    pub(crate) fn fd(&self) -> i32 {
        self.connection.stream().as_raw_fd()
    }

    /// Give the next action of the user.
    pub(crate) fn next_event(&mut self) -> Option<SliderEvent> {
        while let Ok(Some(event)) = self.connection.poll_for_event() {
            match event {
                Event::ButtonPress(event) => match ButtonIndex::from(event.detail) {
                    ButtonIndex::M1 => return Some(SliderEvent::Press(event.event_x)),
                    ButtonIndex::M2 => std::process::exit(WINDOW_EXIT_CODE),
                    ButtonIndex::M3 => return Some(SliderEvent::Big),
                    _ => {}
                },
                Event::MotionNotify(event) => return Some(SliderEvent::Move(event.event_x)),
                Event::ButtonRelease(event)
                    if ButtonIndex::from(event.detail) == ButtonIndex::M1 =>
                {
                    return Some(SliderEvent::Release);
                }
                // The window shows (again): its picture is gone.
                Event::Expose(_) => self.drawn = None,
                _ => {}
            }
        }
        None
    }

    /// Set the size of the window.
    pub(crate) fn resize(&self, (width, height): (u32, u32)) {
        let size = ConfigureWindowAux::new().width(width).height(height);
        let _ = self.connection.configure_window(self.window, &size);
        let _ = self.connection.flush();
    }

    /// Draw the slider at `position` (0 to 1) if the position or the size is new.
    pub(crate) fn draw(&mut self, size: (u32, u32), position: f64) {
        if self.drawn == Some((size, position)) {
            return;
        }
        let slider = Rectangle {
            x: 0,
            y: 0,
            width: (f64::from(size.0) * position) as u16,
            height: size.1 as u16,
        };
        let _ = self.connection.clear_area(false, self.window, 0, 0, 0, 0);
        let _ = (self.connection).poly_fill_rectangle(self.window, self.gc, &[slider]);
        let _ = self.connection.flush();
        self.drawn = Some((size, position));
    }
}

impl Drop for SliderWindow {
    fn drop(&mut self) {
        let _ = self.connection.destroy_window(self.window);
        let _ = self.connection.flush();
        OPEN_WINDOWS.fetch_sub(1, Ordering::SeqCst);
    }
}
