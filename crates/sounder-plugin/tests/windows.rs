//! Tests of the plugin windows on a test display.
//!
//! Most of these tests need an X server of their own: start one (for example
//! `Xvfb :98` or `Xephyr :98`) and set `SOUNDER_TEST_DISPLAY=:98`. Without the
//! variable they tell that they do nothing. They never use `DISPLAY`: no
//! test opens a window on the display of the user.
#![cfg(target_os = "linux")]
// Clippy knows only the test functions as test code, not their helpers.
#![allow(clippy::unwrap_used)]

#[allow(dead_code)]
mod common;

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use sounder_dsp::Device;
use sounder_engine::PluginProvider;
use sounder_model::{DeviceId, TrackId};
use sounder_plugin::{
    BLOCK_FRAMES, Catalog, Desktop, HostProgram, Owner, ParamEdit, PluginHost, PluginStatus,
    Scanner, catalog,
};
use sounder_test_plugins::slider_window::{
    BIG_SIZE, OPEN_WINDOWS, SLIDER_COLOR, SMALL_SIZE, START_SIZE, TEST_DISPLAY,
};
use sounder_test_plugins::window_plugin::{WINDOW_ID, WINDOW_LATENCY};
use sounder_test_plugins::{VST3_GAIN_CID, VST3_SINE_CID, VST3_WINDOW_CID};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ButtonPressEvent, ClientMessageEvent, ConfigureWindowAux, ConnectionExt, EventMask,
    ImageFormat, KeyButMask, MotionNotifyEvent, Window,
};
use x11rb::rust_connection::RustConnection;

use common::{RATE, device, host, instrument};

/// The longest wait for a window or a plugin process.
const WAIT: Duration = Duration::from_secs(10);

const OWNER: Owner = Owner::Device(DeviceId(1));

/// The test display, for one test at a time.
struct Screen {
    name: String,
    connection: RustConnection,
    root: Window,
    _turn: MutexGuard<'static, ()>,
}

/// Connect to the test display, or tell why the test does nothing.
fn screen() -> Option<Screen> {
    static TURN: Mutex<()> = Mutex::new(());
    let name = std::env::var(TEST_DISPLAY).unwrap_or_default();
    if name.is_empty() || std::env::var("DISPLAY").is_ok_and(|user| user == name) {
        eprintln!(
            "SKIPPED: this test needs a test display. Start an X server, for example \
             `Xvfb :98`, and set {TEST_DISPLAY}=:98 (not the display in DISPLAY)."
        );
        return None;
    }
    let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    // An X server without clients can reset itself: the first tries can fail then.
    let (connection, number) = (0..20)
        .find_map(|_| {
            std::thread::sleep(Duration::from_millis(50));
            x11rb::connect(Some(&name)).ok()
        })
        .expect("the test display answers");
    let root = connection.setup().roots[number].root;
    Some(Screen {
        name,
        connection,
        root,
        _turn: turn,
    })
}

impl Screen {
    fn desktop(&self) -> Desktop {
        Desktop {
            display: Some(self.name.clone()),
            main_window: None,
        }
    }

    fn atom(&self, name: &str) -> u32 {
        let cookie = self.connection.intern_atom(false, name.as_bytes()).unwrap();
        cookie.reply().unwrap().atom
    }

    /// Find the windows with `title`, also inside the frame of a window manager.
    fn windows(&self, title: &str) -> Vec<Window> {
        let name = self.atom("_NET_WM_NAME");
        let mut found = Vec::new();
        let mut open = vec![self.root];
        while let Some(window) = open.pop() {
            let Ok(tree) = self.connection.query_tree(window).unwrap().reply() else {
                continue;
            };
            for child in tree.children {
                let text = self
                    .connection
                    .get_property(false, child, name, AtomEnum::ANY, 0, 200)
                    .unwrap()
                    .reply();
                if text.is_ok_and(|text| text.value == title.as_bytes()) {
                    found.push(child);
                } else {
                    open.push(child);
                }
            }
        }
        found
    }

    /// Give the window of the plugin inside `parent`.
    fn content(&self, parent: Window) -> Option<Window> {
        let tree = self.connection.query_tree(parent).unwrap().reply().ok()?;
        tree.children.first().copied()
    }

    fn size(&self, window: Window) -> Option<(u32, u32)> {
        let shape = self.connection.get_geometry(window).unwrap().reply().ok()?;
        Some((u32::from(shape.width), u32::from(shape.height)))
    }

    /// Give the color of the pixel at `x`, `y` of `window`.
    fn pixel(&self, window: Window, x: i16, y: i16) -> Option<u32> {
        let image = self
            .connection
            .get_image(ImageFormat::Z_PIXMAP, window, x, y, 1, 1, u32::MAX)
            .unwrap()
            .reply()
            .ok()?;
        let bytes = image.data.first_chunk::<4>()?;
        Some(u32::from_le_bytes(*bytes) & 0x00ff_ffff)
    }

    /// Send a press (`true`) or a release of a mouse button to `window`.
    fn button(&self, window: Window, button: u8, x: i16, press: bool) {
        let event = ButtonPressEvent {
            response_type: if press { 4 } else { 5 },
            detail: button,
            sequence: 0,
            time: 0,
            root: self.root,
            event: window,
            child: 0,
            root_x: 0,
            root_y: 0,
            event_x: x,
            event_y: 10,
            state: KeyButMask::default(),
            same_screen: true,
        };
        self.connection
            .send_event(false, window, EventMask::NO_EVENT, event)
            .unwrap();
        self.connection.flush().unwrap();
    }

    fn motion(&self, window: Window, x: i16) {
        let event = MotionNotifyEvent {
            response_type: 6,
            detail: 0u8.into(),
            sequence: 0,
            time: 0,
            root: self.root,
            event: window,
            child: 0,
            root_x: 0,
            root_y: 0,
            event_x: x,
            event_y: 10,
            state: KeyButMask::BUTTON1,
            same_screen: true,
        };
        self.connection
            .send_event(false, window, EventMask::NO_EVENT, event)
            .unwrap();
        self.connection.flush().unwrap();
    }

    /// Ask `window` to close, like the close button of a window manager.
    fn close(&self, window: Window) {
        let data = [self.atom("WM_DELETE_WINDOW"), 0, 0, 0, 0];
        let event = ClientMessageEvent::new(32, window, self.atom("WM_PROTOCOLS"), data);
        self.connection
            .send_event(false, window, EventMask::NO_EVENT, event)
            .unwrap();
        self.connection.flush().unwrap();
    }
}

/// The host, the effect with the window and the screen of a test.
struct Rig<'a> {
    // The first field: the processor goes before its host, like in the program.
    effect: Box<dyn Device>,
    host: PluginHost,
    owner: Owner,
    title: &'a str,
    screen: &'a Screen,
    /// The restarts that the plugin got.
    restarts: usize,
    changes: Vec<ParamEdit>,
}

/// Give the plugin file of the test plugins next to the test program.
fn plugin_file() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let deps = exe.parent().unwrap();
    [deps, deps.parent().unwrap()]
        .map(|folder| folder.join("libsounder_test_plugins.so"))
        .into_iter()
        .find(|path| path.is_file())
        .expect("Cargo builds the test plugin file")
}

/// Make a host with the VST3 test plugins in a bundle, like an installed plugin.
fn vst3_host() -> PluginHost {
    static FOLDER: LazyLock<PathBuf> = LazyLock::new(|| {
        let folder =
            std::env::temp_dir().join(format!("sounder-vst3-windows-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let arch = std::env::consts::ARCH;
        let binary = folder.join(format!("SounderTest.vst3/Contents/{arch}-linux"));
        std::fs::create_dir_all(&binary).unwrap();
        std::os::unix::fs::symlink(plugin_file(), binary.join("SounderTest.so")).unwrap();
        folder
    });
    let folders = [FOLDER.clone()];
    let mut host = PluginHost::new(catalog::scan(&folders, &Scanner::InProcess, None, false));
    host.set_host_program(Some(HostProgram {
        program: PathBuf::from(env!("CARGO_BIN_EXE_sounder-plugin-host")),
        args: Vec::new(),
    }));
    host
}

impl<'a> Rig<'a> {
    fn new(screen: &'a Screen, title: &'a str, isolated: bool) -> Self {
        let host = if isolated {
            let plugins = catalog::scan_file(&plugin_file()).unwrap();
            let mut host = PluginHost::new(Catalog::from_plugins(plugins));
            host.set_host_program(Some(HostProgram {
                program: PathBuf::from(env!("CARGO_BIN_EXE_sounder-plugin-host")),
                args: Vec::new(),
            }));
            host
        } else {
            host()
        };
        Self::with(host, WINDOW_ID, screen, title, isolated)
    }

    /// Make a rig with the VST3 effect with a window.
    fn vst3(screen: &'a Screen, title: &'a str, isolated: bool) -> Self {
        Self::with(vst3_host(), VST3_WINDOW_CID, screen, title, isolated)
    }

    fn with(
        mut host: PluginHost,
        plugin: &str,
        screen: &'a Screen,
        title: &'a str,
        isolated: bool,
    ) -> Self {
        host.set_desktop(Some(screen.desktop()));
        let mut model = device(&mut host, 1, plugin);
        model.plugin.as_mut().unwrap().isolated = isolated;
        let effect = host.effect(&model, RATE);
        assert_eq!(host.is_isolated(OWNER), isolated);
        Self {
            host,
            effect,
            owner: OWNER,
            title,
            screen,
            restarts: 0,
            changes: Vec::new(),
        }
    }

    /// Do the work of the main thread and of the audio thread one time.
    fn step(&mut self) {
        self.host.pump_windows();
        for _ in 0..BLOCK_FRAMES {
            self.effect.process(0.0, 0.0);
        }
        let (changes, restarts) = self.host.poll();
        self.restarts += restarts.len();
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
            assert!(start.elapsed() < WAIT, "no {what}");
            self.step();
        }
    }

    /// Open the window. Give the parent window and the window of the plugin.
    fn open(&mut self) -> (Window, Window) {
        self.wait("answer of the plugin", |rig| {
            rig.host.has_window(rig.owner).then_some(())
        });
        self.host.open_window(self.owner, self.title).unwrap();
        self.wait("window", |rig| {
            let parent = *rig.screen.windows(rig.title).first()?;
            Some((parent, rig.screen.content(parent)?))
        })
    }

    fn wait_closed(&mut self) {
        self.wait("closed window", |rig| {
            let gone = rig.screen.windows(rig.title).is_empty();
            (gone && !rig.host.window_open(rig.owner)).then_some(())
        });
    }

    /// Drag the slider to 75 %. Give the edits that the host got.
    fn drag(&mut self, content: Window) -> Vec<ParamEdit> {
        self.changes.clear();
        self.screen.button(content, 1, 100, true);
        self.screen.motion(content, 150);
        self.screen.button(content, 1, 150, false);
        self.wait("end of the drag", |rig| {
            (rig.changes.last() == Some(&ParamEdit::End)).then_some(())
        });
        self.changes.clone()
    }
}

#[test]
fn a_window_opens_only_with_a_desktop() {
    let mut host = host();
    let model = device(&mut host, 1, WINDOW_ID);
    let _effect = host.effect(&model, RATE);
    assert!(host.has_window(OWNER));
    let error = host.open_window(OWNER, "Test").unwrap_err();
    assert!(error.to_string().contains("window of Sounder"), "{error}");
    assert!(!host.window_open(OWNER));
    assert!(!host.pump_windows().open);

    host.set_desktop(Some(Desktop {
        display: Some("/no/such/socket:0".into()),
        main_window: None,
    }));
    assert!(host.open_window(OWNER, "Test").is_err());
    assert!(!host.window_open(OWNER));
}

/// Plugins set their latency in the activation and report it as a change: a
/// restart for it gives a new instance that asks again, without an end.
#[test]
fn the_latency_of_the_start_does_not_restart_a_plugin() {
    let mut host = host();
    let model = device(&mut host, 1, WINDOW_ID);
    let effect = host.effect(&model, RATE);
    assert_eq!(effect.latency(), BLOCK_FRAMES as u32 + WINDOW_LATENCY);
    for _ in 0..20 {
        assert_eq!(host.poll().1, []);
    }
}

#[test]
fn a_window_opens_draws_and_closes_twenty_times() {
    let Some(screen) = screen() else { return };
    let mut rig = Rig::new(&screen, "Twenty · Test", false);
    for _ in 0..20 {
        let (parent, content) = rig.open();
        assert_eq!(screen.size(parent), Some(START_SIZE));
        assert_eq!(OPEN_WINDOWS.load(Ordering::SeqCst), 1);
        rig.wait("picture of the slider", |rig| {
            (rig.screen.pixel(content, 5, 5) == Some(SLIDER_COLOR)).then_some(())
        });
        // A second request brings the same window to the front.
        rig.host.open_window(OWNER, "Twenty · Test").unwrap();
        assert_eq!(screen.windows("Twenty · Test"), [parent]);
        screen.close(parent);
        rig.wait_closed();
        assert_eq!(OPEN_WINDOWS.load(Ordering::SeqCst), 0);
    }
    assert_eq!(rig.restarts, 0);
    assert!(!rig.host.pump_windows().open);
}

#[test]
fn a_drag_in_the_window_gives_begin_values_and_end() {
    let Some(screen) = screen() else { return };
    for isolated in [false, true] {
        let mut rig = Rig::new(&screen, "Drag · Test", isolated);
        let (_, content) = rig.open();
        let edits = rig.drag(content);
        assert_eq!(edits.first(), Some(&ParamEdit::Begin), "{edits:?}");
        assert!(edits.contains(&ParamEdit::Value(75.0)), "{edits:?}");
        assert_eq!(edits.last(), Some(&ParamEdit::End));

        // The window follows a value of Sounder.
        rig.effect.set_param(0, 10.0);
        rig.wait("new picture", |rig| {
            let black = rig.screen.pixel(content, 60, 5) == Some(0);
            (black && rig.screen.pixel(content, 5, 5) == Some(SLIDER_COLOR)).then_some(())
        });
    }
}

#[test]
fn the_sizes_of_the_window_and_the_plugin_follow_each_other() {
    let Some(screen) = screen() else { return };
    check_sizes(&screen, Rig::new(&screen, "Size · Test", false));
}

/// Check the sizes of the window and the plugin after a wish of each side.
fn check_sizes(screen: &Screen, mut rig: Rig<'_>) {
    let (parent, content) = rig.open();
    let both = |rig: &mut Rig, size: (u32, u32)| {
        rig.wait(&format!("size {size:?}"), |rig| {
            let sizes = [parent, content].map(|window| rig.screen.size(window));
            (sizes == [Some(size); 2]).then_some(())
        });
    };
    // The plugin asks for a size.
    screen.button(content, 3, 5, true);
    both(&mut rig, BIG_SIZE);
    // The user changes the size, also to one that the plugin does not take.
    for (wish, size) in [((260, 130), (260, 130)), ((50, 20), SMALL_SIZE)] {
        let wish = ConfigureWindowAux::new().width(wish.0).height(wish.1);
        screen.connection.configure_window(parent, &wish).unwrap();
        screen.connection.flush().unwrap();
        both(&mut rig, size);
    }
}

#[test]
fn a_window_closes_with_its_plugin_and_opens_again_after_a_restart() {
    let Some(screen) = screen() else { return };
    let mut rig = Rig::new(&screen, "Life · Test", false);
    rig.open();
    // The graph gets a new instance of the same plugin.
    let model = device(&mut rig.host, 1, WINDOW_ID);
    rig.host.retire(OWNER);
    assert_eq!(OPEN_WINDOWS.load(Ordering::SeqCst), 0);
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
    assert_eq!(OPEN_WINDOWS.load(Ordering::SeqCst), 0);
    assert!(screen.windows("Life · Test").is_empty());
}

#[test]
fn a_dead_window_ends_no_process() {
    let Some(screen) = screen() else { return };
    let mut rig = Rig::new(&screen, "Dead · Test", false);
    let (parent, _) = rig.open();
    screen.connection.destroy_window(parent).unwrap();
    screen.connection.flush().unwrap();
    rig.wait_closed();
    rig.open();
}

#[test]
fn a_crash_in_the_window_of_an_isolated_plugin_closes_only_the_window() {
    let Some(screen) = screen() else { return };
    let mut rig = Rig::new(&screen, "Crash · Test", true);
    let (parent, _) = rig.open();
    screen.close(parent);
    rig.wait_closed();
    let (_, content) = rig.open();
    screen.button(content, 2, 5, true);
    rig.wait_closed();
    let status = rig.host.status(OWNER);
    assert!(
        matches!(status, Some(PluginStatus::Crashed(_))),
        "{status:?}"
    );
    assert!(rig.host.open_window(OWNER, rig.title).is_err());
}

/// Give the number of open files and connections of this process.
fn open_files() -> usize {
    std::fs::read_dir("/proc/self/fd").unwrap().count()
}

#[test]
fn a_vst3_window_opens_draws_and_closes_twenty_times() {
    let Some(screen) = screen() else { return };
    let mut rig = Rig::vst3(&screen, "VST3 · Test", false);
    assert!(rig.host.has_window(OWNER));
    let files = open_files();
    for _ in 0..20 {
        let (parent, content) = rig.open();
        assert_eq!(screen.size(parent), Some(START_SIZE));
        rig.wait("picture of the slider", |rig| {
            (rig.screen.pixel(content, 5, 5) == Some(SLIDER_COLOR)).then_some(())
        });
        rig.host.open_window(OWNER, "VST3 · Test").unwrap();
        assert_eq!(screen.windows("VST3 · Test"), [parent]);
        screen.close(parent);
        rig.wait_closed();
    }
    assert_eq!(open_files(), files, "the plugin closed its connections");
    assert_eq!(rig.restarts, 0);
}

#[test]
fn a_drag_in_a_vst3_window_reaches_the_sound_and_the_project() {
    let Some(screen) = screen() else { return };
    for isolated in [false, true] {
        let mut rig = Rig::vst3(&screen, "VST3 drag · Test", isolated);
        let (_, content) = rig.open();
        let edits = rig.drag(content);
        assert_eq!(edits.first(), Some(&ParamEdit::Begin), "{edits:?}");
        assert!(edits.contains(&ParamEdit::Value(0.75)), "{edits:?}");
        assert_eq!(edits.last(), Some(&ParamEdit::End));
        // The controller is one object, the processor another: the gain is 2 × 0.75.
        rig.wait("sound with the new gain", |rig| {
            let frames = 8 * BLOCK_FRAMES;
            let out = (0..frames).map(|_| rig.effect.process(0.5, 0.5).0);
            let last = out.last().unwrap_or_default();
            ((last - 0.75).abs() < 1e-4).then_some(())
        });

        // The window follows a value of the audio thread, for example automation.
        rig.effect.set_param(0, 0.1);
        rig.wait("new picture", |rig| {
            let black = rig.screen.pixel(content, 60, 5) == Some(0);
            (black && rig.screen.pixel(content, 5, 5) == Some(SLIDER_COLOR)).then_some(())
        });
    }
}

#[test]
fn a_closed_vst3_window_releases_the_held_control() {
    let Some(screen) = screen() else { return };
    let mut rig = Rig::vst3(&screen, "VST3 hold · Test", false);
    let (_, content) = rig.open();
    screen.button(content, 1, 100, true);
    rig.wait("press", |rig| {
        rig.changes.contains(&ParamEdit::Begin).then_some(())
    });
    rig.host.close_window(OWNER);
    rig.wait("release", |rig| {
        (rig.changes.last() == Some(&ParamEdit::End)).then_some(())
    });
}

#[test]
fn the_sizes_of_a_vst3_window_and_the_plugin_follow_each_other() {
    let Some(screen) = screen() else { return };
    let rig = Rig::vst3(&screen, "VST3 size · Test", false);
    check_sizes(&screen, rig);
}

#[test]
fn a_vst3_window_closes_with_its_plugin_and_after_faults() {
    let Some(screen) = screen() else { return };
    let mut rig = Rig::vst3(&screen, "VST3 life · Test", false);
    let (parent, _) = rig.open();
    // A window that the X server destroyed ends no process.
    screen.connection.destroy_window(parent).unwrap();
    screen.connection.flush().unwrap();
    rig.wait_closed();
    rig.open();
    // The graph gets a new instance of the same plugin.
    let model = device(&mut rig.host, 1, VST3_WINDOW_CID);
    rig.host.retire(OWNER);
    rig.effect = rig.host.effect(&model, RATE);
    rig.wait("window of the new instance", |rig| {
        (rig.screen.windows(rig.title).len() == 1).then_some(())
    });
    drop(rig);
    assert!(screen.windows("VST3 life · Test").is_empty());

    let mut rig = Rig::vst3(&screen, "VST3 crash · Test", true);
    let (_, content) = rig.open();
    screen.button(content, 2, 5, true);
    rig.wait_closed();
    let status = rig.host.status(OWNER);
    assert!(
        matches!(status, Some(PluginStatus::Crashed(_))),
        "{status:?}"
    );
}

/// The component and the controller of this plugin are one object.
#[test]
fn a_vst3_instrument_in_one_object_has_a_window() {
    let Some(screen) = screen() else { return };
    let mut host = vst3_host();
    host.set_desktop(Some(screen.desktop()));
    let model = instrument(&mut host, VST3_SINE_CID);
    let effect = host.instrument(TrackId(1), &model, RATE);
    let mut rig = Rig {
        host,
        effect,
        owner: Owner::Instrument(TrackId(1)),
        title: "VST3 sine · Test",
        screen: &screen,
        restarts: 0,
        changes: Vec::new(),
    };
    let (_, content) = rig.open();
    let edits = rig.drag(content);
    assert!(edits.contains(&ParamEdit::Value(0.75)), "{edits:?}");
}

#[test]
fn a_vst3_plugin_without_a_view_has_no_window() {
    // Without a desktop no plugin makes a view, not even for a question.
    let mut host = vst3_host();
    let model = device(&mut host, 1, VST3_WINDOW_CID);
    let _effect = host.effect(&model, RATE);
    assert!(!host.has_window(OWNER));
    assert!(host.open_window(OWNER, "Test").is_err());

    // The question needs no X server: this display does not exist.
    host.set_desktop(Some(Desktop {
        display: Some("/no/such/socket:0".into()),
        main_window: None,
    }));
    assert!(host.has_window(OWNER));
    assert!(host.open_window(OWNER, "Test").is_err());
    let other = Owner::Device(DeviceId(2));
    let model = device(&mut host, 2, VST3_GAIN_CID);
    let _plain = host.effect(&model, RATE);
    assert!(!host.has_window(other));
    let error = host.open_window(other, "Test").unwrap_err();
    assert!(
        matches!(error, sounder_plugin::PluginError::NoWindow),
        "{error}"
    );
}
