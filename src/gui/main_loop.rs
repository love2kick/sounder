//! The event loop of the window, with the work of the plugin windows.
//!
//! The windows of plugins live on the thread of the main window, but they
//! must not wait for its frames: an idle or minimized main window draws
//! almost none, and a frame of the main window for each frame of a plugin
//! costs too much. So [`MainLoop`] wraps the application of `eframe`: before
//! the loop waits for the next event, it does the work of the plugin windows,
//! and while one is open, it wakes the loop every [`PLUGIN_POLL`]. The main
//! window draws a frame only if a plugin has news for it. Without an open
//! plugin window the loop is the loop of `eframe`.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Key};
use eframe::{EframeWinitApplication, UserEvent};
use sounder_plugin::Desktop;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::WindowId;

use super::{SounderApp, key_events, open_event};
use crate::stop_watch::{self, Stage};

/// The time between two polls of the open plugin windows. It is short beside
/// the 16 ms of a 60 Hz animation, so the frames of a plugin come evenly.
const PLUGIN_POLL: Duration = Duration::from_millis(4);

/// The app of the window and its egui context. The app comes when the window opens.
type AppSlot = Rc<RefCell<Option<(egui::Context, Rc<RefCell<SounderApp>>)>>>;

/// Open the window with the app that `create` makes, and run it until the
/// user closes it.
///
/// # Errors
///
/// Gives an error if the system gives no event loop or no window.
pub(super) fn run(
    options: eframe::NativeOptions,
    create: impl FnOnce(&eframe::CreationContext<'_>) -> SounderApp + 'static,
) -> anyhow::Result<()> {
    let slot = AppSlot::default();
    let filled = Rc::clone(&slot);
    let events = EventLoop::<UserEvent>::with_user_event().build()?;
    #[cfg(target_os = "macos")]
    {
        open_event::use_command_line();
        open_event::listen();
    }
    let app = eframe::create_native(
        "Sounder",
        options,
        Box::new(move |context| {
            let mut app = create(context);
            app.open_plugin_windows_over(Some(Desktop {
                display: None,
                main_window: main_window_id(context),
            }));
            let app = Rc::new(RefCell::new(app));
            *filled.borrow_mut() = Some((context.egui_ctx.clone(), Rc::clone(&app)));
            Ok(Box::new(SharedApp(app)))
        }),
        &events,
    );
    events.run_app(&mut MainLoop {
        app,
        slot: Rc::clone(&slot),
    })?;
    // `eframe` writes the reason to the log.
    anyhow::ensure!(slot.borrow().is_some(), "the system gave no window");
    Ok(())
}

/// Give the X11 ID, the Windows handle or the macOS window number of the main window, or
/// `None` on another window system.
fn main_window_id(context: &eframe::CreationContext<'_>) -> Option<u32> {
    match context.window_handle().ok()?.as_raw() {
        #[allow(
            clippy::useless_conversion,
            reason = "the C type of the handle has 32 bits on Windows and 64 bits on Linux"
        )]
        RawWindowHandle::Xlib(handle) => u32::try_from(handle.window).ok(),
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        // Windows uses only the low 32 bits of a window handle.
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as u32),
        // SAFETY: the view of the main window, which `context` keeps alive.
        #[cfg(target_os = "macos")]
        RawWindowHandle::AppKit(handle) => unsafe {
            sounder_plugin::main_window_number(handle.ns_view)
        },
        _ => None,
    }
}

impl SounderApp {
    /// Let the plugins open their windows over the main window.
    fn open_plugin_windows_over(&mut self, desktop: Option<Desktop>) {
        if let Some(controller) = &mut self.controller {
            controller.set_plugin_desktop(desktop);
        }
    }

    /// Stop at the word of the system: write the autosave of unsaved changes and close the
    /// window without the save question. A clean project leaves no autosave.
    pub(super) fn stop_for_system(&mut self, ctx: &egui::Context) {
        if let Some(controller) = &mut self.controller {
            controller.autosave_now();
        }
        stop_watch::reach(Stage::Saved);
        self.file.allow_close = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Do the work of the open plugin windows. Gives if one is open, and if
    /// the main window needs a frame.
    fn pump_plugin_windows(&mut self) -> (bool, bool) {
        let Some(controller) = &mut self.controller else {
            return (false, false);
        };
        let result = controller.pump_plugin_windows();
        if result.space {
            // The same key press as in the main window.
            self.menu_keys.extend(key_events(Key::Space, false, false));
        }
        (result.open, result.news || result.space)
    }
}

/// The app for `eframe`. [`MainLoop`] holds the same app.
struct SharedApp(Rc<RefCell<SounderApp>>);

impl eframe::App for SharedApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.0.borrow_mut().raw_input_hook(ctx, raw_input);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.0.borrow_mut().ui(ui, frame);
    }

    fn on_exit(&mut self) {
        self.0.borrow_mut().on_exit();
    }
}

/// The application of `eframe` and the work of the plugin windows.
struct MainLoop<'a> {
    app: EframeWinitApplication<'a>,
    slot: AppSlot,
}

/// Give the control flow that also wakes the loop at `at`.
fn wake_at(flow: ControlFlow, at: Instant) -> ControlFlow {
    match flow {
        ControlFlow::Poll => ControlFlow::Poll,
        ControlFlow::Wait => ControlFlow::WaitUntil(at),
        ControlFlow::WaitUntil(other) => ControlFlow::WaitUntil(other.min(at)),
    }
}

impl ApplicationHandler<UserEvent> for MainLoop<'_> {
    fn new_events(&mut self, events: &ActiveEventLoop, cause: StartCause) {
        self.app.new_events(events, cause);
    }

    fn resumed(&mut self, events: &ActiveEventLoop) {
        self.app.resumed(events);
    }

    fn user_event(&mut self, events: &ActiveEventLoop, event: UserEvent) {
        self.app.user_event(events, event);
    }

    fn window_event(&mut self, events: &ActiveEventLoop, window: WindowId, event: WindowEvent) {
        self.app.window_event(events, window, event);
    }

    fn device_event(&mut self, events: &ActiveEventLoop, device: DeviceId, event: DeviceEvent) {
        self.app.device_event(events, device, event);
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        self.app.about_to_wait(events);
        let slot = self.slot.borrow();
        let Some((ctx, app)) = slot.as_ref() else {
            return;
        };
        if stop_watch::take_request() {
            app.borrow_mut().stop_for_system(ctx);
        }
        if let Some(file) = open_event::take().pop() {
            app.borrow_mut().system_file = Some(file);
            ctx.request_repaint();
        }
        let (open, news) = app.borrow_mut().pump_plugin_windows();
        if news {
            ctx.request_repaint();
        }
        if open {
            events.set_control_flow(wake_at(events.control_flow(), Instant::now() + PLUGIN_POLL));
        }
    }

    fn suspended(&mut self, events: &ActiveEventLoop) {
        self.app.suspended(events);
    }

    fn exiting(&mut self, events: &ActiveEventLoop) {
        self.app.exiting(events);
    }

    fn memory_warning(&mut self, events: &ActiveEventLoop) {
        self.app.memory_warning(events);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_open_plugin_window_wakes_the_loop_and_never_delays_it() {
        let now = Instant::now();
        let soon = now + PLUGIN_POLL;
        let until = ControlFlow::WaitUntil;
        assert_eq!(wake_at(ControlFlow::Wait, soon), until(soon));
        assert_eq!(wake_at(until(now), soon), until(now));
        assert_eq!(
            wake_at(until(now + Duration::from_secs(1)), soon),
            until(soon)
        );
        assert_eq!(wake_at(ControlFlow::Poll, soon), ControlFlow::Poll);
    }
}
