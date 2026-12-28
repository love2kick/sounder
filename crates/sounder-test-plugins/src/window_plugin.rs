//! A CLAP test effect with its own window.
//!
//! The window has one slider for the level (see [`slider_window`](crate::slider_window)).
//! The plugin reports the press, the values and the release of a drag. The size
//! of the window can change, from the host and from the plugin.
//!
//! Like the plugins of the JUCE library, the plugin sets its latency in the
//! activation, and asks for a restart because of it a moment later.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::CStr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::calls::note;
use crate::slider_window::{BIG_SIZE, ParentId, SMALL_SIZE, START_SIZE, SliderEvent, SliderWindow};
use crate::{MainThread, ParamSpec, Params};
use clack_extensions::audio_ports::{AudioPortInfoWriter, PluginAudioPorts, PluginAudioPortsImpl};
use clack_extensions::gui::{
    GuiApiType, GuiConfiguration, GuiSize, HostGui, PluginGui, PluginGuiImpl, Window,
};
use clack_extensions::latency::{PluginLatency, PluginLatencyImpl};
use clack_extensions::params::{
    ParamDisplayWriter, ParamInfoWriter, PluginAudioProcessorParams, PluginMainThreadParams,
    PluginParams,
};
#[cfg(target_os = "linux")]
use clack_extensions::posix_fd::{FdFlags, HostPosixFd, PluginPosixFd, PluginPosixFdImpl};
use clack_extensions::timer::{HostTimer, PluginTimer, PluginTimerImpl, TimerId};
use clack_plugin::entry::prelude::*;
use clack_plugin::events::Pckn;
use clack_plugin::events::event_types::{
    ParamGestureBeginEvent, ParamGestureEndEvent, ParamValueEvent,
};
use clack_plugin::prelude::*;

/// The ID of the effect with a window.
pub const WINDOW_ID: &str = "org.sounder.test.window";

/// The parameter ID of the level (0 to 100).
pub const WINDOW_PARAM_LEVEL: u32 = 1;

/// The latency of the plugin in frames.
pub const WINDOW_LATENCY: u32 = 64;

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

/// The window system of this plugin.
#[cfg(windows)]
const API: GuiApiType<'static> = GuiApiType::WIN32;
/// The window system of this plugin.
#[cfg(target_os = "macos")]
const API: GuiApiType<'static> = GuiApiType::COCOA;
/// The window system of this plugin.
#[cfg(target_os = "linux")]
const API: GuiApiType<'static> = GuiApiType::X11;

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
            .register::<PluginTimer>();
        #[cfg(target_os = "linux")]
        builder.register::<PluginPosixFd>();
    }
}

/// The open window.
struct View {
    window: SliderWindow,
    timer: TimerId,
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
    fn open_view(&self, parent: ParentId) -> Option<View> {
        let window = SliderWindow::open(parent, self.size.get())?;
        #[cfg(target_os = "linux")]
        {
            let fds: HostPosixFd = self.host.get_extension()?;
            fds.register_fd(&self.host, window.fd(), FdFlags::READ)
                .ok()?;
        }
        let timers: HostTimer = self.host.get_extension()?;
        let timer = timers.register_timer(&self.host, 16).ok()?;
        Some(View { window, timer })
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

    fn handle(&self, event: SliderEvent) {
        match event {
            SliderEvent::Press(x) => {
                self.edit(Edit::Press);
                self.drag_to(x);
            }
            SliderEvent::Move(x) => self.drag_to(x),
            SliderEvent::Release => self.edit(Edit::Release),
            SliderEvent::Big => {
                let (width, height) = BIG_SIZE;
                if let Some(gui) = self.host.get_extension::<HostGui>()
                    && gui.request_resize(&self.host, width, height).is_ok()
                {
                    // The host takes the size, and does not set it again.
                    let _ = self.set_size(GuiSize { width, height });
                }
            }
        }
    }

    /// Read the events of the window.
    fn read(&self) {
        loop {
            let event = (self.view.borrow_mut().as_mut()).and_then(|v| v.window.next_event());
            match event {
                Some(event) => self.handle(event),
                None => return,
            }
        }
    }

    /// Draw the slider if its value or the size is new.
    fn draw(&self) {
        let level = self.shared.params.get(WINDOW_PARAM_LEVEL);
        if let (Some(view), Some(level)) = (&mut *self.view.borrow_mut(), level) {
            view.window.draw(self.size.get(), level / 100.0);
        }
    }
}

impl PluginGuiImpl for WindowMain<'_> {
    fn is_api_supported(&self, configuration: GuiConfiguration) -> bool {
        configuration.api_type == API && !configuration.is_floating
    }

    fn get_preferred_api(&self) -> Option<GuiConfiguration<'_>> {
        Some(GuiConfiguration {
            api_type: API,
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
        note("close window");
        #[cfg(target_os = "linux")]
        if let Some(fds) = self.host.get_extension::<HostPosixFd>() {
            let _ = fds.unregister_fd(&self.host, view.window.fd());
        }
        if let Some(timers) = self.host.get_extension::<HostTimer>() {
            let _ = timers.unregister_timer(&self.host, view.timer);
        }
    }

    fn set_scale(&self, _scale: f64) -> Result<(), PluginError> {
        // The CLAP API does not permit the call on macOS.
        #[cfg(target_os = "macos")]
        self.size.set((1, 1));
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
            view.window.resize(self.size.get());
        }
        Ok(())
    }

    fn set_parent(&self, window: Window) -> Result<(), PluginError> {
        #[cfg(windows)]
        let parent = window.as_win32_hwnd();
        #[cfg(target_os = "macos")]
        let parent = window.as_cocoa_nsview();
        #[cfg(target_os = "linux")]
        let parent = window.as_x11_handle().map(|parent| parent as ParentId);
        let view = parent
            .and_then(|parent| self.open_view(parent))
            .ok_or(PluginError::Message("the window does not open"))?;
        *self.view.borrow_mut() = Some(view);
        note("open window");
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

#[cfg(target_os = "linux")]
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
        note("activate");
        shared.latency.store(WINDOW_LATENCY, Ordering::Relaxed);
        host.request_callback();
        Ok(Self { shared })
    }

    fn deactivate(self, _main_thread: &WindowMain<'a>) {
        note("deactivate");
    }

    fn start_processing(&mut self) -> Result<(), PluginError> {
        note("start");
        Ok(())
    }

    fn stop_processing(&mut self) {
        note("stop");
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
