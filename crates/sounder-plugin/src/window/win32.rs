//! The parent window of a plugin on Windows.
//!
//! The window belongs to the thread that makes it. The event loop of this thread
//! gives it its messages: the loop of the main window, or [`pump_messages`] in a
//! plugin process and in the console. The window procedure only notes the events, and
//! [`ParentWindow::events`] gives them to the host. Thus it never calls a plugin while
//! the plugin calls the host.

use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{GENERIC_ALL, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BLACK_BRUSH, ClientToScreen, GetMonitorInfoW, GetStockObject, HMONITOR,
    MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Ole::OleInitialize;
use windows_sys::Win32::System::StationsAndDesktops::{OpenDesktopW, SetThreadDesktop};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem,
    GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_DBLCLKS, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GWLP_USERDATA, GetClientRect, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId,
    IDC_ARROW, IsIconic, IsWindow, LoadCursorW, LoadIconW, MSG, PM_REMOVE, PeekMessageW,
    RegisterClassExW, SIZE_MINIMIZED, SW_RESTORE, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOZORDER, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, WM_CLOSE, WM_KEYDOWN, WM_NCCREATE, WM_NCDESTROY, WM_SIZE, WM_SIZING,
    WMSZ_BOTTOM, WMSZ_TOP, WMSZ_TOPLEFT, WMSZ_TOPRIGHT, WNDCLASSEXW, WS_CAPTION, WS_CLIPCHILDREN,
    WS_MAXIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME,
};

use super::{Desktop, ResizeRule, WindowEvent, WindowSpec, checked_size, raw_handle};
use crate::PluginError;

/// The pixels for each inch at the scale 1.0.
const BASE_DPI: f64 = 96.0;

/// The most messages of one call of [`pump_messages`]: a plugin that always paints must
/// not stop the loop of its process.
const MAX_MESSAGES: usize = 500;

/// Tell Windows that this process draws with the real pixels of each screen.
///
/// Call it before the first plugin loads: a plugin reads the mode at its start, and the
/// first window of the process fixes it.
pub(crate) fn use_real_pixels() {
    // SAFETY: a call without pointers to our data. A second call fails without an effect.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Prepare this thread for windows of plugins: they need COM, for example for drag and
/// drop. In the program, the main window did it already.
fn prepare_thread() {
    thread_local! {
        static READY: Cell<bool> = const { Cell::new(false) };
    }
    if !READY.replace(true) {
        // SAFETY: the reserved argument is null. The end of the process ends COM.
        unsafe { OleInitialize(null()) };
    }
}

/// Let this thread open its windows on the desktop `name` of Windows.
fn use_desktop(name: &str) -> Result<(), PluginError> {
    thread_local! {
        static USED: RefCell<Option<String>> = const { RefCell::new(None) };
    }
    // A thread with a window cannot change its desktop, also not to the same one.
    if USED.with_borrow(|used| used.as_deref() == Some(name)) {
        return Ok(());
    }
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // SAFETY: the name lives during the call. The thread uses the desktop until its end:
    // the handle must not close.
    let found = unsafe {
        let desktop = OpenDesktopW(wide.as_ptr(), 0, 0, GENERIC_ALL);
        !desktop.is_null() && SetThreadDesktop(desktop) != 0
    };
    if !found {
        let error = std::io::Error::last_os_error();
        let text = format!("the desktop {name} does not open: {error}");
        return Err(PluginError::Window(text));
    }
    USED.set(Some(name.to_owned()));
    Ok(())
}

/// Give the waiting messages of this thread to its windows. Does not wait.
///
/// Only for a thread without another event loop.
pub(crate) fn pump_messages() {
    // SAFETY: the message is a plain structure that the system fills.
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        for _ in 0..MAX_MESSAGES {
            if PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) == 0 {
                break;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// The desktop of Windows.
pub(crate) struct WindowSystem {
    main: Option<HWND>,
}

impl WindowSystem {
    /// Use the desktop of this thread, or the one that `desktop` names.
    ///
    /// # Errors
    ///
    /// Gives an error if the named desktop does not open.
    pub(crate) fn connect(desktop: &Desktop) -> Result<Self, PluginError> {
        if let Some(name) = &desktop.display {
            use_desktop(name)?;
        }
        prepare_thread();
        Ok(Self {
            main: live_window(desktop.main_window),
        })
    }

    fn dpi(&self) -> u32 {
        // SAFETY: calls without pointers to our data. A window that is gone gives 0.
        let dpi = unsafe { self.main.map_or(0, |main| GetDpiForWindow(main)) };
        if dpi > 0 {
            dpi
        } else {
            // SAFETY: a call without arguments.
            unsafe { GetDpiForSystem() }
        }
    }

    /// The scale of the screen with the main window for the plugin (1.0 is 96 dots for each
    /// inch).
    pub(crate) fn scale(&self) -> Option<f64> {
        Some((f64::from(self.dpi()) / BASE_DPI).clamp(0.5, 8.0))
    }

    /// Make the window of `spec`. It shows after [`ParentWindow::show`].
    ///
    /// # Errors
    ///
    /// Gives an error if Windows refuses the window.
    pub(crate) fn open(self, spec: &WindowSpec<'_>) -> Result<ParentWindow, PluginError> {
        let failed = || {
            let error = std::io::Error::last_os_error();
            PluginError::Window(format!("Windows gave no window: {error}"))
        };
        let class = window_class().ok_or_else(failed)?;
        let style = style_of(spec.resize);
        let size = checked_size(spec.size);
        let state = Rc::new(State {
            events: RefCell::default(),
            resize: spec.resize,
        });
        let title: Vec<u16> = spec.title.encode_utf16().chain([0]).collect();
        // An owner in another process would connect the input of both processes: a plugin
        // that hangs would then stop the main window too.
        let main = live_window(spec.main_window);
        let owner = main.filter(|main| on_this_thread(*main));
        // SAFETY: the class and the title live during the call. The window keeps a pointer
        // to the state, which `ParentWindow` holds until the window is gone.
        let window = unsafe {
            CreateWindowExW(
                0,
                class as usize as *const u16,
                title.as_ptr(),
                style,
                0,
                0,
                size.0 as i32,
                size.1 as i32,
                owner.unwrap_or(null_mut()),
                null_mut(),
                GetModuleHandleW(null()),
                Rc::as_ptr(&state).cast(),
            )
        };
        if window.is_null() {
            return Err(failed());
        }
        let window = ParentWindow {
            window,
            style,
            state,
        };
        window.put(spec.place, size, main);
        window.state.events.borrow_mut().clear();
        Ok(window)
    }
}

/// Give the window `id`, or `None` if it is gone.
fn live_window(id: Option<u32>) -> Option<HWND> {
    // SAFETY: the call takes each value and tells if it is a window.
    id.map(raw_handle)
        .filter(|window| unsafe { IsWindow(*window) } != 0)
}

/// Tell if `window` belongs to this thread.
fn on_this_thread(window: HWND) -> bool {
    // SAFETY: the process ID is optional.
    unsafe { GetWindowThreadProcessId(window, null_mut()) == GetCurrentThreadId() }
}

/// Give the parts of the frame for the way in which the size can change.
fn style_of(resize: ResizeRule) -> u32 {
    let base = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    match resize {
        ResizeRule::Fixed => base,
        ResizeRule::Ratio(..) => base | WS_THICKFRAME,
        ResizeRule::Free => base | WS_THICKFRAME | WS_MAXIMIZEBOX,
    }
}

/// Register the class of the plugin windows one time, and give its atom.
fn window_class() -> Option<u16> {
    static CLASS: OnceLock<u16> = OnceLock::new();
    let name: Vec<u16> = "SounderPluginWindow\0".encode_utf16().collect();
    let atom = *CLASS.get_or_init(|| {
        // SAFETY: the name lives during the call, and the procedure for the full program.
        // The number 1 is the icon of the program file. A file without it gives null.
        unsafe {
            let module = GetModuleHandleW(null());
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(procedure),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: module,
                hIcon: LoadIconW(module, std::ptr::without_provenance(1)),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: GetStockObject(BLACK_BRUSH),
                lpszMenuName: null(),
                lpszClassName: name.as_ptr(),
                hIconSm: null_mut(),
            })
        }
    });
    (atom != 0).then_some(atom)
}

/// The part of a window that its procedure uses.
struct State {
    events: RefCell<Vec<WindowEvent>>,
    resize: ResizeRule,
}

impl State {
    fn note(&self, event: WindowEvent) {
        self.events.borrow_mut().push(event);
    }
}

/// The window procedure: note the events for [`ParentWindow::events`].
unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: the system calls with the arguments of the message. The pointer to the state
    // is there from `WM_NCCREATE` until `ParentWindow` takes it back in its drop.
    unsafe {
        if message == WM_NCCREATE {
            let create = &*(lparam as *const CREATESTRUCTW);
            SetWindowLongPtrW(window, GWLP_USERDATA, create.lpCreateParams as isize);
        }
        let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *const State;
        let Some(state) = state.as_ref() else {
            return DefWindowProcW(window, message, wparam, lparam);
        };
        match message {
            // The host closes the window: the plugin must let its part go first.
            WM_CLOSE => {
                state.note(WindowEvent::Close);
                return 0;
            }
            WM_NCDESTROY => {
                state.note(WindowEvent::Close);
                SetWindowLongPtrW(window, GWLP_USERDATA, 0);
            }
            WM_SIZE if wparam != SIZE_MINIMIZED as usize => {
                let (width, height) = (lparam & 0xffff, (lparam >> 16) & 0xffff);
                state.note(WindowEvent::Resized(width as u32, height as u32));
            }
            WM_SIZING => {
                if let ResizeRule::Ratio(w, h) = state.resize {
                    let rect = &mut *(lparam as *mut RECT);
                    keep_ratio(rect, frame_size(window), wparam as u32, (w, h));
                    return 1;
                }
            }
            // Bit 30: the key was down already.
            WM_KEYDOWN if wparam == VK_SPACE as usize && lparam & (1 << 30) == 0 => {
                let down = |key: u16| GetKeyState(i32::from(key)) < 0;
                if ![VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
                    .into_iter()
                    .any(down)
                {
                    state.note(WindowEvent::Space);
                    return 0;
                }
            }
            _ => {}
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}

/// Give the width and the height of the frame of `window` without its content.
fn frame_size(window: HWND) -> (i32, i32) {
    let (mut outer, mut inner) = (RECT::default(), RECT::default());
    // SAFETY: two places for the results. A window that is gone leaves them empty.
    unsafe {
        GetWindowRect(window, &mut outer);
        GetClientRect(window, &mut inner);
    }
    (
        (outer.right - outer.left) - inner.right,
        (outer.bottom - outer.top) - inner.bottom,
    )
}

/// Change `rect`, the new place of a window during a drag of `edge`, so that the content
/// inside the `frame` has the ratio `w` to `h`.
fn keep_ratio(rect: &mut RECT, frame: (i32, i32), edge: u32, (w, h): (u32, u32)) {
    let (w, h) = (f64::from(w.max(1)), f64::from(h.max(1)));
    let width = f64::from((rect.right - rect.left - frame.0).max(1));
    let height = f64::from((rect.bottom - rect.top - frame.1).max(1));
    if matches!(edge, WMSZ_TOP | WMSZ_BOTTOM) {
        rect.right = rect.left + frame.0 + (height * w / h).round() as i32;
        return;
    }
    let height = frame.1 + (width * h / w).round() as i32;
    if matches!(edge, WMSZ_TOPLEFT | WMSZ_TOPRIGHT) {
        rect.top = rect.bottom - height;
    } else {
        rect.bottom = rect.top + height;
    }
}

/// A window that holds the window of a plugin.
///
/// Dropping it closes the window. The plugin must let its own window go before.
pub(crate) struct ParentWindow {
    window: HWND,
    style: u32,
    state: Rc<State>,
}

impl ParentWindow {
    /// The handle of the window (see [`raw_handle`]).
    pub(crate) fn id(&self) -> u32 {
        // Windows uses only the low 32 bits of a window handle.
        self.window as usize as u32
    }

    /// The window in the form of the plugin formats.
    pub(crate) fn handle(&self) -> *mut std::ffi::c_void {
        raw_handle(self.id())
    }

    /// Give the rectangle of the full window for a content at (0, 0) with `size`.
    fn outer(&self, size: (u32, u32)) -> RECT {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: size.0 as i32,
            bottom: size.1 as i32,
        };
        // SAFETY: a valid rectangle.
        unsafe {
            let dpi = GetDpiForWindow(self.window).max(1);
            AdjustWindowRectExForDpi(&mut rect, self.style, 0, 0, dpi);
        }
        rect
    }

    /// Put the content of `size` at `place`, or the window in the middle of `main`.
    fn put(&self, place: Option<(i32, i32)>, size: (u32, u32), main: Option<HWND>) {
        // The first move brings the window to its screen: the frame can have another
        // size there. The second one uses this size.
        for _ in 0..2 {
            let outer = self.outer(size);
            let (width, height) = (outer.right - outer.left, outer.bottom - outer.top);
            let known = place.map(|(x, y)| (x + outer.left, y + outer.top));
            let at = known.filter(|at| on_a_screen(*at, (width, height)));
            let (x, y) = at.unwrap_or_else(|| {
                let area = screen_around(main);
                let around = main.and_then(shown_rect).unwrap_or(area);
                middle(&around, &area, (width, height))
            });
            // SAFETY: a window of this thread.
            unsafe {
                let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                SetWindowPos(self.window, null_mut(), x, y, width, height, flags);
            }
        }
    }

    /// Show the window.
    pub(crate) fn show(&self) {
        // SAFETY: a window of this thread.
        unsafe { ShowWindow(self.window, SW_SHOWNORMAL) };
        self.activate();
    }

    /// Bring the window to the front and give it the keyboard.
    pub(crate) fn activate(&self) {
        // SAFETY: a window of this thread. Windows can refuse the front: the
        // window then blinks in the task bar.
        unsafe {
            if IsIconic(self.window) != 0 {
                ShowWindow(self.window, SW_RESTORE);
            }
            SetForegroundWindow(self.window);
        }
    }

    /// Change the size of the window.
    pub(crate) fn set_size(&self, size: (u32, u32)) {
        let outer = self.outer(checked_size(size));
        let (width, height) = (outer.right - outer.left, outer.bottom - outer.top);
        // SAFETY: a window of this thread.
        unsafe {
            let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
            SetWindowPos(self.window, null_mut(), 0, 0, width, height, flags);
        }
    }

    /// The place of the content on the screen, or `None` if the window is gone or small in
    /// the task bar.
    pub(crate) fn place(&self) -> Option<(i32, i32)> {
        let mut at = POINT { x: 0, y: 0 };
        // SAFETY: a valid place for the result. A window that is gone gives 0.
        let known =
            unsafe { IsIconic(self.window) == 0 && ClientToScreen(self.window, &mut at) != 0 };
        known.then_some((at.x, at.y))
    }

    /// Give the events since the last call. Does not wait. Of more than one
    /// new size, only the last one comes.
    pub(crate) fn events(&self) -> Vec<WindowEvent> {
        let mut events = self.state.events.take();
        let sized = |event: &WindowEvent| matches!(event, WindowEvent::Resized(..));
        let last = events.iter().rfind(|event| sized(event)).copied();
        events.retain(|event| !sized(event));
        events.extend(last);
        events
    }
}

impl Drop for ParentWindow {
    fn drop(&mut self) {
        // SAFETY: a window of this thread, or one that is gone. The procedure gets no
        // state any more, and the state lives until the end of this drop.
        unsafe {
            if IsWindow(self.window) != 0 {
                SetWindowLongPtrW(self.window, GWLP_USERDATA, 0);
                DestroyWindow(self.window);
            }
        }
    }
}

/// Give the place of `window`, or `None` if it does not show.
fn shown_rect(window: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    // SAFETY: a valid place for the result.
    let known = unsafe { IsIconic(window) == 0 && GetWindowRect(window, &mut rect) != 0 };
    known.then_some(rect)
}

/// Give the free area (without the task bar) of the screen with `window`, or of the
/// first screen.
fn screen_around(window: Option<HWND>) -> RECT {
    let rect = window.and_then(shown_rect).unwrap_or_default();
    // SAFETY: a valid rectangle. The nearest screen always exists.
    work_area(unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST) })
}

fn work_area(screen: HMONITOR) -> RECT {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..MONITORINFO::default()
    };
    // SAFETY: a structure with its size. An error leaves the area empty.
    unsafe { GetMonitorInfoW(screen, &mut info) };
    info.rcWork
}

/// Tell if a window at `x`, `y` shows on a screen: the screen of its last place can be gone.
fn on_a_screen((x, y): (i32, i32), (width, height): (i32, i32)) -> bool {
    let rect = RECT {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    };
    // SAFETY: a valid rectangle.
    !unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONULL) }.is_null()
}

/// Give the place of a window of `size` in the middle of `around` and inside `area`. A
/// window larger than the area keeps its title bar on the screen.
fn middle(around: &RECT, area: &RECT, size: (i32, i32)) -> (i32, i32) {
    let side = |start: i32, end: i32, first: i32, last: i32, size: i32| {
        (start + (end - start - size) / 2)
            .min(last - size)
            .max(first)
    };
    (
        side(around.left, around.right, area.left, area.right, size.0),
        side(around.top, around.bottom, area.top, area.bottom, size.1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GW_OWNER, GetDesktopWindow, GetWindow, SendMessageW, WMSZ_RIGHT,
    };

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    /// Open a window that stays hidden: the tests show nothing on the desktop of the user.
    fn hidden(resize: ResizeRule, place: Option<(i32, i32)>) -> ParentWindow {
        let system = WindowSystem::connect(&Desktop::default()).unwrap();
        let spec = WindowSpec {
            title: "Bus · Gerät",
            size: (400, 300),
            resize,
            main_window: None,
            place,
        };
        system.open(&spec).unwrap()
    }

    fn content(window: &ParentWindow) -> (i32, i32) {
        let mut rect = RECT::default();
        unsafe { GetClientRect(raw_handle(window.id()), &mut rect) };
        (rect.right, rect.bottom)
    }

    #[test]
    fn the_content_has_the_size_and_the_place_that_the_host_wants() {
        for rule in [ResizeRule::Fixed, ResizeRule::Free, ResizeRule::Ratio(4, 3)] {
            let window = hidden(rule, Some((120, 140)));
            assert_eq!(content(&window), (400, 300), "{rule:?}");
            assert_eq!(window.place(), Some((120, 140)));
            window.set_size((500, 200));
            assert_eq!(content(&window), (500, 200));
            window.set_size((450, 250));
            assert_eq!(window.events(), [WindowEvent::Resized(450, 250)]);
            assert_eq!(window.events(), []);
        }
    }

    #[test]
    fn a_window_stays_over_the_main_window_of_its_thread() {
        let main = hidden(ResizeRule::Free, None);
        let owner_of =
            |window: &ParentWindow| unsafe { GetWindow(raw_handle(window.id()), GW_OWNER) };
        let open = |main_window| {
            let desktop = Desktop {
                display: None,
                main_window,
            };
            let spec = WindowSpec {
                title: "Test",
                size: (400, 300),
                resize: ResizeRule::Free,
                main_window,
                place: None,
            };
            WindowSystem::connect(&desktop).unwrap().open(&spec)
        };
        assert_eq!(
            owner_of(&open(Some(main.id())).unwrap()),
            raw_handle(main.id())
        );
        // A main window that is gone, or one of another process (the plugin process).
        assert!(owner_of(&open(Some(1)).unwrap()).is_null());
        let other = unsafe { GetDesktopWindow() } as usize as u32;
        assert!(owner_of(&open(Some(other)).unwrap()).is_null());
    }

    #[test]
    fn a_place_on_no_screen_gives_the_middle() {
        let window = hidden(ResizeRule::Free, Some((90_000, 90_000)));
        let (x, y) = window.place().unwrap();
        assert!(on_a_screen((x, y), (400, 300)), "{x} {y}");
    }

    #[test]
    fn the_close_button_only_tells_the_host() {
        let window = hidden(ResizeRule::Free, None);
        let handle = raw_handle(window.id());
        unsafe { SendMessageW(handle, WM_CLOSE, 0, 0) };
        assert_eq!(window.events(), [WindowEvent::Close]);
        assert_ne!(unsafe { IsWindow(handle) }, 0, "the host closes it");
        drop(window);
        assert_eq!(unsafe { IsWindow(handle) }, 0);
    }

    #[test]
    fn a_window_that_somebody_destroys_is_closed() {
        let window = hidden(ResizeRule::Free, None);
        unsafe { DestroyWindow(raw_handle(window.id())) };
        assert!(window.events().contains(&WindowEvent::Close));
        assert_eq!(window.place(), None);
    }

    #[test]
    fn space_comes_one_time_for_a_held_key() {
        let window = hidden(ResizeRule::Free, None);
        let handle = raw_handle(window.id());
        for repeat in [0, 1 << 30] {
            unsafe { SendMessageW(handle, WM_KEYDOWN, VK_SPACE as usize, repeat) };
        }
        assert_eq!(window.events(), [WindowEvent::Space]);
    }

    #[test]
    fn a_drag_keeps_the_ratio_of_the_content() {
        // The frame has 10 x 30 pixels, the content 200 x 100.
        let mut right = rect(0, 0, 410, 130);
        keep_ratio(&mut right, (10, 30), WMSZ_RIGHT, (2, 1));
        assert_eq!((right.right, right.bottom), (410, 230));
        let mut bottom = rect(0, 0, 210, 330);
        keep_ratio(&mut bottom, (10, 30), WMSZ_BOTTOM, (2, 1));
        assert_eq!((bottom.right, bottom.bottom), (610, 330));
        let mut corner = rect(0, 100, 410, 230);
        keep_ratio(&mut corner, (10, 30), WMSZ_TOPLEFT, (2, 1));
        assert_eq!((corner.top, corner.bottom), (0, 230));
    }

    #[test]
    fn a_new_window_is_in_the_middle_of_the_main_window() {
        let area = rect(0, 0, 1920, 1040);
        let main = rect(100, 50, 1100, 850);
        assert_eq!(middle(&main, &area, (400, 200)), (400, 350));
        assert_eq!(middle(&main, &area, (3000, 2000)), (0, 0));
        // A screen at the left of the first one has negative places.
        let left = rect(-1920, 0, 0, 1040);
        assert_eq!(middle(&left, &left, (400, 200)), (-1160, 420));
    }
}
