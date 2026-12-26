//! The window of a VST3 plugin: the calls of `IPlugView` in the order of the
//! VST3 SDK, and the frame of Sounder around it (`IPlugFrame`).
//!
//! All functions run on the main thread of the plugin and do not wait.

use std::cell::{Cell, RefCell};

use vst3::Steinberg::Linux::IRunLoop;
use vst3::Steinberg::Vst::{IEditController, IEditControllerTrait, ViewType};
use vst3::Steinberg::{
    FIDString, IPlugFrame, IPlugFrameTrait, IPlugView, IPlugViewContentScaleSupport,
    IPlugViewContentScaleSupportTrait, IPlugViewTrait, ViewRect, kInvalidArgument, kResultFalse,
    kResultOk, kResultTrue, tresult,
};
use vst3::{Class, ComPtr, ComRef, ComWrapper};

use super::run_loop::{HostRunLoop, forward_run_loop};
use crate::PluginError;
use crate::window::{
    DEFAULT_SIZE, EMBEDDED_WINDOWS, MAX_SIDE, ParentWindow, ResizeRule, SizeKeeper, WindowEvent,
    WindowNews, WindowRequest, WindowSpec, WindowSystem,
};

/// The window system of the parent window, for the plugin.
#[cfg(windows)]
const PLATFORM: FIDString = vst3::Steinberg::kPlatformTypeHWND;
/// The window system of the parent window, for the plugin.
#[cfg(target_os = "macos")]
const PLATFORM: FIDString = vst3::Steinberg::kPlatformTypeNSView;
/// The window system of the parent window, for the plugin.
#[cfg(not(any(target_os = "macos", windows)))]
const PLATFORM: FIDString = vst3::Steinberg::kPlatformTypeX11EmbedWindowID;

/// The frame of a plugin window. The plugin asks it for another size and for
/// the run loop.
///
/// The plugin can keep a reference after the window closed. The frame then
/// refuses all calls.
struct PlugFrame {
    run_loop: HostRunLoop,
    /// The window of Sounder, or `None` after it closed.
    window: RefCell<Option<ParentWindow>>,
    size: RefCell<SizeKeeper>,
    /// Tells that `onSize` runs.
    resizing: Cell<bool>,
}

impl Class for PlugFrame {
    type Interfaces = (IPlugFrame, IRunLoop);
}

forward_run_loop!(PlugFrame);

impl IPlugFrameTrait for PlugFrame {
    unsafe fn resizeView(&self, view: *mut IPlugView, size: *mut ViewRect) -> tresult {
        // SAFETY: the plugin gives its view and a rectangle, or null (VST3 API).
        let (view, rect) = unsafe { (ComRef::from_raw(view), size.as_ref()) };
        let (Some(view), Some(size)) = (view, rect.and_then(rect_size)) else {
            return kInvalidArgument;
        };
        if !self.run_loop.on_main_thread() {
            return kResultFalse;
        }
        // On macOS, the call inside can come back here: the plugin sees the new size at once.
        match &*self.window.borrow() {
            Some(window) => window.set_size(size),
            None => return kResultFalse,
        }
        self.size.borrow_mut().set(size);
        // A plugin that asks for a size inside `onSize` has this size already.
        if !self.resizing.get() {
            self.tell_size(view, size);
        }
        kResultOk
    }
}

impl PlugFrame {
    /// Tell the plugin the size of its window.
    fn tell_size(&self, view: ComRef<'_, IPlugView>, size: (u32, u32)) {
        self.resizing.set(true);
        // SAFETY: a valid view on its main thread. The rectangle lives during the call.
        unsafe { view.onSize(&mut size_rect(size)) };
        self.resizing.set(false);
    }
}

/// The open window of a VST3 plugin.
pub(crate) struct Vst3Window {
    view: ComPtr<IPlugView>,
    frame: ComWrapper<PlugFrame>,
    /// Tells if the view is inside the window.
    attached: bool,
    /// The window of Sounder after the end of the view. It is the last field: it
    /// closes after the host gave its reference to the view back.
    ended: Option<ParentWindow>,
}

/// Make the view of the plugin, or give `None` if it has none for this system.
fn create_view(controller: &ComPtr<IEditController>) -> Option<ComPtr<IPlugView>> {
    // SAFETY: a valid controller. The plugin gives a new view with one
    // reference for the host, or null.
    unsafe {
        let view = ComPtr::from_raw(controller.createView(ViewType::kEditor));
        let supported = view.as_ref().map(|v| v.isPlatformTypeSupported(PLATFORM));
        tracing::debug!(view = view.is_some(), ?supported, "VST3 window: createView");
        view.filter(|_| supported == Some(kResultTrue))
    }
}

/// Tell if the plugin has a window that Sounder can open. The VST3 API has no
/// question for it: the plugin makes a view, and the view goes again.
pub(crate) fn has_window(controller: &ComPtr<IEditController>) -> bool {
    EMBEDDED_WINDOWS && create_view(controller).is_some()
}

impl Vst3Window {
    /// Open the window of a plugin.
    pub(crate) fn open(
        controller: &ComPtr<IEditController>,
        request: &WindowRequest<'_>,
    ) -> Result<Self, PluginError> {
        // The connection comes first: without a desktop the plugin makes nothing.
        let system = WindowSystem::connect(request.desktop)?;
        let view = create_view(controller).ok_or(PluginError::NoWindow)?;
        let frame = ComWrapper::new(PlugFrame {
            run_loop: HostRunLoop::new(),
            window: RefCell::new(None),
            size: RefCell::new(SizeKeeper::new(DEFAULT_SIZE)),
            resizing: Cell::new(false),
        });
        // From here on, `Drop` ends the view in the right order.
        let mut window = Self {
            view,
            frame,
            attached: false,
            ended: None,
        };
        window.attach(system, request)?;
        Ok(window)
    }

    /// Make the window of Sounder and put the view into it.
    fn attach(
        &mut self,
        system: WindowSystem,
        request: &WindowRequest<'_>,
    ) -> Result<(), PluginError> {
        let (view, frame) = (&self.view, &self.frame);
        let host = frame
            .as_com_ref::<IPlugFrame>()
            .map_or(std::ptr::null_mut(), |f| f.as_ptr());
        // SAFETY: a valid view on its main thread. The frame lives until
        // `Drop` takes it back from the view.
        let resizable = unsafe {
            view.setFrame(host);
            // On macOS, the sizes are in points: with a scale, a plugin would show too large.
            if let Some(factor) = system.scale()
                && let Some(scale) = view.cast::<IPlugViewContentScaleSupport>()
            {
                let result = scale.setContentScaleFactor(factor as f32);
                tracing::debug!(factor, result, "VST3 window: scale");
            }
            view.canResize() == kResultTrue
        };
        let size = self.view_size().unwrap_or(DEFAULT_SIZE);
        tracing::debug!(resizable, ?size, "VST3 window: make the parent window");
        let parent = system.open(&WindowSpec {
            title: request.title,
            size,
            resize: if resizable {
                ResizeRule::Free
            } else {
                ResizeRule::Fixed
            },
            main_window: request.desktop.main_window,
            place: request.place,
        })?;
        let handle = parent.handle();
        *frame.size.borrow_mut() = SizeKeeper::new(size);
        *frame.window.borrow_mut() = Some(parent);

        // SAFETY: a window that lives until the view is removed. The VST3 API takes
        // an X11 ID as a pointer too, and an `NSView` on macOS.
        let attached = unsafe { view.attached(handle, PLATFORM) };
        tracing::debug!(result = attached, "VST3 window: attached");
        if attached != kResultOk {
            return Err(PluginError::Window(
                "the plugin did not open its window".into(),
            ));
        }
        self.attached = true;
        // Some plugins know their size only inside the parent. Others asked for
        // another size in `attached`: `getSize` tells the same then.
        let shown = self.view_size().unwrap_or(size);
        tracing::debug!(?shown, "VST3 window: the plugin is in the parent window");
        frame.size.borrow_mut().set(shown);
        if let (true, Some(parent)) = (shown != size, &*frame.window.borrow()) {
            parent.set_size(shown);
        }
        frame.tell_size(view.as_com_ref(), shown);
        if let Some(parent) = &*frame.window.borrow() {
            parent.show();
        }
        Ok(())
    }

    /// Give the size that the view wants.
    fn view_size(&self) -> Option<(u32, u32)> {
        let mut rect = size_rect((0, 0));
        // SAFETY: a valid view and a place for the size.
        let told = unsafe { self.view.getSize(&mut rect) } == kResultOk;
        told.then(|| rect_size(&rect)).flatten()
    }

    /// Bring the window to the front.
    pub(crate) fn activate(&self) {
        if let Some(window) = &*self.frame.window.borrow() {
            window.activate();
        }
    }

    /// Do the work of the window: the handlers of the plugin and the events.
    pub(crate) fn service(&self) -> WindowNews {
        self.frame.run_loop.service();
        let events = match &*self.frame.window.borrow() {
            Some(window) => window.events(),
            None => return WindowNews::default(),
        };
        let mut news = WindowNews::default();
        for event in events {
            match event {
                WindowEvent::Close => news.closed = true,
                WindowEvent::Space => news.space = true,
                WindowEvent::Resized(width, height) => self.user_size((width, height)),
            }
        }
        let settled = self.frame.size.borrow_mut().settled();
        if let (Some(size), Some(window)) = (settled, &*self.frame.window.borrow()) {
            window.set_size(size);
        }
        news
    }

    /// The window has the size `size` now: give it to the plugin, or the
    /// nearest size that the plugin takes.
    fn user_size(&self, size: (u32, u32)) {
        let old = self.frame.size.borrow().size();
        if size == old {
            return;
        }
        let mut rect = size_rect(size);
        // SAFETY: a valid view and a rectangle that the plugin can change.
        let fit = unsafe {
            if self.view.canResize() != kResultTrue {
                return;
            }
            if self.view.checkSizeConstraint(&mut rect) == kResultTrue {
                rect_size(&rect).unwrap_or(size)
            } else {
                size
            }
        };
        self.frame.size.borrow_mut().wished(size, fit);
        if fit != old {
            self.frame.tell_size(self.view.as_com_ref(), fit);
        }
    }

    /// The place of the window on the screen.
    pub(crate) fn place(&self) -> Option<(i32, i32)> {
        self.frame.window.borrow().as_ref()?.place()
    }
}

impl Drop for Vst3Window {
    fn drop(&mut self) {
        tracing::debug!(attached = self.attached, "VST3 window: close");
        // SAFETY: a valid view on its main thread. The order is the order of the
        // VST3 SDK: the view leaves the parent window and the frame first.
        unsafe {
            if self.attached {
                self.view.removed();
            }
            self.view.setFrame(std::ptr::null_mut());
        }
        // The plugin can keep the frame: it has no window and no handler then.
        self.frame.run_loop.close();
        self.ended = self.frame.window.take();
    }
}

/// Give the size of `rect`, or `None` if no window can have it.
fn rect_size(rect: &ViewRect) -> Option<(u32, u32)> {
    let side = |start: i32, end: i32| {
        let side = u32::try_from(end.checked_sub(start)?).ok()?;
        (1..=MAX_SIDE).contains(&side).then_some(side)
    };
    Some((side(rect.left, rect.right)?, side(rect.top, rect.bottom)?))
}

fn size_rect((width, height): (u32, u32)) -> ViewRect {
    ViewRect {
        left: 0,
        top: 0,
        right: width as i32,
        bottom: height as i32,
    }
}
