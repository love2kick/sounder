//! Tests of the plugin windows on Windows.
//!
//! The windows open on a desktop of their own in the session of the user, which never
//! shows: no test opens a window on the screen or takes the keyboard.
#![cfg(windows)]
// Clippy knows only the test functions as test code, not their helpers.
#![allow(clippy::unwrap_used)]

#[allow(dead_code)]
mod common;

use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::atomic::Ordering;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use sounder_dsp::Device;
use sounder_engine::PluginProvider;
use sounder_model::DeviceId;
use sounder_plugin::{
    BLOCK_FRAMES, Catalog, Desktop, HostProgram, Owner, ParamEdit, PluginHost, PluginStatus,
    Scanner, catalog,
};
use sounder_test_plugins::slider_window::{
    BIG_SIZE, OPEN_WINDOWS, SLIDER_COLOR, SMALL_SIZE, START_SIZE, hidden_desktop,
};
use sounder_test_plugins::window_plugin::WINDOW_ID;
use sounder_test_plugins::{VST3_WINDOW_CID, library_file};
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetPixel, ReleaseDC,
    SelectObject,
};
use windows_sys::Win32::Storage::Xps::{PW_CLIENTONLY, PrintWindow};
use windows_sys::Win32::System::StationsAndDesktops::{
    EnumDesktopWindows, HDESK, SetThreadDesktop,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GW_CHILD, GetClientRect, GetWindow, GetWindowRect, GetWindowTextW,
    IsWindowVisible, PostMessageW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetWindowPos,
    WM_CLOSE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_RBUTTONDOWN,
};
use windows_sys::core::BOOL;

use common::{RATE, device, host};

/// The longest wait for a window or a plugin process.
const WAIT: Duration = Duration::from_secs(20);

const OWNER: Owner = Owner::Device(DeviceId(1));

/// The hidden desktop, for one test at a time.
struct Screen {
    name: String,
    desktop: HDESK,
    _turn: MutexGuard<'static, ()>,
}

/// Move this thread to the hidden desktop.
fn screen() -> Screen {
    static TURN: Mutex<()> = Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let (name, desktop) = hidden_desktop();
    assert_ne!(unsafe { SetThreadDesktop(desktop) }, 0);
    Screen {
        name,
        desktop,
        _turn: turn,
    }
}

unsafe extern "system" fn note_window(window: HWND, list: LPARAM) -> BOOL {
    let list = unsafe { &mut *(list as *mut Vec<HWND>) };
    list.push(window);
    1
}

impl Screen {
    fn desktop(&self) -> Desktop {
        Desktop {
            display: Some(self.name.clone()),
            main_window: None,
        }
    }

    /// Give the visible windows with `title`.
    fn windows(&self, title: &str) -> Vec<HWND> {
        let mut windows: Vec<HWND> = Vec::new();
        let list = &raw mut windows as LPARAM;
        unsafe { EnumDesktopWindows(self.desktop, Some(note_window), list) };
        windows.retain(|window| {
            let mut text = [0u16; 200];
            let length = unsafe { GetWindowTextW(*window, text.as_mut_ptr(), 200) };
            let text = String::from_utf16_lossy(&text[..length as usize]);
            text == title && unsafe { IsWindowVisible(*window) } != 0
        });
        windows
    }

    /// Give the color of the pixel at `x`, `y` of `window` (RGB).
    fn pixel(&self, window: HWND, x: i32, y: i32) -> u32 {
        let (width, height) = size(window).unwrap_or_default();
        unsafe {
            let screen = GetDC(null_mut());
            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, width as i32, height as i32);
            let old = SelectObject(dc, bitmap);
            PrintWindow(window, dc, PW_CLIENTONLY);
            let color = GetPixel(dc, x, y);
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
            ReleaseDC(null_mut(), screen);
            color.swap_bytes() >> 8
        }
    }
}

/// Give the window of the plugin inside `parent`.
fn content(parent: HWND) -> Option<HWND> {
    let child = unsafe { GetWindow(parent, GW_CHILD) };
    (!child.is_null()).then_some(child)
}

fn size(window: HWND) -> Option<(u32, u32)> {
    let mut rect = RECT::default();
    let known = unsafe { GetClientRect(window, &mut rect) } != 0;
    known.then_some((rect.right as u32, rect.bottom as u32))
}

/// Put a mouse message in the queue of `window`, like the system does.
fn mouse(window: HWND, message: u32, button_1: bool, x: i32) {
    let place = (10 << 16) | x as LPARAM;
    assert_ne!(
        unsafe { PostMessageW(window, message, usize::from(button_1), place) },
        0
    );
}

/// The host, the effect with the window and the screen of a test.
struct Rig<'a> {
    // The first field: the processor goes before its host, like in the program.
    effect: Box<dyn Device>,
    host: PluginHost,
    title: &'a str,
    screen: &'a Screen,
    changes: Vec<ParamEdit>,
}

/// Make a host with the VST3 test plugins in a bundle, like an installed plugin.
fn vst3_host() -> PluginHost {
    static FOLDER: LazyLock<PathBuf> = LazyLock::new(|| {
        let folder = sounder_test_dir::process_dir().join("vst3");
        let arch = std::env::consts::ARCH;
        let binary = folder.join(format!("SounderTest.vst3/Contents/{arch}-win"));
        std::fs::create_dir_all(&binary).unwrap();
        std::fs::copy(library_file(), binary.join("SounderTest.vst3")).unwrap();
        folder
    });
    let folders = [FOLDER.clone()];
    PluginHost::new(catalog::scan(&folders, &Scanner::InProcess, None, false))
}

/// The two plugin formats, each in the Sounder process and in its own process.
const KINDS: [(&str, bool); 4] = [
    (WINDOW_ID, false),
    (WINDOW_ID, true),
    (VST3_WINDOW_CID, false),
    (VST3_WINDOW_CID, true),
];

impl<'a> Rig<'a> {
    fn new(screen: &'a Screen, title: &'a str, (plugin, isolated): (&str, bool)) -> Self {
        let mut host = match (plugin == VST3_WINDOW_CID, isolated) {
            (true, _) => vst3_host(),
            (false, false) => host(),
            (false, true) => {
                let plugins = catalog::scan_file(&library_file()).unwrap();
                PluginHost::new(Catalog::from_plugins(plugins))
            }
        };
        host.set_host_program(Some(HostProgram {
            program: PathBuf::from(env!("CARGO_BIN_EXE_sounder-plugin-host")),
            args: Vec::new(),
        }));
        host.set_desktop(Some(screen.desktop()));
        let mut model = device(&mut host, 1, plugin);
        model.plugin.as_mut().unwrap().isolated = isolated;
        let effect = host.effect(&model, RATE);
        assert_eq!(host.is_isolated(OWNER), isolated);
        Self {
            effect,
            host,
            title,
            screen,
            changes: Vec::new(),
        }
    }

    /// Do the work of the main thread and of the audio thread one time.
    fn step(&mut self) {
        sounder_plugin::pump_messages();
        self.host.pump_windows();
        for _ in 0..BLOCK_FRAMES {
            self.effect.process(0.0, 0.0);
        }
        let (changes, _) = self.host.poll();
        self.changes.extend(changes.iter().map(|c| c.change.edit));
        std::thread::sleep(Duration::from_millis(2));
    }

    /// Work until `done` gives a value.
    fn wait<T>(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(value) = done(self) {
                return value;
            }
            let status = self.host.status(OWNER);
            assert!(start.elapsed() < WAIT, "no {what}: {status:?}");
            self.step();
        }
    }

    /// Open the window. Give the parent window and the window of the plugin.
    fn open(&mut self) -> (HWND, HWND) {
        self.wait("answer of the plugin", |rig| {
            rig.host.has_window(OWNER).then_some(())
        });
        self.host.open_window(OWNER, self.title).unwrap();
        self.wait("window", |rig| {
            let parent = *rig.screen.windows(rig.title).first()?;
            Some((parent, content(parent)?))
        })
    }

    fn wait_closed(&mut self) {
        self.wait("closed window", |rig| {
            let gone = rig.screen.windows(rig.title).is_empty();
            (gone && !rig.host.window_open(OWNER)).then_some(())
        });
    }
}

// Windows shows each window of a hidden desktop only after 2 s: few turns are enough.
#[test]
fn a_window_opens_draws_and_closes_again_and_again() {
    let screen = screen();
    for kind in KINDS {
        let mut rig = Rig::new(&screen, "Bus 1 · Gerät", kind);
        for _ in 0..2 {
            let (parent, content) = rig.open();
            assert_eq!(size(parent), Some(START_SIZE), "{kind:?}");
            rig.wait("picture of the slider", |rig| {
                (rig.screen.pixel(content, 5, 5) == SLIDER_COLOR).then_some(())
            });
            // A second request brings the same window to the front.
            rig.host.open_window(OWNER, rig.title).unwrap();
            assert_eq!(screen.windows(rig.title), [parent]);
            unsafe { PostMessageW(parent, WM_CLOSE, 0, 0) };
            rig.wait_closed();
            assert_eq!(OPEN_WINDOWS.load(Ordering::SeqCst), 0);
        }
        let status = rig.host.status(OWNER);
        assert!(matches!(status, Some(PluginStatus::Running)), "{status:?}");
    }
}

#[test]
fn a_drag_in_the_window_gives_begin_values_and_end() {
    let screen = screen();
    for kind in KINDS {
        let mut rig = Rig::new(&screen, "Drag · Test", kind);
        let (_, content) = rig.open();
        let width = START_SIZE.0 as i32;
        mouse(content, WM_LBUTTONDOWN, true, width / 2);
        mouse(content, WM_MOUSEMOVE, true, width / 4 * 3);
        mouse(content, WM_LBUTTONUP, false, width / 4 * 3);
        rig.wait("end of the drag", |rig| {
            (rig.changes.last() == Some(&ParamEdit::End)).then_some(())
        });
        assert_eq!(rig.changes.first(), Some(&ParamEdit::Begin), "{kind:?}");
        let values = rig
            .changes
            .iter()
            .filter(|c| matches!(c, ParamEdit::Value(_)));
        assert!(values.count() > 0, "{kind:?} {:?}", rig.changes);

        // The window follows a value of Sounder.
        rig.effect.set_param(0, 0.0);
        rig.wait("new picture", |rig| {
            (rig.screen.pixel(content, width / 2, 5) == 0).then_some(())
        });
    }
}

#[test]
fn the_sizes_of_the_window_and_the_plugin_follow_each_other() {
    let screen = screen();
    for kind in KINDS {
        let mut rig = Rig::new(&screen, "Size · Test", kind);
        let (parent, content) = rig.open();
        let both = |rig: &mut Rig, wish: (u32, u32)| {
            rig.wait(&format!("size {wish:?} {kind:?}"), |_| {
                ([parent, content].map(size) == [Some(wish); 2]).then_some(())
            });
        };
        // The plugin asks for a size.
        mouse(content, WM_RBUTTONDOWN, false, 5);
        both(&mut rig, BIG_SIZE);
        // The user changes the size, also to one that the plugin does not take. The
        // system gives each window with a title bar a smallest width.
        let (mut outer, inner) = (RECT::default(), BIG_SIZE);
        unsafe { GetWindowRect(parent, &mut outer) };
        let frame = (
            outer.right - outer.left - inner.0 as i32,
            outer.bottom - outer.top - inner.1 as i32,
        );
        for (wish, taken) in [((260, 130), (260, 130)), ((260, 20), (260, SMALL_SIZE.1))] {
            let flags = SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE;
            let (width, height) = (wish.0 + frame.0, wish.1 + frame.1);
            unsafe { SetWindowPos(parent, null_mut(), 0, 0, width, height, flags) };
            both(&mut rig, taken);
        }
    }
}

#[test]
fn a_window_closes_with_its_plugin_and_opens_again_after_a_restart() {
    let screen = screen();
    for plugin in [WINDOW_ID, VST3_WINDOW_CID] {
        let mut rig = Rig::new(&screen, "Life · Test", (plugin, false));
        rig.open();
        // The graph gets a new instance of the same plugin.
        let model = device(&mut rig.host, 1, plugin);
        rig.host.retire(OWNER);
        assert!(screen.windows(rig.title).is_empty());
        rig.effect = rig.host.effect(&model, RATE);
        rig.wait("window of the new instance", |rig| {
            (rig.screen.windows(rig.title).len() == 1).then_some(())
        });
        // The project has no such plugin any more.
        rig.host.close_unused_windows(&[]);
        rig.wait_closed();
        // The host ends with an open window.
        rig.open();
        drop(rig);
        assert!(screen.windows("Life · Test").is_empty());
    }
}

#[test]
fn a_window_that_goes_away_or_crashes_ends_no_process() {
    let screen = screen();
    for plugin in [WINDOW_ID, VST3_WINDOW_CID] {
        let mut rig = Rig::new(&screen, "Dead · Test", (plugin, false));
        let (parent, _) = rig.open();
        unsafe { DestroyWindow(parent) };
        rig.wait_closed();
        rig.open();
        drop(rig);

        let mut rig = Rig::new(&screen, "Crash · Test", (plugin, true));
        let (_, content) = rig.open();
        mouse(content, WM_MBUTTONDOWN, false, 5);
        rig.wait_closed();
        let status = rig.host.status(OWNER);
        assert!(
            matches!(status, Some(PluginStatus::Crashed(_))),
            "{status:?}"
        );
    }
}

#[test]
fn a_desktop_that_does_not_exist_gives_an_error() {
    let mut host = host();
    let model = device(&mut host, 1, WINDOW_ID);
    let _effect = host.effect(&model, RATE);
    host.set_desktop(Some(Desktop {
        display: Some("SounderNoSuchDesktop".into()),
        main_window: None,
    }));
    let error = host.open_window(OWNER, "Test").unwrap_err();
    assert!(error.to_string().contains("desktop"), "{error}");
    assert!(!host.window_open(OWNER));
}
