//! The tests, and the program that runs them.
//!
//! - Arguments: a part of a name selects the tests with it.
//! - `SOUNDER_WINDOW_PICTURES`: a folder for pictures of the windows.
//! - `RUST_LOG=debug`: the log of the plugin host and of its plugin processes.
//!
//! Without a window session, for example in a remote shell, the tests of the windows do not
//! run and a line tells it. A test that hangs ends the program with an error.

// Clippy knows only the test functions as test code, not their helpers.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::{Command, exit};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use objc2::MainThreadMarker;
use objc2::rc::{Retained, autoreleasepool};
use objc2_app_kit::{
    NSApplication, NSBitmapImageFileType, NSBitmapImageRep, NSColorSpace, NSEvent,
    NSEventModifierFlags, NSEventType, NSView, NSWindow,
};
use objc2_core_graphics::CGSessionCopyCurrentDictionary;
use objc2_foundation::{NSDictionary, NSPoint, NSSize, NSString};
use sounder_dsp::Device;
use sounder_engine::PluginProvider;
use sounder_model::DeviceId;
use sounder_plugin::{
    BLOCK_FRAMES, Desktop, HostProgram, Owner, ParamEdit, PluginHost, PluginStatus, Scanner,
    catalog,
};
use sounder_test_dir::TestDir;
use sounder_test_plugins::slider_window::{BIG_SIZE, SMALL_SIZE, START_SIZE};
use sounder_test_plugins::window_plugin::WINDOW_ID;
use sounder_test_plugins::{
    MACOS_BINARY, VST3_WINDOW_CID, add_macos_bundle, add_vst3_bundle, library_file,
};

use crate::common::{RATE, device};

/// The longest wait for a window or a plugin process.
const WAIT: Duration = Duration::from_secs(20);

/// The longest time of one test. After it, the program ends: a test must never hang.
const TEST_TIME: Duration = Duration::from_secs(120);

const OWNER: Owner = Owner::Device(DeviceId(1));

/// The two plugin formats.
const PLUGINS: [&str; 2] = [WINDOW_ID, VST3_WINDOW_CID];

type Test = (&'static str, fn());

/// The tests that need no window.
const BUNDLE_TESTS: [Test; 3] = [
    ("bundles_load_with_the_name_of_info_plist", bundles_load),
    ("a_bundle_with_a_binary_info_plist_loads", binary_info_plist),
    (
        "a_plugin_for_another_processor_gives_a_clear_text",
        other_processor,
    ),
];

/// The tests that open windows.
const WINDOW_TESTS: [Test; 6] = [
    (
        "a_window_opens_draws_and_closes_again_and_again",
        open_and_close,
    ),
    ("a_drag_in_the_window_gives_begin_values_and_end", drag),
    (
        "the_sizes_of_the_window_and_the_plugin_follow_each_other",
        sizes,
    ),
    ("space_comes_from_the_window", space),
    ("a_window_closes_with_its_plugin", life),
    (
        "a_plugin_process_opens_its_window_again_and_again",
        plugin_process,
    ),
];

/// Run the tests that the arguments select. Ends the program with an error if one fails.
pub fn run() {
    if std::env::var_os("RUST_LOG").is_some() {
        tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
            .with_writer(std::io::stderr)
            .init();
    }
    let filters: Vec<String> = std::env::args()
        .skip(1)
        .filter(|argument| !argument.starts_with('-'))
        .collect();
    let session = CGSessionCopyCurrentDictionary().is_some();
    let mut results = (0, 0);
    for (name, test) in BUNDLE_TESTS {
        run_one(name, test, &filters, &mut results);
    }
    if session {
        for (name, test) in WINDOW_TESTS {
            run_one(name, test, &filters, &mut results);
        }
    } else {
        println!("SKIPPED: the tests of the plugin windows need a window session.");
    }
    println!(
        "macOS plugin tests: {} passed, {} failed",
        results.0, results.1
    );
    if results.1 > 0 {
        exit(1);
    }
}

fn run_one(name: &'static str, test: fn(), filters: &[String], results: &mut (u32, u32)) {
    if !filters.is_empty() && !filters.iter().any(|filter| name.contains(filter)) {
        return;
    }
    watch(Some(name));
    println!("test {name} ...");
    let passed = catch_unwind(AssertUnwindSafe(|| autoreleasepool(|_| test()))).is_ok();
    watch(None);
    println!("test {name} ... {}", if passed { "ok" } else { "FAILED" });
    if passed {
        results.0 += 1;
    } else {
        results.1 += 1;
    }
}

/// Note the test that runs now. A thread ends the program if it takes too long.
fn watch(name: Option<&'static str>) {
    static RUNS: Mutex<Option<(&str, Instant)>> = Mutex::new(None);
    static START: std::sync::Once = std::sync::Once::new();
    *RUNS.lock().unwrap() = name.map(|name| (name, Instant::now()));
    START.call_once(|| {
        std::thread::spawn(|| {
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let runs = *RUNS.lock().unwrap();
                if let Some((name, start)) = runs
                    && start.elapsed() > TEST_TIME
                {
                    println!("test {name} ... FAILED: it hangs");
                    exit(1);
                }
            }
        });
    });
}

// --- Bundles ---

/// Give the plugins and the errors of a scan of `folder`: in this process and in its own
/// process, with the same result.
fn scan(folder: &Path) -> catalog::Catalog {
    let folders = [folder.to_owned()];
    let here = catalog::scan(&folders, &Scanner::InProcess, None, false);
    let isolated = Scanner::Isolated {
        program: PathBuf::from(env!("CARGO_BIN_EXE_sounder-plugin-host")),
        timeout: WAIT,
    };
    let there = catalog::scan(&folders, &isolated, None, false);
    assert_eq!(here, there, "the scan process gives the same result");
    here
}

fn bundles_load() {
    let folder = TestDir::new("cocoa-bundles");
    add_macos_bundle(&library_file(), &folder.join("Clap.clap")).unwrap();
    add_macos_bundle(&library_file(), &folder.join("Vst3.vst3")).unwrap();
    let catalog = scan(&folder);
    assert_eq!(catalog.errors(), []);
    for plugin in PLUGINS {
        assert!(catalog.find(plugin).is_some(), "{plugin}");
    }

    fs::remove_file(folder.join("Vst3.vst3/Contents/MacOS").join(MACOS_BINARY)).unwrap();
    let error = scan(&folder).errors()[0].message.clone();
    assert!(error.contains("no binary"), "{error}");
}

fn binary_info_plist() {
    let folder = TestDir::new("cocoa-plist");
    for name in ["Clap.clap", "Vst3.vst3"] {
        let bundle = folder.join(name);
        add_macos_bundle(&library_file(), &bundle).unwrap();
        let plist = bundle.join("Contents/Info.plist");
        let made = Command::new("plutil")
            .args(["-convert", "binary1"])
            .arg(&plist)
            .status();
        assert!(made.unwrap().success());
        assert!(fs::read(&plist).unwrap().starts_with(b"bplist"));
    }
    let catalog = scan(&folder);
    assert_eq!(catalog.errors(), []);
    assert!(PLUGINS.iter().all(|plugin| catalog.find(plugin).is_some()));
}

fn other_processor() {
    let folder = TestDir::new("cocoa-processor");
    // A Mach-O header with the other processor: the check must come before the load.
    let (cpu, name) = if cfg!(target_arch = "aarch64") {
        (0x0100_0007_u32, "only code for Intel")
    } else {
        (0x0100_000c, "only code for Apple silicon")
    };
    let header: Vec<u8> = [0xfeed_facf, cpu, 3, 8, 0, 0, 0, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    for bundle in ["Clap.clap", "Vst3.vst3"] {
        let bundle = folder.join(bundle);
        add_macos_bundle(&library_file(), &bundle).unwrap();
        fs::write(bundle.join("Contents/MacOS").join(MACOS_BINARY), &header).unwrap();
    }
    fs::write(folder.join("File.clap"), &header).unwrap();
    let catalog = scan(&folder);
    assert_eq!(catalog.errors().len(), 3);
    for error in catalog.errors() {
        assert!(error.message.contains(name), "{}", error.message);
    }
}

// --- Windows ---

/// The host and the effect with the window of a test.
struct Rig {
    // The first field: the processor goes before its host, like in the program.
    effect: Box<dyn Device>,
    host: PluginHost,
    title: &'static str,
    changes: Vec<ParamEdit>,
    space: bool,
    _folder: TestDir,
}

impl Rig {
    fn new(title: &'static str, plugin: &str, isolated: bool) -> Self {
        let folder = TestDir::new("cocoa-window");
        let library = library_file();
        add_macos_bundle(&library, &folder.join("SounderTest.clap")).unwrap();
        add_vst3_bundle(&library, &folder).unwrap();
        let folders = [folder.to_path_buf()];
        let catalog = catalog::scan(&folders, &Scanner::InProcess, None, false);
        assert_eq!(catalog.errors(), []);
        let mut host = PluginHost::new(catalog);
        host.set_host_program(Some(HostProgram {
            program: PathBuf::from(env!("CARGO_BIN_EXE_sounder-plugin-host")),
            args: Vec::new(),
        }));
        host.set_desktop(Some(Desktop::default()));
        let mut model = device(&mut host, 1, plugin);
        model.plugin.as_mut().unwrap().isolated = isolated;
        let effect = host.effect(&model, RATE);
        assert_eq!(host.is_isolated(OWNER), isolated);
        Self {
            effect,
            host,
            title,
            changes: Vec::new(),
            space: false,
            _folder: folder,
        }
    }

    /// Do the work of the main thread and of the audio thread one time.
    fn step(&mut self) {
        sounder_plugin::pump_messages();
        self.space |= self.host.pump_windows().space;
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
            if let Some(value) = autoreleasepool(|_| done(self)) {
                return value;
            }
            let status = self.host.status(OWNER);
            assert!(start.elapsed() < WAIT, "no {what}: {status:?}");
            autoreleasepool(|_| self.step());
        }
    }

    /// Ask for the window as soon as the plugin tells that it has one.
    fn ask_for_window(&mut self) {
        self.wait("answer of the plugin", |rig| {
            rig.host.has_window(OWNER).then_some(())
        });
        self.host.open_window(OWNER, self.title).unwrap();
    }

    /// Open the window in this process. Give the window and the view of the plugin.
    fn open(&mut self) -> (Retained<NSWindow>, Retained<NSView>) {
        self.ask_for_window();
        self.wait("window", |rig| {
            let window = windows(rig.title).into_iter().next()?;
            let view = window.contentView()?.subviews().iter().next()?;
            Some((window, view))
        })
    }

    fn wait_closed(&mut self) {
        self.wait("closed window", |rig| {
            let gone = windows(rig.title).is_empty();
            (gone && !rig.host.window_open(OWNER)).then_some(())
        });
    }

    fn assert_runs(&self) {
        let status = self.host.status(OWNER);
        assert!(matches!(status, Some(PluginStatus::Running)), "{status:?}");
    }
}

/// Give the visible windows of this process with `title`.
fn windows(title: &str) -> Vec<Retained<NSWindow>> {
    let app = NSApplication::sharedApplication(MainThreadMarker::new().unwrap());
    let windows = app.windows();
    windows
        .iter()
        .filter(|window| window.isVisible() && window.title().to_string() == title)
        .collect()
}

fn size(view: &NSView) -> (u32, u32) {
    let size = view.frame().size;
    (size.width as u32, size.height as u32)
}

/// Draw `view` into a picture.
fn picture(view: &NSView) -> Retained<NSBitmapImageRep> {
    let picture = view
        .bitmapImageRepForCachingDisplayInRect(view.bounds())
        .unwrap();
    view.cacheDisplayInRect_toBitmapImageRep(view.bounds(), &picture);
    picture
}

/// Tell if the slider covers the place `x` at the top of `view`.
fn has_slider_at(view: &NSView, x: u32) -> bool {
    let picture = picture(view);
    // The picture has the pixels of the screen.
    let scale = picture.pixelsWide() as f64 / view.bounds().size.width;
    let at = |place: f64| (place * scale) as isize;
    let color = picture
        .colorAtX_y(at(f64::from(x)), at(5.0))
        .and_then(|color| color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()));
    // The color profile of the screen changes the values a little.
    color.is_some_and(|color| color.redComponent() > 0.6 && color.blueComponent() < 0.4)
}

/// Save a picture of `view` for the person who reads the results.
fn save_picture(view: &NSView, name: &str) {
    let Some(folder) = std::env::var_os("SOUNDER_WINDOW_PICTURES").map(PathBuf::from) else {
        return;
    };
    // SAFETY: a dictionary without values fits each picture type.
    let data = unsafe {
        picture(view)
            .representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    };
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(name), data.unwrap().to_vec()).unwrap();
}

/// Save a picture of the full screen. The windows of a plugin process show only there. The
/// system can refuse it: the test goes on.
fn save_screen(name: &str) {
    let Some(folder) = std::env::var_os("SOUNDER_WINDOW_PICTURES").map(PathBuf::from) else {
        return;
    };
    fs::create_dir_all(&folder).unwrap();
    let made = Command::new("screencapture")
        .arg("-x")
        .arg(folder.join(name))
        .spawn();
    let Ok(mut child) = made else {
        println!("no picture of the screen: {made:?}");
        return;
    };
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(10) {
            println!("no picture of the screen: `screencapture` does not end");
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Give a mouse event to `window` at `x`, 10 points under the top of the content.
fn mouse(window: &NSWindow, kind: NSEventType, x: u32) {
    let height = window.contentView().unwrap().frame().size.height;
    let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        kind,
        NSPoint::new(f64::from(x), height - 10.0),
        NSEventModifierFlags::empty(),
        0.0,
        window.windowNumber(),
        None,
        0,
        1,
        1.0,
    );
    window.sendEvent(&event.unwrap());
}

fn open_and_close() {
    for plugin in PLUGINS {
        let mut rig = Rig::new("Bus 1 · Gerät", plugin, false);
        for _ in 0..3 {
            let (window, view) = rig.open();
            assert_eq!(size(&view), START_SIZE, "{plugin}");
            assert_eq!(size(&window.contentView().unwrap()), START_SIZE);
            // The timer of the plugin runs: it draws the start value.
            rig.wait("picture of the slider", |_| {
                has_slider_at(&view, 5).then_some(())
            });
            save_picture(
                &view,
                if plugin == WINDOW_ID {
                    "clap.png"
                } else {
                    "vst3.png"
                },
            );
            // A second request brings the same window to the front.
            rig.host.open_window(OWNER, rig.title).unwrap();
            assert_eq!(windows(rig.title).len(), 1);
            window.performClose(None);
            rig.wait_closed();
        }
        rig.assert_runs();
    }
}

fn drag() {
    for plugin in PLUGINS {
        let mut rig = Rig::new("Drag · Test", plugin, false);
        let (window, view) = rig.open();
        let width = START_SIZE.0;
        mouse(&window, NSEventType::LeftMouseDown, width / 2);
        mouse(&window, NSEventType::LeftMouseDragged, width / 4 * 3);
        mouse(&window, NSEventType::LeftMouseUp, width / 4 * 3);
        rig.wait("end of the drag", |rig| {
            (rig.changes.last() == Some(&ParamEdit::End)).then_some(())
        });
        assert_eq!(rig.changes.first(), Some(&ParamEdit::Begin), "{plugin}");
        let value = |change: &ParamEdit| matches!(change, ParamEdit::Value(_));
        assert!(rig.changes.iter().any(value), "{:?}", rig.changes);
        rig.wait("larger slider", |_| {
            has_slider_at(&view, width / 2).then_some(())
        });

        // The window follows a value of Sounder.
        rig.effect.set_param(0, 0.0);
        rig.wait("new picture", |_| {
            (!has_slider_at(&view, width / 2)).then_some(())
        });
    }
}

fn sizes() {
    for plugin in PLUGINS {
        let mut rig = Rig::new("Size · Test", plugin, false);
        let (window, view) = rig.open();
        let content = window.contentView().unwrap();
        let both = |rig: &mut Rig, wish: (u32, u32)| {
            rig.wait(&format!("size {wish:?} {plugin}"), |_| {
                ([&*content, &*view].map(size) == [wish; 2]).then_some(())
            });
        };
        let top = |window: &NSWindow| window.frame().origin.y + window.frame().size.height;
        let start = top(&window);
        // The plugin asks for a size.
        mouse(&window, NSEventType::RightMouseDown, 5);
        both(&mut rig, BIG_SIZE);
        assert_eq!(top(&window), start, "the title bar stays at its place");
        // The user changes the size, also to one that the plugin does not take.
        for (wish, taken) in [((260, 130), (260, 130)), ((260, 20), (260, SMALL_SIZE.1))] {
            window.setContentSize(NSSize::new(f64::from(wish.0), f64::from(wish.1)));
            both(&mut rig, taken);
        }
    }
}

fn space() {
    for plugin in PLUGINS {
        let mut rig = Rig::new("Space · Test", plugin, false);
        let (window, _) = rig.open();
        let text = NSString::from_str(" ");
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown,
            NSPoint::ZERO,
            NSEventModifierFlags::empty(),
            0.0,
            window.windowNumber(),
            None,
            &text,
            &text,
            false,
            49,
        );
        window.sendEvent(&event.unwrap());
        rig.wait("Space", |rig| rig.space.then_some(()));
    }
}

fn life() {
    for plugin in PLUGINS {
        let mut rig = Rig::new("Life · Test", plugin, false);
        let (window, _) = rig.open();
        let place = window.frame().origin;
        // The project has no such plugin any more.
        rig.host.close_unused_windows(&[]);
        rig.wait_closed();
        // The window opens at the same place. Then the host ends with an open window.
        let (window, _) = rig.open();
        assert_eq!(window.frame().origin, place);
        drop(rig);
        assert!(windows("Life · Test").is_empty());
    }
}

fn plugin_process() {
    for plugin in PLUGINS {
        let mut rig = Rig::new("Process · Test", plugin, true);
        for turn in 0..2 {
            rig.ask_for_window();
            rig.wait("window of the plugin process", |rig| {
                rig.host.window_open(OWNER).then_some(())
            });
            // The plugin gets some time to draw.
            let start = Instant::now();
            rig.wait("time to draw", |_| {
                (start.elapsed() > Duration::from_secs(1)).then_some(())
            });
            rig.assert_runs();
            if turn == 0 {
                save_screen(if plugin == WINDOW_ID {
                    "screen-clap-process.png"
                } else {
                    "screen-vst3-process.png"
                });
            }
            rig.host.close_window(OWNER);
            rig.wait_closed();
        }
        rig.assert_runs();
    }
}
