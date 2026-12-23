//! A CLAP test effect with its own X11 window.
//!
//! The window has one slider for the level. It does what the windows of real
//! plugins do: it lives inside the window of the host, reads its X11 connection
//! when the host calls the file descriptor, and draws in a timer. Its size can
//! change, from the host and from the plugin.
//!
//! - Drag with button 1: set the level. The plugin reports the press, the
//!   values and the release.
//! - Button 2: stop the process at once, like a crash.
//! - Button 3: ask the host for the size [`BIG_SIZE`].
//!
//! Like the plugins of the JUCE library, the plugin sets its latency in the
//! activation, and asks for a restart because of it a moment later.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::CStr;
use std::os::fd::AsRawFd;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use clack_extensions::audio_ports::{AudioPortInfoWriter, PluginAudioPorts, PluginAudioPortsImpl};
use clack_extensions::gui::{
    GuiApiType, GuiConfiguration, GuiSize, HostGui, PluginGui, PluginGuiImpl, Window,
};
use clack_extensions::latency::{PluginLatency, PluginLatencyImpl};
use clack_extensions::params::{
    ParamDisplayWriter, ParamInfoWriter, PluginAudioProcessorParams, PluginMainThreadParams,
    PluginParams,
};
use clack_extensions::posix_fd::{FdFlags, HostPosixFd, PluginPosixFd, PluginPosixFdImpl};
use clack_extensions::timer::{HostTimer, PluginTimer, PluginTimerImpl, TimerId};
use clack_plugin::entry::prelude::*;
use clack_plugin::events::Pckn;
use clack_plugin::events::event_types::{
    ParamGestureBeginEvent, ParamGestureEndEvent, ParamValueEvent,
};
use clack_plugin::prelude::*;
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    ButtonIndex, ConfigureWindowAux, ConnectionExt, CreateGCAux, CreateWindowAux, EventMask,
    Rectangle, WindowClass,
};
use x11rb::rust_connection::RustConnection;

use crate::{MainThread, ParamSpec, Params};

/// The ID of the effect with a window.
pub const WINDOW_ID: &str = "org.sounder.test.window";

/// The parameter ID of the level (0 to 100).
pub const WINDOW_PARAM_LEVEL: u32 = 1;

/// The latency of the plugin in frames.
pub const WINDOW_LATENCY: u32 = 64;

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

/// The environment variable with the X display of the tests. The plugin uses
/// it before `DISPLAY`: a test never draws on the display of the user.
pub const TEST_DISPLAY: &str = "SOUNDER_TEST_DISPLAY";

/// The number of windows of this plugin that are open in this process.
pub static OPEN_WINDOWS: AtomicU32 = AtomicU32::new(0);

const PARAMS: [ParamSpec; 1] = [ParamSpec {
    id: WINDOW_PARAM_LEVEL,
    name: "Level",
    min: 0.0,
    max: 100.0,
    default: 20.0,
    stepped: false,
}];

/// Describe the plugin for the factory.
pub(crate) fn descriptor() -> PluginDescriptor {
    PluginDescriptor::new(WINDOW_ID, "Sounder Test Window")
        .with_vendor("Sounder")
        .with_version("1.0.0")
        .with_features([c"audio-effect", c"stereo"])
}

/// Make an instance of the plugin.
pub(crate) fn new<'a>(host: HostInfo<'a>, descriptor: &'a PluginDescriptor) -> PluginInstance<'a> {
    PluginInstance::new::<WindowPlugin>(
        host,
        descriptor,
        |_| {
            Ok(WindowShared {
                params: Params::new(&PARAMS),
                edits: Mutex::new(VecDeque::with_capacity(EDITS)),
                latency: AtomicU32::new(0),
            })
        },
        |host, shared| {
            Ok(WindowMain {
                base: MainThread {
                    params: &shared.params,
                    latency: 0,
                    has_input: true,
                },
                shared,
                host,
                size: Cell::new(START_SIZE),
                view: RefCell::new(None),
            })
        },
    )
}

/// The room for edits that wait for the audio thread.
const EDITS: usize = 1024;

/// A step of a drag on the slider.
#[derive(Clone, Copy)]
enum Edit {
    Press,
    Value(f64),
    Release,
}

/// The data that the window and the audio thread share.
pub struct WindowShared {
    params: Params,
    edits: Mutex<VecDeque<Edit>>,
    latency: AtomicU32,
}

impl PluginShared<'_> for WindowShared {}

/// The effect with a window.
pub struct WindowPlugin;

impl Plugin for WindowPlugin {
    type AudioProcessor<'a> = WindowProcessor<'a>;
    type Shared<'a> = WindowShared;
    type MainThread<'a> = WindowMain<'a>;

    fn declare_extensions(builder: &mut PluginExtensions<Self>, _shared: Option<&WindowShared>) {
        builder
            .register::<PluginAudioPorts>()
            .register::<PluginParams>()
            .register::<PluginLatency>()
            .register::<PluginGui>()
            .register::<PluginTimer>()
            .register::<PluginPosixFd>();
    }
}

/// The open window.
struct View {
    connection: RustConnection,
    window: u32,
    gc: u32,
    timer: TimerId,
    /// The size and the level of the last picture.
    drawn: Option<((u32, u32), f64)>,
}

/// The main thread part of the effect with a window.
pub struct WindowMain<'a> {
    base: MainThread<'a>,
    shared: &'a WindowShared,
    host: HostMainThreadHandle<'a>,
    size: Cell<(u32, u32)>,
    view: RefCell<Option<View>>,
}

impl<'a> PluginMainThread<'a, WindowShared> for WindowMain<'a> {
    fn on_main_thread(&self) {
        self.host.request_restart();
    }
}

impl WindowMain<'_> {
    /// Open the window inside `parent`.
    fn open_view(&self, parent: u32) -> Option<View> {
        let display = std::env::var(TEST_DISPLAY).ok();
        let (connection, screen) = x11rb::connect(display.as_deref()).ok()?;
        let root = &connection.setup().roots[screen];
        let window = connection.generate_id().ok()?;
        let gc = connection.generate_id().ok()?;
        let events = EventMask::BUTTON_PRESS
            | EventMask::BUTTON_RELEASE
            | EventMask::BUTTON_MOTION
            | EventMask::EXPOSURE;
        let (width, height) = self.size.get();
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
        let fd = connection.stream().as_raw_fd();
        let fds: HostPosixFd = self.host.get_extension()?;
        fds.register_fd(&self.host, fd, FdFlags::READ).ok()?;
        let timers: HostTimer = self.host.get_extension()?;
        let timer = timers.register_timer(&self.host, 16).ok()?;
        OPEN_WINDOWS.fetch_add(1, Ordering::SeqCst);
        Some(View {
            connection,
            window,
            gc,
            timer,
            drawn: None,
        })
    }

    /// Set the level from the place of the pointer and tell it to the host.
    fn drag_to(&self, x: i16) {
        let level = f64::from(x) / f64::from(self.size.get().0) * 100.0;
        self.shared.params.set(WINDOW_PARAM_LEVEL, level);
        let level = self
            .shared
            .params
            .get(WINDOW_PARAM_LEVEL)
            .unwrap_or_default();
        self.edit(Edit::Value(level));
    }

    fn edit(&self, edit: Edit) {
        if let Ok(mut edits) = self.shared.edits.lock()
            && edits.len() < EDITS
        {
            edits.push_back(edit);
        }
    }

    fn handle(&self, event: &Event) {
        match event {
            Event::ButtonPress(event) => match ButtonIndex::from(event.detail) {
                ButtonIndex::M1 => {
                    self.edit(Edit::Press);
                    self.drag_to(event.event_x);
                }
                ButtonIndex::M2 => std::process::exit(WINDOW_EXIT_CODE),
                ButtonIndex::M3 => {
                    let (width, height) = BIG_SIZE;
                    if let Some(gui) = self.host.get_extension::<HostGui>()
                        && gui.request_resize(&self.host, width, height).is_ok()
                    {
                        // The host takes the size, and does not set it again.
                        let _ = self.set_size(GuiSize { width, height });
                    }
                }
                _ => {}
            },
            // The window shows (again): its picture is gone.
            Event::Expose(_) => {
                if let Some(view) = &mut *self.view.borrow_mut() {
                    view.drawn = None;
                }
            }
            Event::MotionNotify(event) => self.drag_to(event.event_x),
            Event::ButtonRelease(event) if ButtonIndex::from(event.detail) == ButtonIndex::M1 => {
                self.edit(Edit::Release);
            }
            _ => {}
        }
    }

    /// Read the events of the window.
    fn read(&self) {
        loop {
            let event = match &*self.view.borrow() {
                Some(view) => view.connection.poll_for_event(),
                None => return,
            };
            match event {
                Ok(Some(event)) => self.handle(&event),
                _ => return,
            }
        }
    }

    /// Draw the slider if its value or the size is new.
    fn draw(&self) -> Option<()> {
        let mut view = self.view.borrow_mut();
        let view = view.as_mut()?;
        let level = self.shared.params.get(WINDOW_PARAM_LEVEL)?;
        let now = (self.size.get(), level);
        if view.drawn == Some(now) {
            return None;
        }
        let ((width, height), level) = now;
        let slider = Rectangle {
            x: 0,
            y: 0,
            width: (f64::from(width) * level / 100.0) as u16,
            height: height as u16,
        };
        let connection = &view.connection;
        connection.clear_area(false, view.window, 0, 0, 0, 0).ok()?;
        connection
            .poly_fill_rectangle(view.window, view.gc, &[slider])
            .ok()?;
        connection.flush().ok()?;
        view.drawn = Some(now);
        Some(())
    }
}

impl PluginGuiImpl for WindowMain<'_> {
    fn is_api_supported(&self, configuration: GuiConfiguration) -> bool {
        configuration.api_type == GuiApiType::X11 && !configuration.is_floating
    }

    fn get_preferred_api(&self) -> Option<GuiConfiguration<'_>> {
        Some(GuiConfiguration {
            api_type: GuiApiType::X11,
            is_floating: false,
        })
    }

    fn create(&self, _configuration: GuiConfiguration) -> Result<(), PluginError> {
        Ok(())
    }

    fn destroy(&self) {
        let Some(view) = self.view.take() else {
            return;
        };
        let fd = view.connection.stream().as_raw_fd();
        if let Some(fds) = self.host.get_extension::<HostPosixFd>() {
            let _ = fds.unregister_fd(&self.host, fd);
        }
        if let Some(timers) = self.host.get_extension::<HostTimer>() {
            let _ = timers.unregister_timer(&self.host, view.timer);
        }
        let _ = view.connection.destroy_window(view.window);
        let _ = view.connection.flush();
        OPEN_WINDOWS.fetch_sub(1, Ordering::SeqCst);
    }

    fn set_scale(&self, _scale: f64) -> Result<(), PluginError> {
        Ok(())
    }

    fn get_size(&self) -> Option<GuiSize> {
        let (width, height) = self.size.get();
        Some(GuiSize { width, height })
    }

    fn can_resize(&self) -> bool {
        true
    }

    fn adjust_size(&self, size: GuiSize) -> Option<GuiSize> {
        Some(GuiSize {
            width: size.width.max(SMALL_SIZE.0),
            height: size.height.max(SMALL_SIZE.1),
        })
    }

    fn set_size(&self, size: GuiSize) -> Result<(), PluginError> {
        self.size.set((size.width, size.height));
        if let Some(view) = &*self.view.borrow() {
            let size = ConfigureWindowAux::new()
                .width(size.width)
                .height(size.height);
            let _ = view.connection.configure_window(view.window, &size);
            let _ = view.connection.flush();
        }
        Ok(())
    }

    fn set_parent(&self, window: Window) -> Result<(), PluginError> {
        let view = window
            .as_x11_handle()
            .and_then(|parent| self.open_view(parent as u32))
            .ok_or(PluginError::Message("the window does not open"))?;
        *self.view.borrow_mut() = Some(view);
        Ok(())
    }

    fn set_transient(&self, _window: Window) -> Result<(), PluginError> {
        Err(PluginError::Message("the window does not float"))
    }

    fn show(&self) -> Result<(), PluginError> {
        Ok(())
    }

    fn hide(&self) -> Result<(), PluginError> {
        Ok(())
    }
}

impl PluginTimerImpl for WindowMain<'_> {
    fn on_timer(&self, _timer_id: TimerId) {
        self.read();
        self.draw();
    }
}

impl PluginPosixFdImpl for WindowMain<'_> {
    fn on_fd(&self, _fd: i32, _flags: FdFlags) {
        self.read();
    }
}

impl PluginLatencyImpl for WindowMain<'_> {
    fn get(&self) -> u32 {
        self.shared.latency.load(Ordering::Relaxed)
    }
}

impl PluginAudioPortsImpl for WindowMain<'_> {
    fn count(&self, is_input: bool) -> u32 {
        PluginAudioPortsImpl::count(&self.base, is_input)
    }

    fn get(&self, index: u32, is_input: bool, writer: &mut AudioPortInfoWriter) {
        PluginAudioPortsImpl::get(&self.base, index, is_input, writer);
    }
}

impl PluginMainThreadParams for WindowMain<'_> {
    fn count(&self) -> u32 {
        PluginMainThreadParams::count(&self.base)
    }

    fn get_info(&self, param_index: u32, info: &mut ParamInfoWriter) {
        self.base.get_info(param_index, info);
    }

    fn get_value(&self, param_id: ClapId) -> Option<f64> {
        self.base.get_value(param_id)
    }

    fn value_to_text(
        &self,
        param_id: ClapId,
        value: f64,
        writer: &mut ParamDisplayWriter,
    ) -> std::fmt::Result {
        self.base.value_to_text(param_id, value, writer)
    }

    fn text_to_value(&self, param_id: ClapId, text: &CStr) -> Option<f64> {
        self.base.text_to_value(param_id, text)
    }

    fn flush(&self, input: &InputEvents, output: &mut OutputEvents) {
        self.base.flush(input, output);
    }
}

/// The audio processor of the effect with a window: it passes the signal through.
pub struct WindowProcessor<'a> {
    shared: &'a WindowShared,
}

impl WindowProcessor<'_> {
    /// Tell the host the edits of the window. Does not wait for the window.
    fn report(&self, output: &mut OutputEvents) {
        let id = ClapId::new(WINDOW_PARAM_LEVEL);
        let Ok(mut edits) = self.shared.edits.try_lock() else {
            return;
        };
        for edit in edits.drain(..) {
            let _ = match edit {
                Edit::Press => output.try_push(ParamGestureBeginEvent::new(0, id)),
                Edit::Value(value) => {
                    output.try_push(ParamValueEvent::new(0, id, Pckn::match_all(), value))
                }
                Edit::Release => output.try_push(ParamGestureEndEvent::new(0, id)),
            };
        }
    }
}

impl<'a> PluginAudioProcessor<'a, WindowShared, WindowMain<'a>> for WindowProcessor<'a> {
    fn activate(
        host: HostAudioProcessorHandle<'a>,
        _main_thread: &WindowMain<'a>,
        shared: &'a WindowShared,
        _config: PluginAudioConfiguration,
    ) -> Result<Self, PluginError> {
        shared.latency.store(WINDOW_LATENCY, Ordering::Relaxed);
        host.request_callback();
        Ok(Self { shared })
    }

    fn process(
        &mut self,
        _process: Process,
        mut audio: Audio,
        events: Events,
    ) -> Result<ProcessStatus, PluginError> {
        self.shared.params.apply(events.input);
        self.report(events.output);
        let mut port = audio
            .port_pair(0)
            .ok_or(PluginError::Message("no audio port"))?;
        let mut channels = port
            .channels()?
            .into_f32()
            .ok_or(PluginError::Message("no 32-bit audio"))?;
        for pair in channels.iter_mut().take(2) {
            if let ChannelPair::InputOutput(input, output) = pair {
                output.copy_from_slice(input);
            }
        }
        Ok(ProcessStatus::Continue)
    }
}

impl PluginAudioProcessorParams for WindowProcessor<'_> {
    fn flush(&mut self, input: &InputEvents, output: &mut OutputEvents) {
        self.shared.params.apply(input);
        self.report(output);
    }
}
