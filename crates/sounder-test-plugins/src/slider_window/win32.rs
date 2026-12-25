//! The Win32 form of the slider window.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::atomic::Ordering;

use windows_sys::Win32::Foundation::{GENERIC_ALL, HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BLACK_BRUSH, BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, GetStockObject,
    HBRUSH, HDC, InvalidateRect, PAINTSTRUCT, SetBkMode, SetTextColor, TRANSPARENT, TextOutW,
    WHITE_BRUSH,
};
use windows_sys::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleHandleExW,
};
use windows_sys::Win32::System::StationsAndDesktops::{CreateDesktopW, HDESK};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, IsWindow,
    RegisterClassExW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos,
    UnregisterClassW, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_PAINT,
    WM_PRINTCLIENT, WM_RBUTTONDOWN, WNDCLASSEXW, WS_CHILD, WS_VISIBLE,
};

use super::{OPEN_WINDOWS, SLIDER_COLOR, SliderEvent, WINDOW_EXIT_CODE};

/// The type of the parent window.
pub(crate) type ParentId = HWND;

/// The bit of a mouse message for button 1.
const BUTTON_1: usize = 1;

/// The part of the window that its procedure uses.
struct State {
    events: RefCell<VecDeque<SliderEvent>>,
    /// The size and the position of the picture.
    picture: Cell<((u32, u32), f64)>,
}

/// Make the desktop of the tests of this process, or give it again: its name and its
/// handle. The user never sees this desktop: a test on it opens no window on the screen
/// and does not take the keyboard. It goes away with the process.
///
/// # Panics
///
/// Panics if Windows makes no desktop.
pub fn hidden_desktop() -> (String, HDESK) {
    let name = format!("SounderTest{}", std::process::id());
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: the name lives during the call. The other arguments are optional.
    let desktop = unsafe { CreateDesktopW(wide.as_ptr(), null(), null(), 0, GENERIC_ALL, null()) };
    let error = std::io::Error::last_os_error();
    assert!(!desktop.is_null(), "no desktop for the tests: {error}");
    (name, desktop)
}

/// An open window. It closes when it drops.
pub(crate) struct SliderWindow {
    window: HWND,
    state: Rc<State>,
}

/// Give the zero-terminated name of the window class.
fn class_name() -> Vec<u16> {
    "SounderTestSlider\0".encode_utf16().collect()
}

/// Give this library: the class belongs to it, not to the program.
fn module() -> HMODULE {
    let mut module = null_mut();
    let flags =
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    let address = procedure as *const () as *const u16;
    // SAFETY: an address in this library and a place for the result.
    unsafe { GetModuleHandleExW(flags, address, &mut module) };
    module
}

impl SliderWindow {
    /// Open the window inside the window `parent`.
    pub(crate) fn open(parent: HWND, size: (u32, u32)) -> Option<Self> {
        let name = class_name();
        let state = Rc::new(State {
            events: RefCell::default(),
            picture: Cell::new((size, 0.0)),
        });
        // SAFETY: the name lives during the calls. The state lives longer than the window.
        // The class can exist already from another window.
        let window = unsafe {
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedure),
                hInstance: module(),
                lpszClassName: name.as_ptr(),
                ..WNDCLASSEXW::default()
            };
            RegisterClassExW(&class);
            let window = CreateWindowExW(
                0,
                name.as_ptr(),
                null(),
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                size.0 as i32,
                size.1 as i32,
                parent,
                null_mut(),
                module(),
                null(),
            );
            if window.is_null() {
                return None;
            }
            SetWindowLongPtrW(window, GWLP_USERDATA, Rc::as_ptr(&state) as isize);
            window
        };
        OPEN_WINDOWS.fetch_add(1, Ordering::SeqCst);
        Some(Self { window, state })
    }

    /// Give the next action of the user.
    pub(crate) fn next_event(&mut self) -> Option<SliderEvent> {
        self.state.events.borrow_mut().pop_front()
    }

    /// Set the size of the window.
    pub(crate) fn resize(&self, (width, height): (u32, u32)) {
        let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
        let (width, height) = (width as i32, height as i32);
        // SAFETY: a window of this thread.
        unsafe { SetWindowPos(self.window, null_mut(), 0, 0, width, height, flags) };
    }

    /// Draw the slider at `position` (0 to 1) if the position or the size is new.
    pub(crate) fn draw(&mut self, size: (u32, u32), position: f64) {
        if self.state.picture.replace((size, position)) != (size, position) {
            // SAFETY: a window of this thread. Windows then asks for the picture.
            unsafe { InvalidateRect(self.window, null(), 0) };
        }
    }
}

impl Drop for SliderWindow {
    fn drop(&mut self) {
        // SAFETY: a window of this thread, or one that went with its parent. The class
        // stays while another window uses it.
        unsafe {
            if IsWindow(self.window) != 0 {
                SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
                DestroyWindow(self.window);
            }
            UnregisterClassW(class_name().as_ptr(), module());
        }
        OPEN_WINDOWS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The window procedure: note the actions of the user and draw.
unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: the system calls with the arguments of the message. The state is there until
    // the drop of `SliderWindow`.
    unsafe {
        let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *const State;
        let Some(state) = state.as_ref() else {
            return DefWindowProcW(window, message, wparam, lparam);
        };
        let x = lparam as i16;
        let event = match message {
            WM_LBUTTONDOWN => SliderEvent::Press(x),
            WM_MOUSEMOVE if wparam & BUTTON_1 != 0 => SliderEvent::Move(x),
            WM_LBUTTONUP => SliderEvent::Release,
            WM_RBUTTONDOWN => SliderEvent::Big,
            WM_MBUTTONDOWN => std::process::exit(WINDOW_EXIT_CODE),
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(window, &mut paint);
                picture(dc, state.picture.get());
                EndPaint(window, &paint);
                return 0;
            }
            WM_PRINTCLIENT => {
                picture(wparam as HDC, state.picture.get());
                return 0;
            }
            _ => return DefWindowProcW(window, message, wparam, lparam),
        };
        state.events.borrow_mut().push_back(event);
        0
    }
}

/// Draw the slider, a tick for each 10 %, and the texts.
///
/// # Safety
///
/// `dc` must be a valid device context.
unsafe fn picture(dc: HDC, ((width, height), position): ((u32, u32), f64)) {
    let (width, height) = (width as i32, height as i32);
    let rect = |left: i32, top: i32, right: i32, bottom: i32| RECT {
        left,
        top,
        right,
        bottom,
    };
    // Windows wants blue, green, red.
    let color = SLIDER_COLOR.swap_bytes() >> 8;
    // SAFETY: the caller gives a valid device context. The brush lives while it draws.
    unsafe {
        let fill = |rect: RECT, brush: HBRUSH| FillRect(dc, &rect, brush);
        fill(rect(0, 0, width, height), GetStockObject(BLACK_BRUSH));
        let slider = CreateSolidBrush(color);
        let end = (f64::from(width) * position) as i32;
        fill(rect(0, 0, end, height / 2), slider);
        DeleteObject(slider);
        for tenth in 0..=10 {
            let x = (width - 1) * tenth / 10;
            let tick = rect(x, height / 2 + 2, x + 1, height / 2 + 10);
            fill(tick, GetStockObject(WHITE_BRUSH));
        }
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0x00ff_ffff);
        let texts = [
            (height - 42, "Test plugin of Sounder".to_owned()),
            (height - 22, format!("Level {:.0} %", position * 100.0)),
        ];
        for (y, text) in texts {
            let text: Vec<u16> = text.encode_utf16().collect();
            TextOutW(dc, 10, y, text.as_ptr(), text.len() as i32);
        }
    }
}
