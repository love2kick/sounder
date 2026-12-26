//! The parent window of a plugin on X11.
//!
//! Each window has its own connection to the X server. Thus an error or a
//! long queue of one plugin window does not reach the main window or another
//! plugin window.

use x11rb::connection::Connection;
use x11rb::errors::ReplyOrIdError;
use x11rb::properties::{AspectRatio, WmHints, WmSizeHints, WmSizeHintsSpecification};
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt as _, CreateWindowAux,
    EventMask, KeyButMask, PropMode, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::{Desktop, ResizeRule, WindowEvent, WindowSpec, checked_size, raw_handle};
use crate::PluginError;

/// The pixels for each inch at the scale 1.0.
const BASE_DPI: f64 = 96.0;

/// The key symbol of Space.
const SPACE: u32 = 0x20;

x11rb::atom_manager! {
    /// The atoms of a plugin window.
    Atoms: AtomsCookie {
        WM_PROTOCOLS,
        WM_DELETE_WINDOW,
        UTF8_STRING,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DIALOG,
        _NET_ACTIVE_WINDOW,
    }
}

/// The connection to an X server.
pub(crate) struct WindowSystem {
    connection: RustConnection,
    screen: usize,
}

impl WindowSystem {
    /// Connect to the X server of `desktop`.
    ///
    /// # Errors
    ///
    /// Gives a text for the user if there is no X server, for example in a
    /// Wayland session without XWayland.
    pub(crate) fn connect(desktop: &Desktop) -> Result<Self, PluginError> {
        let (connection, screen) = x11rb::connect(desktop.display.as_deref()).map_err(|error| {
            tracing::warn!(%error, "No connection to an X server");
            PluginError::Window(
                "windows of plugins need X11, and no X server answers. In a Wayland session, \
                     install XWayland"
                    .into(),
            )
        })?;
        ignore_x_errors();
        Ok(Self { connection, screen })
    }

    /// The scale of the desktop for the plugin (1.0 is 96 dots for each inch).
    pub(crate) fn scale(&self) -> Option<f64> {
        let scale = x11rb::resource_manager::new_from_default(&self.connection)
            .ok()
            .and_then(|resources| resources.get_value::<f64>("Xft.dpi", "").ok().flatten())
            .map_or(1.0, scale_of_dpi);
        Some(scale)
    }

    /// Make the window of `spec`. It shows after [`ParentWindow::show`].
    ///
    /// # Errors
    ///
    /// Gives an error if the X server refuses the window.
    pub(crate) fn open(self, spec: &WindowSpec<'_>) -> Result<ParentWindow, PluginError> {
        self.try_open(spec)
            .map_err(|error| PluginError::Window(format!("the X server gave no window: {error}")))
    }

    fn try_open(self, spec: &WindowSpec<'_>) -> Result<ParentWindow, ReplyOrIdError> {
        let connection = self.connection;
        let screen = &connection.setup().roots[self.screen];
        let (root, black) = (screen.root, screen.black_pixel);
        let atoms = Atoms::new(&connection)?.reply()?;
        let size = checked_size(spec.size);
        // The window ID can be from another display (XWayland beside a native
        // Wayland window): then the middle of the screen is the place.
        let main = spec.main_window.and_then(|main| {
            let geometry = connection.get_geometry(main).ok()?.reply().ok()?;
            let at = connection
                .translate_coordinates(main, root, 0, 0)
                .ok()?
                .reply()
                .ok()?;
            Some((
                main,
                (i32::from(at.dst_x), i32::from(at.dst_y)),
                (u32::from(geometry.width), u32::from(geometry.height)),
            ))
        });
        let around = main.map_or(
            (
                (0, 0),
                (
                    u32::from(screen.width_in_pixels),
                    u32::from(screen.height_in_pixels),
                ),
            ),
            |(_, at, size)| (at, size),
        );
        let place = spec.place.unwrap_or_else(|| middle(around, size));

        let window = connection.generate_id()?;
        connection
            .create_window(
                x11rb::COPY_DEPTH_FROM_PARENT,
                window,
                root,
                place.0 as i16,
                place.1 as i16,
                size.0 as u16,
                size.1 as u16,
                0,
                WindowClass::INPUT_OUTPUT,
                x11rb::COPY_FROM_PARENT,
                &CreateWindowAux::new()
                    .background_pixel(black)
                    .event_mask(EventMask::STRUCTURE_NOTIFY | EventMask::KEY_PRESS),
            )?
            .check()?;
        let title = spec.title.as_bytes();
        connection.change_property8(
            PropMode::REPLACE,
            window,
            AtomEnum::WM_NAME,
            atoms.UTF8_STRING,
            title,
        )?;
        connection.change_property8(
            PropMode::REPLACE,
            window,
            atoms._NET_WM_NAME,
            atoms.UTF8_STRING,
            title,
        )?;
        connection.change_property32(
            PropMode::REPLACE,
            window,
            atoms.WM_PROTOCOLS,
            AtomEnum::ATOM,
            &[atoms.WM_DELETE_WINDOW],
        )?;
        connection.change_property32(
            PropMode::REPLACE,
            window,
            atoms._NET_WM_WINDOW_TYPE,
            AtomEnum::ATOM,
            &[atoms._NET_WM_WINDOW_TYPE_DIALOG],
        )?;
        // The process ID has a meaning only with the name of the computer.
        if let Ok(host) = std::fs::read_to_string("/proc/sys/kernel/hostname") {
            connection.change_property32(
                PropMode::REPLACE,
                window,
                atoms._NET_WM_PID,
                AtomEnum::CARDINAL,
                &[std::process::id()],
            )?;
            connection.change_property8(
                PropMode::REPLACE,
                window,
                AtomEnum::WM_CLIENT_MACHINE,
                AtomEnum::STRING,
                host.trim_end().as_bytes(),
            )?;
        }
        connection.change_property8(
            PropMode::REPLACE,
            window,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            b"sounder-plugin\0sounder\0",
        )?;
        let mut hints = WmHints::new();
        hints.input = Some(true);
        hints.set(&connection, window)?;
        if let Some((main, ..)) = main {
            connection.change_property32(
                PropMode::REPLACE,
                window,
                AtomEnum::WM_TRANSIENT_FOR,
                AtomEnum::WINDOW,
                &[main],
            )?;
        }
        let keys = space_keys(&connection)?;
        let window = ParentWindow {
            connection,
            window,
            root,
            atoms,
            resize: spec.resize,
            space_keys: keys,
        };
        window.set_size_hints(size, spec.place)?;
        window.connection.sync()?;
        Ok(window)
    }
}

/// A window that holds the window of a plugin.
///
/// Dropping it closes the window. The plugin must let its own window go before.
pub(crate) struct ParentWindow {
    connection: RustConnection,
    window: Window,
    root: Window,
    atoms: Atoms,
    resize: ResizeRule,
    /// The key codes of Space.
    space_keys: Vec<u8>,
}

impl ParentWindow {
    /// The X11 ID of the window.
    pub(crate) fn id(&self) -> u32 {
        self.window
    }

    /// The window in the form of the plugin formats.
    pub(crate) fn handle(&self) -> *mut std::ffi::c_void {
        raw_handle(self.id())
    }

    /// Show the window.
    pub(crate) fn show(&self) {
        self.quiet(|| {
            self.connection.map_window(self.window)?;
            Ok(self.connection.sync()?)
        });
    }

    /// Bring the window to the front and give it the keyboard.
    pub(crate) fn activate(&self) {
        self.quiet(|| {
            // 1: the request comes from a normal program.
            let message = ClientMessageEvent::new(
                32,
                self.window,
                self.atoms._NET_ACTIVE_WINDOW,
                [1, x11rb::CURRENT_TIME, 0, 0, 0],
            );
            self.connection.map_window(self.window)?;
            self.connection.configure_window(
                self.window,
                &ConfigureWindowAux::new().stack_mode(x11rb::protocol::xproto::StackMode::ABOVE),
            )?;
            self.connection.send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                message,
            )?;
            Ok(self.connection.flush()?)
        });
    }

    /// Change the size of the window.
    pub(crate) fn set_size(&self, size: (u32, u32)) {
        let size = checked_size(size);
        self.quiet(|| {
            self.set_size_hints(size, None)?;
            self.connection.configure_window(
                self.window,
                &ConfigureWindowAux::new().width(size.0).height(size.1),
            )?;
            Ok(self.connection.flush()?)
        });
    }

    /// The place of the content on the screen, or `None` if the window is gone.
    pub(crate) fn place(&self) -> Option<(i32, i32)> {
        let place = self
            .connection
            .translate_coordinates(self.window, self.root, 0, 0)
            .ok()?
            .reply()
            .ok()?;
        Some((i32::from(place.dst_x), i32::from(place.dst_y)))
    }

    /// Give the events since the last call. Does not wait. Of more than one
    /// new size, only the last one comes.
    pub(crate) fn events(&self) -> Vec<WindowEvent> {
        let mut events = Vec::new();
        let mut size = None;
        loop {
            match self.connection.poll_for_event() {
                Ok(Some(event)) => match event {
                    Event::ClientMessage(message)
                        if message.window == self.window
                            && message.data.as_data32()[0] == self.atoms.WM_DELETE_WINDOW =>
                    {
                        events.push(WindowEvent::Close);
                    }
                    Event::DestroyNotify(event) if event.window == self.window => {
                        events.push(WindowEvent::Close);
                    }
                    Event::ConfigureNotify(event) if event.window == self.window => {
                        size = Some((u32::from(event.width), u32::from(event.height)));
                    }
                    Event::KeyPress(event)
                        if self.space_keys.contains(&event.detail)
                            && !event.state.intersects(
                                KeyButMask::CONTROL | KeyButMask::MOD1 | KeyButMask::MOD4,
                            ) =>
                    {
                        events.push(WindowEvent::Space);
                    }
                    // An error of a request to a window that is gone, and
                    // events that need no answer.
                    _ => {}
                },
                Ok(None) => break,
                Err(error) => {
                    tracing::warn!(%error, "The X server closed a plugin window");
                    events.push(WindowEvent::Close);
                    break;
                }
            }
        }
        events.extend(size.map(|(width, height)| WindowEvent::Resized(width, height)));
        events
    }

    /// Tell the window manager the sizes that the window can have.
    fn set_size_hints(
        &self,
        size: (u32, u32),
        place: Option<(i32, i32)>,
    ) -> Result<(), x11rb::errors::ConnectionError> {
        let (width, height) = (size.0 as i32, size.1 as i32);
        let mut hints = WmSizeHints::new();
        hints.size = Some((WmSizeHintsSpecification::ProgramSpecified, width, height));
        // Static: the place is the place of the content, without the title bar.
        hints.win_gravity = Some(x11rb::protocol::xproto::Gravity::STATIC);
        hints.position = place.map(|(x, y)| (WmSizeHintsSpecification::UserSpecified, x, y));
        match self.resize {
            ResizeRule::Fixed => {
                hints.min_size = Some((width, height));
                hints.max_size = Some((width, height));
            }
            ResizeRule::Free => {}
            ResizeRule::Ratio(w, h) => {
                let ratio = AspectRatio::new(w as i32, h as i32);
                hints.aspect = Some((ratio, ratio));
            }
        }
        hints
            .set_normal_hints(&self.connection, self.window)
            .map(|_| ())
    }

    /// Send requests. An error needs no answer: the window is gone then, and
    /// [`Self::events`] tells it.
    fn quiet(&self, send: impl FnOnce() -> Result<(), ReplyOrIdError>) {
        if let Err(error) = send() {
            tracing::debug!(%error, "A request for a plugin window failed");
        }
    }
}

impl Drop for ParentWindow {
    fn drop(&mut self) {
        self.quiet(|| {
            self.connection.destroy_window(self.window)?;
            Ok(self.connection.sync()?)
        });
    }
}

/// Give the scale for `dpi` dots for each inch.
fn scale_of_dpi(dpi: f64) -> f64 {
    if dpi.is_finite() && dpi > 0.0 {
        (dpi / BASE_DPI).clamp(0.5, 8.0)
    } else {
        1.0
    }
}

/// Give the place of a window of `size` in the middle of the area (place and
/// size), not above or left of the screen.
fn middle(((x, y), area): ((i32, i32), (u32, u32)), size: (u32, u32)) -> (i32, i32) {
    let side = |start: i32, area: u32, size: u32| (start + (area as i32 - size as i32) / 2).max(0);
    (side(x, area.0, size.0), side(y, area.1, size.1))
}

/// Give the key codes of Space on this keyboard.
fn space_keys(connection: &RustConnection) -> Result<Vec<u8>, ReplyOrIdError> {
    let (first, last) = (
        connection.setup().min_keycode,
        connection.setup().max_keycode,
    );
    let mapping = connection
        .get_keyboard_mapping(first, last - first + 1)?
        .reply()?;
    let each = usize::from(mapping.keysyms_per_keycode).max(1);
    Ok((first..=last)
        .zip(mapping.keysyms.chunks(each))
        .filter(|(_, symbols)| symbols.first() == Some(&SPACE))
        .map(|(code, _)| code)
        .collect())
}

/// Keep this process alive after an X error of a plugin.
///
/// Many plugins use the library Xlib. Its standard error handler ends the
/// process, for example when a plugin draws into a window that is gone. A
/// handler that somebody set before, for example the main window, stays.
fn ignore_x_errors() {
    use std::ffi::{c_int, c_void};
    use std::sync::Once;
    type Handler = unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int;

    unsafe extern "C" fn ignore(_display: *mut c_void, _error: *mut c_void) -> c_int {
        0
    }

    // One time: a plugin can set its own handler later.
    static SET: Once = Once::new();
    // SAFETY: the library is the system Xlib, and `XSetErrorHandler` has this
    // signature: it gives the old handler, and `None` sets the standard one.
    // Our handler reads nothing. The library stays loaded until the process
    // ends, so the handler stays valid.
    SET.call_once(|| unsafe {
        let Ok(library) = libloading::Library::new("libX11.so.6") else {
            // Without the library no plugin uses it.
            return;
        };
        if let Ok(set) = library
            .get::<unsafe extern "C" fn(Option<Handler>) -> Option<Handler>>(b"XSetErrorHandler\0")
        {
            let old = set(None);
            let standard = set(old);
            if old.map(|f| f as usize) == standard.map(|f| f as usize) {
                set(Some(ignore));
            }
        }
        std::mem::forget(library);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_comes_from_the_dots_for_each_inch() {
        assert_eq!(scale_of_dpi(96.0), 1.0);
        assert_eq!(scale_of_dpi(192.0), 2.0);
        assert_eq!(scale_of_dpi(0.0), 1.0);
        assert_eq!(scale_of_dpi(f64::NAN), 1.0);
        assert_eq!(scale_of_dpi(1.0e9), 8.0);
    }

    #[test]
    fn a_new_window_is_in_the_middle_of_the_main_window() {
        assert_eq!(middle(((100, 50), (1000, 800)), (400, 200)), (400, 350));
        // A window larger than the main window keeps its title bar on the screen.
        assert_eq!(middle(((0, 0), (300, 200)), (800, 600)), (0, 0));
    }

    #[test]
    fn a_display_that_does_not_answer_gives_a_text_for_the_user() {
        let desktop = Desktop {
            display: Some("/no/such/socket:0".into()),
            main_window: None,
        };
        let error = WindowSystem::connect(&desktop).err().expect("no display");
        assert!(error.to_string().contains("XWayland"), "{error}");
    }
}
