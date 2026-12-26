//! The parent window of a plugin on macOS: an `NSWindow` whose content view holds the view
//! of the plugin.
//!
//! AppKit works only on the main thread, so [`WindowSystem::connect`] refuses all other
//! threads. The event loop of the main thread gives the window its events: the loop of the
//! main window, or [`pump_messages`] in a plugin process and in the console. The window and
//! its delegate only note the events, and [`ParentWindow::events`] gives them to the host.
//! Thus they never call a plugin while the plugin calls the host.
//!
//! All sizes are in points. macOS scales the content for the screen itself.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSColor, NSEvent,
    NSEventMask, NSEventModifierFlags, NSScreen, NSView, NSWindow, NSWindowCollectionBehavior,
    NSWindowDelegate, NSWindowOrderingMode, NSWindowStyleMask, NSWindowTabbingMode,
};
use objc2_core_foundation::{CFRunLoop, CFRunLoopRunResult, kCFRunLoopDefaultMode};
use objc2_core_graphics::CGSessionCopyCurrentDictionary;
use objc2_foundation::{
    NSActivityOptions, NSDate, NSDefaultRunLoopMode, NSNotification, NSObject, NSObjectProtocol,
    NSPoint, NSProcessInfo, NSRect, NSSize, NSString, ns_string,
};

use super::area::Area;
use super::{Desktop, ResizeRule, WindowEvent, WindowSpec, checked_size};
use crate::PluginError;

/// The most events of one call of [`pump_messages`]: a plugin that always paints must not
/// stop the loop of its process.
const MAX_EVENTS: usize = 500;

/// The most sources of the run loop that one call of [`pump_messages`] handles.
const MAX_SOURCES: usize = 50;

/// The longest wait of [`pump_messages`] in seconds. With the time 0, the run loop skips the
/// step before its wait, in which AppKit draws the windows.
const RUN_LOOP_WAIT: f64 = 0.001;

/// The key code of the space bar.
const SPACE_KEY: u16 = 49;

/// Tells that the application object is ready for windows.
static APP_READY: AtomicBool = AtomicBool::new(false);

/// Tells that no event loop of the program runs the application object: [`pump_messages`]
/// does it.
static OWN_LOOP: AtomicBool = AtomicBool::new(false);

/// Make the application object of this process ready for windows. Give `false` if the
/// process has no window session, for example in a remote shell.
fn prepare_app(mtm: MainThreadMarker) -> bool {
    if APP_READY.load(Ordering::Relaxed) {
        return true;
    }
    // Without a session, AppKit ends the process when it makes a window.
    if CGSessionCopyCurrentDictionary().is_none() {
        tracing::debug!("macOS gives this process no window session");
        return false;
    }
    let app = NSApplication::sharedApplication(mtm);
    let running = app.isRunning();
    if !running {
        // A process without its own event loop: a plugin process or the console. It has
        // windows and takes the keyboard, but shows no icon in the Dock and no menu.
        let accessory = app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.finishLaunching();
        OWN_LOOP.store(true, Ordering::Relaxed);
        tracing::debug!(
            accessory,
            "The application object is ready for plugin windows"
        );
    }
    APP_READY.store(true, Ordering::Relaxed);
    true
}

/// Prepare a plugin process before its plugin loads: the application object, and no power
/// saving, which would delay the audio thread while no window shows.
pub(crate) fn prepare_plugin_process() {
    autoreleasepool(|_| {
        let options = NSActivityOptions::UserInitiatedAllowingIdleSystemSleep
            | NSActivityOptions::LatencyCritical;
        let activity = NSProcessInfo::processInfo()
            .beginActivityWithOptions_reason(options, ns_string!("Audio of a plugin"));
        // The activity lasts until the end of the process: nothing gives it back.
        let _ = Retained::into_raw(activity);
        match MainThreadMarker::new() {
            Some(mtm) => {
                prepare_app(mtm);
            }
            None => tracing::debug!("The plugin process does not run on the main thread"),
        }
    });
}

/// Give the waiting events to the windows of this process, and run the timers and the other
/// work of the run loop for about [`RUN_LOOP_WAIT`]. Does nothing on another thread.
///
/// Only for a program without another event loop.
pub(crate) fn pump_messages() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    autoreleasepool(|_| {
        if OWN_LOOP.load(Ordering::Relaxed) {
            let app = NSApplication::sharedApplication(mtm);
            for _ in 0..MAX_EVENTS {
                // SAFETY: a constant of the system.
                let mode = unsafe { NSDefaultRunLoopMode };
                let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(
                    NSEventMask::Any,
                    Some(&NSDate::distantPast()),
                    mode,
                    true,
                ) else {
                    break;
                };
                app.sendEvent(&event);
            }
            app.updateWindows();
        }
        // The timers and the calls to the main thread of a plugin, also without a window.
        for _ in 0..MAX_SOURCES {
            // SAFETY: a constant of the system.
            let mode = unsafe { kCFRunLoopDefaultMode };
            let result = CFRunLoop::run_in_mode(mode, RUN_LOOP_WAIT, true);
            if result != CFRunLoopRunResult::HandledSource {
                break;
            }
        }
    });
}

/// Give the window number of the window with the `NSView` `view`, for
/// [`Desktop::main_window`]. `None` if the view has no window, or on another thread.
///
/// # Safety
///
/// `view` must be a valid `NSView`.
pub unsafe fn main_window_number(view: NonNull<c_void>) -> Option<u32> {
    MainThreadMarker::new()?;
    // SAFETY: the caller gives a valid view, and this is the main thread.
    let view = unsafe { view.cast::<NSView>().as_ref() };
    let number = view.window()?.windowNumber();
    tracing::debug!(number, "The main window for the plugin windows");
    u32::try_from(number).ok().filter(|number| *number > 0)
}

/// Find the window with the number `id`. A window of another process gives `None`.
fn window_with_number(id: u32, mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
    NSApplication::sharedApplication(mtm).windowWithWindowNumber(isize::try_from(id).ok()?)
}

/// Give the content view of the main window `id` (see [`Desktop::main_window`]), or `None`
/// if this process has no such window. The window keeps the view alive.
pub(crate) fn main_handle(id: u32) -> Option<*mut c_void> {
    let mtm = MainThreadMarker::new().filter(|mtm| prepare_app(*mtm))?;
    let view = window_with_number(id, mtm)?.contentView()?;
    Some(Retained::as_ptr(&view).cast_mut().cast())
}

/// The part of a window that its Objective-C objects use.
#[derive(Default)]
struct State {
    events: RefCell<Vec<WindowEvent>>,
}

impl State {
    fn note(&self, event: WindowEvent) {
        self.events.borrow_mut().push(event);
    }
}

define_class!(
    // SAFETY: `NSWindow` permits subclasses. The class changes no initializer and does not
    // implement `Drop`.
    #[unsafe(super(NSWindow))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Rc<State>]
    struct PluginWindow;

    impl PluginWindow {
        /// Note Space. The window gets only the keys that no view of the plugin takes.
        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let others = NSEventModifierFlags::Command
                | NSEventModifierFlags::Control
                | NSEventModifierFlags::Option;
            if event.keyCode() != SPACE_KEY || event.modifierFlags().intersects(others) {
                // SAFETY: the method of the superclass with the same signature.
                let () = unsafe { msg_send![super(self), keyDown: event] };
            } else if !event.isARepeat() {
                self.ivars().note(WindowEvent::Space);
            }
        }
    }
);

define_class!(
    // SAFETY: `NSView` permits subclasses. The class does not implement `Drop`.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    struct ContentView;

    impl ContentView {
        /// Put y = 0 at the top: a plugin that is smaller than the window then stays at the
        /// top left, as on the other systems.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

define_class!(
    // SAFETY: `NSObject` has no rules for subclasses. The class does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Rc<State>]
    struct Delegate;

    // SAFETY: the protocol has no rules.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: the methods have the signatures of the protocol.
    unsafe impl NSWindowDelegate for Delegate {
        /// The host closes the window: the plugin must let its part go first.
        #[unsafe(method(windowShouldClose:))]
        fn should_close(&self, _window: &NSWindow) -> bool {
            self.ivars().note(WindowEvent::Close);
            false
        }

        /// Somebody else closed the window, for example the plugin.
        #[unsafe(method(windowWillClose:))]
        fn will_close(&self, _notification: &NSNotification) {
            self.ivars().note(WindowEvent::Close);
        }
    }
);

/// The connection to AppKit on the main thread.
pub(crate) struct WindowSystem {
    mtm: MainThreadMarker,
}

impl WindowSystem {
    /// Use the window session of the user.
    ///
    /// # Errors
    ///
    /// Gives an error on another thread than the main thread and without a window session.
    pub(crate) fn connect(_desktop: &Desktop) -> Result<Self, PluginError> {
        let failed = |text: &str| Err(PluginError::Window(text.into()));
        let Some(mtm) = MainThreadMarker::new() else {
            return failed("windows of plugins open only on the main thread");
        };
        if !prepare_app(mtm) {
            return failed("macOS gives this process no window session");
        }
        Ok(Self { mtm })
    }

    /// No scale: the plugin APIs do not permit one with sizes in points.
    pub(crate) fn scale(&self) -> Option<f64> {
        None
    }

    /// Make the window of `spec`. It shows after [`ParentWindow::show`].
    pub(crate) fn open(self, spec: &WindowSpec<'_>) -> Result<ParentWindow, PluginError> {
        let mtm = self.mtm;
        let size = checked_size(spec.size);
        let rect = NSRect::new(NSPoint::ZERO, ns_size(size));
        let state = Rc::new(State::default());

        let window = PluginWindow::alloc(mtm).set_ivars(Rc::clone(&state));
        // SAFETY: the initializer of `NSWindow` with its argument types.
        let window: Retained<PluginWindow> = unsafe {
            msg_send![
                super(window),
                initWithContentRect: rect,
                styleMask: style_of(spec.resize),
                backing: NSBackingStoreType::Buffered,
                defer: false,
            ]
        };
        // SAFETY: `ParentWindow` owns a reference. Without this call, a close would free it.
        unsafe { window.setReleasedWhenClosed(false) };
        let content = ContentView::alloc(mtm).set_ivars(());
        // SAFETY: the initializer of `NSView` with its argument type.
        let content: Retained<ContentView> =
            unsafe { msg_send![super(content), initWithFrame: rect] };
        let delegate = Delegate::alloc(mtm).set_ivars(Rc::clone(&state));
        // SAFETY: the initializer of `NSObject`.
        let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };

        window.setTitle(&NSString::from_str(spec.title));
        window.setBackgroundColor(Some(&NSColor::blackColor()));
        window.setContentView(Some(&content));
        window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        // The window can show beside a main window that fills the screen, and never becomes a
        // tab of another window.
        window.setCollectionBehavior(NSWindowCollectionBehavior::FullScreenAuxiliary);
        window.setTabbingMode(NSWindowTabbingMode::Disallowed);
        if let ResizeRule::Ratio(width, height) = spec.resize {
            window.setContentAspectRatio(ns_size((width.max(1), height.max(1))));
        }

        let main = (spec.main_window).and_then(|id| window_with_number(id, mtm));
        let window = ParentWindow {
            window,
            content,
            _delegate: delegate,
            state,
            seen: Cell::new(size),
            main,
        };
        window.put(spec.place, size);
        tracing::debug!(
            ?size,
            number = window.window.windowNumber(),
            scale = window.window.backingScaleFactor(),
            place = ?window.place(),
            over_main = window.main.is_some(),
            "Made the parent window of a plugin"
        );
        Ok(window)
    }
}

/// Give the parts of the frame for the way in which the size can change.
fn style_of(resize: ResizeRule) -> NSWindowStyleMask {
    let base = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable;
    match resize {
        ResizeRule::Fixed => base,
        ResizeRule::Free | ResizeRule::Ratio(..) => base | NSWindowStyleMask::Resizable,
    }
}

fn ns_size((width, height): (u32, u32)) -> NSSize {
    NSSize::new(f64::from(width), f64::from(height))
}

fn area_of(rect: NSRect) -> Area {
    Area {
        x: rect.origin.x,
        y: rect.origin.y,
        width: rect.size.width,
        height: rect.size.height,
    }
}

fn rect_of(area: Area) -> NSRect {
    NSRect::new(
        NSPoint::new(area.x, area.y),
        NSSize::new(area.width, area.height),
    )
}

/// A window that holds the view of a plugin.
///
/// Dropping it closes the window. The plugin must let its own view go before.
pub(crate) struct ParentWindow {
    window: Retained<PluginWindow>,
    content: Retained<ContentView>,
    /// The window has no reference to its delegate.
    _delegate: Retained<Delegate>,
    state: Rc<State>,
    /// The size of the content that the host knows.
    seen: Cell<(u32, u32)>,
    /// The main window, if it is in this process.
    main: Option<Retained<NSWindow>>,
}

impl ParentWindow {
    /// The `NSView` for the plugin.
    pub(crate) fn handle(&self) -> *mut c_void {
        Retained::as_ptr(&self.content).cast_mut().cast()
    }

    /// Give the frame of the window for a content of `size`.
    fn outer(&self, size: (u32, u32)) -> Area {
        let content = NSRect::new(NSPoint::ZERO, ns_size(size));
        area_of(self.window.frameRectForContentRect(content))
    }

    /// Put the content of `size` at `place`, or the window in the middle of the main window.
    fn put(&self, place: Option<(i32, i32)>, size: (u32, u32)) {
        let outer = self.outer(size);
        let screens = NSScreen::screens(self.window.mtm());
        let known = place.map(|(x, top)| Area {
            x: f64::from(x) + outer.x,
            y: f64::from(top) - f64::from(size.1) + outer.y,
            ..outer
        });
        let known = known.filter(|frame| {
            let reachable = |s: &NSScreen| frame.is_reachable_on(&area_of(s.visibleFrame()));
            screens.iter().any(|screen| reachable(&screen))
        });
        let frame = known.unwrap_or_else(|| {
            let main = self.main.as_ref();
            // The first screen of the list has the menu bar.
            let screen = main
                .and_then(|main| main.screen())
                .or_else(|| screens.iter().next());
            let screen = screen.map_or(outer, |screen| area_of(screen.visibleFrame()));
            let around = main.map_or(screen, |main| area_of(main.frame()));
            outer.centered(&around, &screen)
        });
        self.window.setFrame_display(rect_of(frame), false);
    }

    /// Show the window.
    pub(crate) fn show(&self) {
        if let Some(main) = &self.main {
            // SAFETY: two windows of this process. The drop takes the window out again.
            unsafe { main.addChildWindow_ordered(&self.window, NSWindowOrderingMode::Above) };
        }
        self.activate();
        tracing::debug!(
            visible = self.window.isVisible(),
            key = self.window.isKeyWindow(),
            "Showed the parent window of a plugin"
        );
    }

    /// Bring the window to the front and give it the keyboard.
    pub(crate) fn activate(&self) {
        if OWN_LOOP.load(Ordering::Relaxed) {
            // The active program is Sounder, not this process.
            #[expect(
                deprecated,
                reason = "`activate` needs macOS 14 and can leave the window without the keyboard"
            )]
            NSApplication::sharedApplication(self.window.mtm()).activateIgnoringOtherApps(true);
            self.window.orderFrontRegardless();
        }
        self.window.makeKeyAndOrderFront(None);
    }

    /// Change the size of the window. Its title bar stays at its place.
    pub(crate) fn set_size(&self, size: (u32, u32)) {
        let size = checked_size(size);
        if self.content_size() == size {
            return;
        }
        let outer = self.outer(size);
        let frame = area_of(self.window.frame()).resized(outer.width, outer.height);
        self.window.setFrame_display(rect_of(frame), true);
        tracing::debug!(wanted = ?size, now = ?self.content_size(), "Changed the size of a plugin window");
    }

    fn content_size(&self) -> (u32, u32) {
        let size = self.content.frame().size;
        checked_size((size.width.round() as u32, size.height.round() as u32))
    }

    /// The left and the top edge of the content on the screen (y up).
    pub(crate) fn place(&self) -> Option<(i32, i32)> {
        let content = self.window.contentRectForFrameRect(self.window.frame());
        let top = content.origin.y + content.size.height;
        Some((content.origin.x.round() as i32, top.round() as i32))
    }

    /// Give the events since the last call. Does not wait. Of more than one
    /// new size, only the last one comes.
    pub(crate) fn events(&self) -> Vec<WindowEvent> {
        let mut events = self.state.events.take();
        let size = self.content_size();
        if self.seen.replace(size) != size {
            tracing::debug!(?size, "A plugin window has a new size");
            events.push(WindowEvent::Resized(size.0, size.1));
        }
        events
    }
}

impl Drop for ParentWindow {
    fn drop(&mut self) {
        // The window tells nothing any more: the host closes it.
        self.window.setDelegate(None);
        if let Some(main) = self.window.parentWindow() {
            main.removeChildWindow(&self.window);
        }
        self.window.close();
        tracing::debug!("Closed the parent window of a plugin");
    }
}
