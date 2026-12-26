//! The Cocoa form of the slider window: an `NSView`.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::atomic::Ordering;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSColor, NSEvent, NSRectFill, NSView};
use objc2_core_foundation::{
    CFAbsoluteTimeGetCurrent, CFRetained, CFRunLoop, CFRunLoopTimer, CFRunLoopTimerContext,
    kCFRunLoopCommonModes,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::{OPEN_WINDOWS, SLIDER_COLOR, SliderEvent, WINDOW_EXIT_CODE};

/// The type of the parent window: an `NSView`.
pub(crate) type ParentId = *mut c_void;

/// The part of the window that its view uses.
struct State {
    events: RefCell<VecDeque<SliderEvent>>,
    /// The size and the position of the picture.
    picture: Cell<((u32, u32), f64)>,
}

define_class!(
    // SAFETY: `NSView` permits subclasses. The class does not implement `Drop`.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Rc<State>]
    struct SliderView;

    impl SliderView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// Take the click that brings the window to the front.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            picture(self.ivars().picture.get());
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            self.note(SliderEvent::Press(self.place(event)));
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            self.note(SliderEvent::Move(self.place(event)));
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            self.note(SliderEvent::Release);
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, _event: &NSEvent) {
            self.note(SliderEvent::Big);
        }

        #[unsafe(method(otherMouseDown:))]
        fn other_mouse_down(&self, _event: &NSEvent) {
            std::process::exit(WINDOW_EXIT_CODE);
        }
    }
);

impl SliderView {
    fn note(&self, event: SliderEvent) {
        self.ivars().events.borrow_mut().push_back(event);
    }

    /// Give the place of the pointer from the left side of the view.
    fn place(&self, event: &NSEvent) -> i16 {
        self.convertPoint_fromView(event.locationInWindow(), None).x as i16
    }
}

/// Draw the slider and a tick for each 10 %.
fn picture(((width, height), position): ((u32, u32), f64)) {
    let (width, height) = (f64::from(width), f64::from(height));
    let fill = |color: &NSColor, x: f64, y: f64, width: f64, height: f64| {
        color.setFill();
        NSRectFill(NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)));
    };
    let part = |shift: u32| f64::from((SLIDER_COLOR >> shift) & 0xff) / 255.0;
    let slider = NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), 1.0);
    fill(&NSColor::blackColor(), 0.0, 0.0, width, height);
    fill(&slider, 0.0, 0.0, width * position, height / 2.0);
    for tenth in 0..=10 {
        let x = ((width - 1.0) * f64::from(tenth) / 10.0).floor();
        fill(&NSColor::whiteColor(), x, height / 2.0 + 2.0, 1.0, 8.0);
    }
}

/// An open window. It closes when it drops.
pub(crate) struct SliderWindow {
    view: Retained<SliderView>,
    state: Rc<State>,
}

impl SliderWindow {
    /// Open the view inside the `NSView` `parent`. Gives `None` on another thread than the
    /// main thread.
    pub(crate) fn open(parent: ParentId, size: (u32, u32)) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        // SAFETY: the host gives a view that lives longer than this window, or null.
        let parent = unsafe { parent.cast::<NSView>().as_ref() }?;
        let state = Rc::new(State {
            events: RefCell::default(),
            picture: Cell::new((size, 0.0)),
        });
        let view = SliderView::alloc(mtm).set_ivars(Rc::clone(&state));
        let rect = NSRect::new(NSPoint::ZERO, ns_size(size));
        // SAFETY: the initializer of `NSView` with its argument type.
        let view: Retained<SliderView> = unsafe { msg_send![super(view), initWithFrame: rect] };
        parent.addSubview(&view);
        OPEN_WINDOWS.fetch_add(1, Ordering::SeqCst);
        Some(Self { view, state })
    }

    /// Give the next action of the user.
    pub(crate) fn next_event(&mut self) -> Option<SliderEvent> {
        self.state.events.borrow_mut().pop_front()
    }

    /// Set the size of the view.
    pub(crate) fn resize(&self, size: (u32, u32)) {
        self.view.setFrameSize(ns_size(size));
    }

    /// Draw the slider at `position` (0 to 1) if the position or the size is new.
    pub(crate) fn draw(&mut self, size: (u32, u32), position: f64) {
        if self.state.picture.replace((size, position)) != (size, position) {
            self.view.setNeedsDisplay(true);
        }
    }
}

impl Drop for SliderWindow {
    fn drop(&mut self) {
        self.view.removeFromSuperview();
        OPEN_WINDOWS.fetch_sub(1, Ordering::SeqCst);
    }
}

fn ns_size((width, height): (u32, u32)) -> NSSize {
    NSSize::new(f64::from(width), f64::from(height))
}

/// The work of a [`RunLoopTimer`].
type Work = Box<dyn Fn()>;

/// A timer in the run loop of this thread. It stops when it drops.
pub(crate) struct RunLoopTimer {
    timer: CFRetained<CFRunLoopTimer>,
    /// The timer has the address of the inner box.
    _work: Box<Work>,
}

impl RunLoopTimer {
    /// Call `work` each `milliseconds`.
    pub(crate) fn start(milliseconds: u64, work: impl Fn() + 'static) -> Option<Self> {
        let work: Box<Work> = Box::new(Box::new(work));
        let mut context = CFRunLoopTimerContext {
            version: 0,
            info: std::ptr::from_ref::<Work>(&work).cast_mut().cast(),
            retain: None,
            release: None,
            copyDescription: None,
        };
        let period = milliseconds as f64 / 1000.0;
        // SAFETY: the system copies the context. The work lives until the drop stops the timer.
        let timer = unsafe {
            CFRunLoopTimer::new(
                None,
                CFAbsoluteTimeGetCurrent() + period,
                period,
                0,
                0,
                Some(call_work),
                &mut context,
            )
        }?;
        // SAFETY: a constant of the system.
        CFRunLoop::current()?.add_timer(Some(&timer), unsafe { kCFRunLoopCommonModes });
        Some(Self { timer, _work: work })
    }
}

impl Drop for RunLoopTimer {
    fn drop(&mut self) {
        self.timer.invalidate();
    }
}

unsafe extern "C-unwind" fn call_work(_timer: *mut CFRunLoopTimer, work: *mut c_void) {
    // SAFETY: the address from `RunLoopTimer::start`, which is valid until the timer stops.
    let work = unsafe { &*work.cast::<Work>() };
    work();
}
