//! The X11 form of the slider window.

use std::os::fd::AsRawFd;
use std::sync::atomic::Ordering;

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    ButtonIndex, ConfigureWindowAux, ConnectionExt, CreateGCAux, CreateWindowAux, EventMask,
    Rectangle, WindowClass,
};
use x11rb::rust_connection::RustConnection;

use super::{OPEN_WINDOWS, SLIDER_COLOR, SliderEvent, TEST_DISPLAY, WINDOW_EXIT_CODE};

/// The type of the parent window.
pub(crate) type ParentId = u32;

/// An open window. It closes when it drops.
pub(crate) struct SliderWindow {
    connection: RustConnection,
    window: u32,
    gc: u32,
    /// The white color and the font of the scale and its text.
    text_gc: u32,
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
        let text_gc = connection.generate_id().ok()?;
        let font = connection.generate_id().ok()?;
        let white = CreateGCAux::new().foreground(0x00ff_ffff).font(font);
        // Each X server has the font "fixed".
        connection.open_font(font, b"fixed").ok()?;
        connection.create_gc(text_gc, window, &white).ok()?;
        connection.close_font(font).ok()?;
        connection.map_window(window).ok()?;
        connection.flush().ok()?;
        OPEN_WINDOWS.fetch_add(1, Ordering::SeqCst);
        Some(Self {
            connection,
            window,
            gc,
            text_gc,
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
        let (width, height) = (size.0, size.1 as i16);
        let slider = Rectangle {
            x: 0,
            y: 0,
            width: (f64::from(width) * position) as u16,
            height: size.1 as u16 / 2,
        };
        // A tick for each 10 % under the slider.
        let ticks: [Rectangle; 11] = std::array::from_fn(|tenth| Rectangle {
            x: (width.saturating_sub(1) * tenth as u32 / 10) as i16,
            y: height / 2 + 2,
            width: 1,
            height: 8,
        });
        let texts = [
            (height - 28, "Test plugin of Sounder".to_owned()),
            (height - 10, format!("Level {:.0} %", position * 100.0)),
        ];
        let (connection, window) = (&self.connection, self.window);
        let _ = connection.clear_area(false, window, 0, 0, 0, 0);
        let _ = connection.poly_fill_rectangle(window, self.gc, &[slider]);
        let _ = connection.poly_fill_rectangle(window, self.text_gc, &ticks);
        for (y, text) in texts {
            let _ = connection.image_text8(window, self.text_gc, 10, y, text.as_bytes());
        }
        let _ = connection.flush();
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
