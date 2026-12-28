//! The view of the VST3 test plugins: a slider window for one parameter.
//!
//! The view takes the run loop from its frame, like the views of the VST3 SDK. On macOS it has a
//! timer in the run loop of the system: there, plugins do not ask the host for one.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;

use vst3::Steinberg::Linux::{
    FileDescriptor, IEventHandler, IEventHandlerTrait, IRunLoop, IRunLoopTrait, ITimerHandler,
    ITimerHandlerTrait,
};
use vst3::Steinberg::Vst::IComponentHandlerTrait;
use vst3::Steinberg::{
    FIDString, IPlugFrame, IPlugFrameTrait, IPlugView, IPlugViewContentScaleSupport,
    IPlugViewContentScaleSupport_::ScaleFactor, IPlugViewContentScaleSupportTrait, IPlugViewTrait,
    TBool, ViewRect, char16, int16, kInvalidArgument, kResultFalse, kResultOk, kResultTrue,
    tresult,
};
use vst3::{Class, ComPtr, ComRef, ComWrapper};

use crate::calls::note;
#[cfg(target_os = "macos")]
use crate::slider_window::RunLoopTimer;
use crate::slider_window::{BIG_SIZE, ParentId, SMALL_SIZE, START_SIZE, SliderEvent, SliderWindow};
use crate::vst3_plugins::Knob;

/// The time between two pictures in milliseconds.
const PERIOD: u64 = 16;

/// The window system of this view.
#[cfg(windows)]
const PLATFORM: FIDString = vst3::Steinberg::kPlatformTypeHWND;
/// The window system of this view.
#[cfg(target_os = "macos")]
const PLATFORM: FIDString = vst3::Steinberg::kPlatformTypeNSView;
/// The window system of this view.
#[cfg(target_os = "linux")]
const PLATFORM: FIDString = vst3::Steinberg::kPlatformTypeX11EmbedWindowID;

/// The parts that the view and its handlers share.
struct Panel {
    knob: Rc<Knob>,
    size: Cell<(u32, u32)>,
    window: RefCell<Option<SliderWindow>>,
    frame: RefCell<Option<ComPtr<IPlugFrame>>>,
    /// The view of this panel, without a reference: the view owns the panel.
    view: Cell<*mut IPlugView>,
}

impl Panel {
    /// Set the parameter from the place of the pointer.
    fn drag_to(&self, x: i16) {
        let value = (f64::from(x) / f64::from(self.size.get().0)).clamp(0.0, 1.0);
        self.knob.set(value);
        // SAFETY: a valid handler of the host.
        self.knob.tell(|h| unsafe {
            h.performEdit(self.knob.id, value);
        });
    }

    fn read(&self) {
        loop {
            // The host can call the view again: no borrow stays during a call.
            let event = (self.window.borrow_mut().as_mut()).and_then(SliderWindow::next_event);
            let id = self.knob.id;
            match event {
                Some(SliderEvent::Press(x)) => {
                    // SAFETY: a valid handler of the host.
                    self.knob.tell(|h| unsafe {
                        h.beginEdit(id);
                    });
                    self.drag_to(x);
                }
                Some(SliderEvent::Move(x)) => self.drag_to(x),
                // SAFETY: a valid handler of the host.
                Some(SliderEvent::Release) => self.knob.tell(|h| unsafe {
                    h.endEdit(id);
                }),
                Some(SliderEvent::Big) => {
                    let frame = self.frame.borrow().clone();
                    if let Some(frame) = frame {
                        // SAFETY: the frame of the host, and the view that is open now.
                        unsafe { frame.resizeView(self.view.get(), &mut rect(BIG_SIZE)) };
                    }
                }
                None => return,
            }
        }
    }
}

impl Panel {
    /// Do the work of one timer call.
    fn tick(&self) {
        self.read();
        if let Some(window) = &mut *self.window.borrow_mut() {
            window.draw(self.size.get(), self.knob.get());
        }
    }
}

/// The timer and the file descriptor handler of a view.
struct Handler {
    panel: Rc<Panel>,
}

impl Class for Handler {
    type Interfaces = (IEventHandler, ITimerHandler);
}

impl IEventHandlerTrait for Handler {
    unsafe fn onFDIsSet(&self, _fd: FileDescriptor) {
        self.panel.read();
    }
}

impl ITimerHandlerTrait for Handler {
    unsafe fn onTimer(&self) {
        self.panel.tick();
    }
}

/// The view with the slider.
struct View {
    panel: Rc<Panel>,
    handler: ComWrapper<Handler>,
    #[cfg(target_os = "macos")]
    timer: RefCell<Option<RunLoopTimer>>,
}

impl Class for View {
    type Interfaces = (IPlugView, IPlugViewContentScaleSupport);
}

/// Make a view for `knob` with one reference for the host.
pub(crate) fn new_view(knob: &Rc<Knob>) -> *mut IPlugView {
    let panel = Rc::new(Panel {
        knob: Rc::clone(knob),
        size: Cell::new(START_SIZE),
        window: RefCell::new(None),
        frame: RefCell::new(None),
        view: Cell::new(std::ptr::null_mut()),
    });
    let view = ComWrapper::new(View {
        panel: Rc::clone(&panel),
        handler: ComWrapper::new(Handler {
            panel: Rc::clone(&panel),
        }),
        #[cfg(target_os = "macos")]
        timer: RefCell::new(None),
    });
    let view = view
        .to_com_ptr::<IPlugView>()
        .map_or(std::ptr::null_mut(), ComPtr::into_raw);
    panel.view.set(view);
    view
}

impl View {
    /// Give the run loop of the host. The VST3 SDK asks the frame for it.
    fn run_loop(&self) -> Option<ComPtr<IRunLoop>> {
        self.panel.frame.borrow().as_ref()?.cast()
    }

    #[cfg(target_os = "macos")]
    fn open(&self, parent: ParentId) -> Option<()> {
        let window = SliderWindow::open(parent, self.panel.size.get())?;
        *self.panel.window.borrow_mut() = Some(window);
        let panel = Rc::clone(&self.panel);
        let timer = RunLoopTimer::start(PERIOD, move || panel.tick())?;
        *self.timer.borrow_mut() = Some(timer);
        Some(())
    }

    #[cfg(not(target_os = "macos"))]
    fn open(&self, parent: ParentId) -> Option<()> {
        let run_loop = self.run_loop()?;
        let window = SliderWindow::open(parent, self.panel.size.get())?;
        let timer = self.handler.as_com_ref::<ITimerHandler>()?;
        // SAFETY: a valid handler. The run loop takes its own reference.
        let registered = unsafe { run_loop.registerTimer(timer.as_ptr(), PERIOD) } == kResultOk;
        #[cfg(target_os = "linux")]
        let registered = registered && {
            let events = self.handler.as_com_ref::<IEventHandler>()?;
            // SAFETY: see the timer.
            let events = unsafe { run_loop.registerEventHandler(events.as_ptr(), window.fd()) };
            events == kResultOk
        };
        *self.panel.window.borrow_mut() = Some(window);
        registered.then_some(())
    }
}

fn rect((width, height): (u32, u32)) -> ViewRect {
    ViewRect {
        left: 0,
        top: 0,
        right: width as i32,
        bottom: height as i32,
    }
}

impl IPlugViewTrait for View {
    unsafe fn isPlatformTypeSupported(&self, r#type: FIDString) -> tresult {
        // SAFETY: the host gives a C string.
        let same =
            unsafe { std::ffi::CStr::from_ptr(r#type) == std::ffi::CStr::from_ptr(PLATFORM) };
        if same { kResultTrue } else { kResultFalse }
    }

    unsafe fn attached(&self, parent: *mut c_void, _type: FIDString) -> tresult {
        match self.open(parent as usize as ParentId) {
            Some(()) => {
                note("open window");
                kResultOk
            }
            None => kResultFalse,
        }
    }

    unsafe fn removed(&self) -> tresult {
        note("close window");
        if let Some(run_loop) = self.run_loop() {
            // SAFETY: the run loop of the host and the handlers of this view.
            unsafe {
                if let Some(events) = self.handler.as_com_ref::<IEventHandler>() {
                    run_loop.unregisterEventHandler(events.as_ptr());
                }
                if let Some(timer) = self.handler.as_com_ref::<ITimerHandler>() {
                    run_loop.unregisterTimer(timer.as_ptr());
                }
            }
        }
        #[cfg(target_os = "macos")]
        self.timer.take();
        self.panel.window.take();
        kResultOk
    }

    unsafe fn onWheel(&self, _distance: f32) -> tresult {
        kResultFalse
    }

    unsafe fn onKeyDown(&self, _key: char16, _code: int16, _modifiers: int16) -> tresult {
        kResultFalse
    }

    unsafe fn onKeyUp(&self, _key: char16, _code: int16, _modifiers: int16) -> tresult {
        kResultFalse
    }

    unsafe fn getSize(&self, size: *mut ViewRect) -> tresult {
        if size.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: a non-null place for the size.
        unsafe { *size = rect(self.panel.size.get()) };
        kResultOk
    }

    unsafe fn onSize(&self, size: *mut ViewRect) -> tresult {
        // SAFETY: the host gives a valid rectangle or null.
        let Some(size) = (unsafe { size.as_ref() }) else {
            return kInvalidArgument;
        };
        let size = (
            (size.right - size.left) as u32,
            (size.bottom - size.top) as u32,
        );
        self.panel.size.set(size);
        if let Some(window) = &*self.panel.window.borrow() {
            window.resize(size);
        }
        kResultOk
    }

    unsafe fn onFocus(&self, _state: TBool) -> tresult {
        kResultOk
    }

    unsafe fn setFrame(&self, frame: *mut IPlugFrame) -> tresult {
        // SAFETY: the host gives a valid frame or null.
        let frame = unsafe { ComRef::from_raw(frame) }.map(|f| f.to_com_ptr());
        *self.panel.frame.borrow_mut() = frame;
        kResultOk
    }

    unsafe fn canResize(&self) -> tresult {
        kResultTrue
    }

    unsafe fn checkSizeConstraint(&self, size: *mut ViewRect) -> tresult {
        // SAFETY: the host gives a valid rectangle or null.
        let Some(size) = (unsafe { size.as_mut() }) else {
            return kInvalidArgument;
        };
        size.right = size.right.max(size.left + SMALL_SIZE.0 as i32);
        size.bottom = size.bottom.max(size.top + SMALL_SIZE.1 as i32);
        kResultTrue
    }
}

impl IPlugViewContentScaleSupportTrait for View {
    unsafe fn setContentScaleFactor(&self, _factor: ScaleFactor) -> tresult {
        // A plugin on macOS makes its view larger then.
        #[cfg(target_os = "macos")]
        self.panel.size.set((1, 1));
        kResultOk
    }
}
