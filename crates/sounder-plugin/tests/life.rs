//! Tests of the life of a plugin: which calls it gets, in which order and on which thread, from
//! the load of its library to the unload, in the program and in a plugin process.
//!
//! The test plugins write each call into the file that the variable [`CALLS_FILE`] names. Thus
//! each test runs its work in a process of its own that has this variable (see [`calls`]).
//! The work writes its own steps into the same file, so the calls stand between them.
#![allow(clippy::unwrap_used)]

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use sounder_dsp::Device;
use sounder_engine::{
    ChannelTarget, Command as EngineCommand, Engine, EngineHandle, EngineSettings, PluginProvider,
    compile_with,
};
use sounder_model::{DeviceId, DeviceKind, DeviceModel, Project};
use sounder_plugin::{
    BLOCK_FRAMES, Catalog, HostProgram, Owner, PluginHost, PluginStatus, Scanner, catalog,
};
use sounder_test_dir::TestDir;
use sounder_test_plugins::{CALLS_FILE, GAIN_ID, VST3_GAIN_CID, add_vst3_bundle, library_file};

const RATE: u32 = 48_000;
const OWNER: Owner = Owner::Device(DeviceId(1));

/// The longest wait for a window or the end of a plugin process.
const WAIT: Duration = Duration::from_secs(10);

/// One call from the log.
struct Call {
    /// The process: the one of the work, or a plugin process.
    process: u32,
    /// The thread and the call, for example `audio start`.
    text: String,
}

/// Run `work` of the test `test` in a process of its own. Give the ID of this process and the
/// log. In this process itself give `None` (see [`run`]).
fn calls(test: &str, work: fn()) -> Option<(u32, Vec<Call>)> {
    run(test, work).map(|(process, folder)| (process, read(&log_of(&folder))))
}

/// Give the log in the folder of a test.
fn log_of(folder: &Path) -> PathBuf {
    folder.join("calls.txt")
}

/// Run `work` of the test `test` in a process of its own, which is the same test with the
/// variable [`CALLS_FILE`]. Give its ID after its end, and the folder of the log. In this
/// process itself give `None`: the work can stop the process, so a [`TestDir`] made before
/// the work would stay.
fn run(test: &str, work: fn()) -> Option<(u32, TestDir)> {
    if std::env::var_os(CALLS_FILE).is_some() {
        work();
        return None;
    }
    let folder = TestDir::new("life");
    let mut process = Command::new(std::env::current_exe().unwrap())
        .args([test, "--exact", "--nocapture"])
        .env(CALLS_FILE, log_of(&folder))
        .spawn()
        .unwrap();
    assert!(process.wait().unwrap().success(), "the work of {test}");
    Some((process.id(), folder))
}

fn read(log: &Path) -> Vec<Call> {
    let text = fs::read_to_string(log).unwrap();
    text.lines()
        .map(|line| {
            let (process, text) = line.split_once(' ').unwrap();
            Call {
                process: process.parse().unwrap(),
                text: text.to_owned(),
            }
        })
        .collect()
}

/// Write the step `name` of the work into the log.
fn step(name: &str) {
    let path = std::env::var_os(CALLS_FILE).unwrap();
    let mut log = File::options().append(true).open(path).unwrap();
    log.write_all(format!("{} -- {name}\n", std::process::id()).as_bytes())
        .unwrap();
}

/// Make a host with the CLAP and the VST3 test plugins of `folder`.
fn host(folder: &Path) -> PluginHost {
    let mut plugins = catalog::scan_file(&library_file()).unwrap();
    add_vst3_bundle(&library_file(), folder).unwrap();
    let vst3 = catalog::scan(&[folder.to_path_buf()], &Scanner::InProcess, None, false);
    plugins.extend(vst3.plugins().iter().cloned());
    let mut host = PluginHost::new(Catalog::from_plugins(plugins));
    host.set_host_program(Some(HostProgram {
        program: PathBuf::from(env!("CARGO_BIN_EXE_sounder-plugin-host")),
        args: Vec::new(),
    }));
    host.set_audio_block(BLOCK_FRAMES as u32);
    host
}

fn device(host: &mut PluginHost, plugin: &str, isolated: bool) -> DeviceModel {
    let (mut plugin, params) = host.describe(plugin).unwrap();
    plugin.isolated = isolated;
    DeviceModel {
        old_ranges: false,
        modulation: Vec::new(),
        modulator: None,
        sidechain: None,
        id: DeviceId(1),
        kind: DeviceKind::Plugin,
        params,
        bypass: false,
        plugin: Some(plugin),
        rack: None,
        impulse: None,
        patch: None,
    }
}

/// Play the plugin for a moment on an audio thread, and drop it there like a removed graph.
fn play(mut effect: Box<dyn Device>) {
    let audio = std::thread::spawn(move || {
        for _ in 0..4 {
            for _ in 0..BLOCK_FRAMES {
                effect.process(0.1, 0.1);
            }
            // A plugin process needs a moment for the block.
            std::thread::sleep(Duration::from_millis(5));
        }
        step("drop the processor");
        drop(effect);
    });
    audio.join().unwrap();
}

/// The full life of the plugin: start with a state, play, save, and the end.
fn live(plugin: &str, isolated: bool) {
    let folder = TestDir::new("life-plugins");
    let mut host = host(&folder);
    let model = device(&mut host, plugin, isolated);
    step("start");
    let effect = host.effect(&model, RATE);
    assert_eq!(host.status(OWNER), Some(PluginStatus::Running));
    play(effect);
    step("save");
    host.live_state(OWNER).unwrap();
    step("retire");
    host.retire(OWNER);
    step("collect");
    host.collect(&[]);
    step("drop the host");
    drop(host);
    step("end");
}

/// Give the calls after the step `-- start`: all of them, or only those of the plugin process
/// if `isolated`. The steps of the work are not in the list of a plugin process.
fn after_start(log: &[Call], work: u32, isolated: bool) -> Vec<&str> {
    log.iter()
        .skip_while(|call| call.text != "-- start")
        .skip(1)
        .filter(|call| (call.process != work) == isolated)
        .map(|call| call.text.as_str())
        .collect()
}

/// Give the place of the call `text` in the log.
fn place(log: &[Call], text: &str) -> usize {
    let found = log.iter().rposition(|call| call.text == text);
    found.unwrap_or_else(|| panic!("no call {text}"))
}

/// Without the calls of the library: Windows has no exit call for a VST3 module.
fn without_library(calls: Vec<&str>) -> Vec<&str> {
    let library = |call: &&str| !call.ends_with(" library");
    calls.into_iter().filter(library).collect()
}

#[test]
fn a_clap_plugin_in_the_program() {
    let test = "a_clap_plugin_in_the_program";
    let Some((work, log)) = calls(test, || live(GAIN_ID, false)) else {
        return;
    };
    assert_eq!(
        after_start(&log, work, false),
        [
            "main create",
            "main load state",
            "main activate",
            "audio start",
            "-- drop the processor",
            "audio stop",
            "-- save",
            "main save state",
            "-- retire",
            "-- collect",
            "main deactivate",
            "main destroy",
            "-- drop the host",
            "main unload library",
            "-- end",
        ]
    );
}

#[test]
fn a_vst3_plugin_in_the_program() {
    let test = "a_vst3_plugin_in_the_program";
    let Some((work, log)) = calls(test, || live(VST3_GAIN_CID, false)) else {
        return;
    };
    let calls = after_start(&log, work, false);
    if cfg!(unix) {
        let end = ["-- drop the host", "main unload library", "-- end"];
        assert_eq!(calls[calls.len() - 3..], end);
    }
    assert_eq!(
        without_library(calls),
        [
            "main create",
            "main create controller",
            // The controller starts with the state of the component.
            "main save state",
            "main load state",
            "main activate",
            "audio start",
            "-- drop the processor",
            "audio stop",
            "-- save",
            "main save state",
            "-- retire",
            "-- collect",
            "main deactivate",
            "main destroy controller",
            "main destroy",
            "-- drop the host",
            "-- end",
        ]
    );
}

#[test]
fn a_clap_plugin_in_a_process() {
    let test = "a_clap_plugin_in_a_process";
    let Some((work, log)) = calls(test, || live(GAIN_ID, true)) else {
        return;
    };
    assert_eq!(
        after_start(&log, work, true),
        [
            "main load library",
            "main create",
            "main load state",
            "main activate",
            "audio start",
            "main save state",
            "audio stop",
            "main deactivate",
            "main destroy",
            "main unload library",
        ]
    );
    // `collect` waits for the end of the process.
    assert!(place(&log, "-- collect") < place(&log, "audio stop"));
    assert!(place(&log, "main destroy") < place(&log, "-- drop the host"));
}

#[test]
fn a_vst3_plugin_in_a_process() {
    let test = "a_vst3_plugin_in_a_process";
    let Some((work, log)) = calls(test, || live(VST3_GAIN_CID, true)) else {
        return;
    };
    assert_eq!(
        without_library(after_start(&log, work, true)),
        [
            "main create",
            "main create controller",
            "main save state",
            "main load state",
            "main activate",
            "audio start",
            "main save state",
            "audio stop",
            "main deactivate",
            "main destroy controller",
            "main destroy",
        ]
    );
    assert!(place(&log, "-- collect") < place(&log, "audio stop"));
    assert!(place(&log, "main destroy") < place(&log, "-- drop the host"));
}

/// Give an engine that plays a project with the CLAP test plugin on the master.
fn engine(host: &mut PluginHost) -> (Engine, EngineHandle) {
    let model = device(host, GAIN_ID, false);
    let mut project = Project::new();
    (project.add_plugin_device(ChannelTarget::Master, model.plugin.unwrap(), model.params))
        .unwrap();
    let (mut engine, handle) = Engine::new(RATE as f32, &EngineSettings::default());
    engine.set_graph(compile_with(&project, RATE, host));
    (engine, handle)
}

/// Run one block of the engine on an audio thread.
fn play_block(engine: &mut Engine) {
    std::thread::scope(|scope| {
        scope.spawn(|| engine.process(&mut [0.0; 512], 2));
    });
}

/// The device goes away while the engine plays: the old graph comes back and ends here.
#[test]
fn a_clap_plugin_that_leaves_the_graph() {
    let work = || {
        let mut host = host(&TestDir::new("life-plugins"));
        step("start");
        let (mut engine, mut handle) = engine(&mut host);
        play_block(&mut engine);
        let graph = compile_with(&Project::new(), RATE, &mut host);
        assert!(handle.send(EngineCommand::SwapGraph(graph)).is_ok());
        play_block(&mut engine);
        step("the graph is back");
        while handle.pop_returned().is_some() {}
        host.collect(&[]);
        step("end");
    };
    let Some((work, log)) = calls("a_clap_plugin_that_leaves_the_graph", work) else {
        return;
    };
    let calls = after_start(&log, work, false);
    let end = calls
        .iter()
        .position(|call| *call == "audio start")
        .unwrap();
    assert_eq!(
        calls[end..end + 6],
        [
            "audio start",
            "audio stop",
            "-- the graph is back",
            "main deactivate",
            "main destroy",
            "-- end",
        ]
    );
}

/// The output stream ends and the main thread frees the engine: no audio thread runs any more.
#[test]
fn a_clap_plugin_whose_engine_ends() {
    let work = || {
        let mut host = host(&TestDir::new("life-plugins"));
        step("start");
        let (mut engine, handle) = engine(&mut host);
        play_block(&mut engine);
        step("drop the engine");
        drop(engine);
        drop(handle);
        host.collect(&[]);
        step("end");
    };
    let Some((work, log)) = calls("a_clap_plugin_whose_engine_ends", work) else {
        return;
    };
    let calls = after_start(&log, work, false);
    let end = calls
        .iter()
        .position(|call| *call == "audio start")
        .unwrap();
    assert_eq!(
        calls[end..end + 6],
        [
            "audio start",
            "-- drop the engine",
            "audio stop",
            "main deactivate",
            "main destroy",
            "-- end",
        ]
    );
}

/// Start the plugin in a plugin process, then end this process without any cleanup.
fn leave(plugin: &str, fault: Option<f32>) {
    // In the folder of the log: this process ends here and removes no folder.
    let log = PathBuf::from(std::env::var_os(CALLS_FILE).unwrap());
    let folder = log.with_file_name("plugins");
    fs::create_dir(&folder).unwrap();
    let mut host = host(&folder);
    let model = device(&mut host, plugin, true);
    let mut effect = host.effect(&model, RATE);
    if let Some(fault) = fault {
        effect.set_param(0, fault);
    }
    for _ in 0..4 * BLOCK_FRAMES {
        effect.process(0.1, 0.1);
    }
    std::thread::sleep(Duration::from_millis(100));
    std::process::exit(0);
}

/// Give the plugin process in the log of [`leave`].
fn plugin_process(work: u32, log: &[Call]) -> u32 {
    let other = log.iter().find(|call| call.process != work);
    other.expect("the plugin process has calls").process
}

#[test]
fn a_plugin_process_ends_after_sounder() {
    let Some((work, folder)) = run("a_plugin_process_ends_after_sounder", || {
        leave(GAIN_ID, None);
    }) else {
        return;
    };
    let log = log_of(&folder);
    let start = Instant::now();
    loop {
        let calls = read(&log);
        let child = plugin_process(work, &calls);
        if calls
            .last()
            .is_some_and(|c| c.text == "main unload library")
        {
            let end: Vec<&str> = (calls.iter().filter(|call| call.process == child))
                .map(|call| call.text.as_str())
                .collect();
            let wish = ["audio stop", "main deactivate", "main destroy"];
            assert_eq!(end[end.len() - 4..end.len() - 1], wish);
            return;
        }
        assert!(start.elapsed() < WAIT, "the plugin process runs on");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The audio thread of the plugin never comes back: the process stops itself after 3 s.
#[cfg(target_os = "linux")]
#[test]
fn a_plugin_process_that_hangs_ends_after_sounder() {
    let test = "a_plugin_process_that_hangs_ends_after_sounder";
    let Some((work, folder)) = run(test, || leave(sounder_test_plugins::FAULT_ID, Some(2.0)))
    else {
        return;
    };
    let log = log_of(&folder);
    let child = plugin_process(work, &read(&log));
    // The state of the process is the letter after the name in brackets. `Z` has ended.
    let runs = || {
        let stat = fs::read_to_string(format!("/proc/{child}/stat"));
        stat.is_ok_and(|stat| !stat.contains(") Z "))
    };
    assert!(runs(), "the plugin hangs");
    let start = Instant::now();
    while runs() {
        assert!(start.elapsed() < WAIT, "the plugin process runs on");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(read(&log).iter().all(|call| call.text != "main deactivate"));
}

/// The windows need a test display: see `windows.rs`.
#[cfg(target_os = "linux")]
mod windows {
    use sounder_plugin::Desktop;
    use sounder_test_plugins::VST3_WINDOW_CID;
    use sounder_test_plugins::slider_window::TEST_DISPLAY;
    use sounder_test_plugins::window_plugin::WINDOW_ID;

    use super::*;

    /// Open the window of the plugin, then end with the open window: the device goes, or the
    /// host goes (`host_ends`).
    fn live_with_window(plugin: &str, isolated: bool, host_ends: bool) {
        let folder = TestDir::new("life-windows");
        let mut host = host(&folder);
        let model = device(&mut host, plugin, isolated);
        host.set_desktop(Some(Desktop {
            display: std::env::var(TEST_DISPLAY).ok(),
            main_window: None,
        }));
        let effect = host.effect(&model, RATE);
        let start = Instant::now();
        while !host.has_window(OWNER) {
            assert!(start.elapsed() < WAIT, "the plugin has a window");
            host.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        host.open_window(OWNER, "Life · Test").unwrap();
        let log = PathBuf::from(std::env::var_os(CALLS_FILE).unwrap());
        while read(&log)
            .iter()
            .all(|call| call.text != "main open window")
        {
            assert!(start.elapsed() < WAIT, "the window opens");
            host.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        play(effect);
        step("end");
        if !host_ends {
            host.retire(OWNER);
            step("collect");
            host.collect(&[]);
        }
        drop(host);
    }

    /// The window goes before the plugin, and the plugin before its library.
    fn check(test: &str, work: fn()) {
        if std::env::var_os(TEST_DISPLAY).is_none() {
            eprintln!("SKIPPED: this test needs a test display (see windows.rs).");
            return;
        }
        let Some((_, log)) = calls(&format!("windows::{test}"), work) else {
            return;
        };
        let order = [
            "main open window",
            "-- end",
            "main close window",
            "main deactivate",
            "main destroy",
            "main unload library",
        ];
        let places: Vec<usize> = order.iter().map(|call| place(&log, call)).collect();
        assert!(places.is_sorted(), "{places:?}");
        let closed = log.iter().filter(|call| call.text == "main close window");
        assert_eq!(closed.count(), 1);
    }

    #[test]
    fn a_window_ends_before_its_clap_plugin() {
        check("a_window_ends_before_its_clap_plugin", || {
            live_with_window(WINDOW_ID, false, false);
        });
    }

    #[test]
    fn a_window_ends_before_its_vst3_plugin() {
        check("a_window_ends_before_its_vst3_plugin", || {
            live_with_window(VST3_WINDOW_CID, false, false);
        });
    }

    #[test]
    fn a_window_ends_before_its_clap_plugin_with_the_host() {
        check("a_window_ends_before_its_clap_plugin_with_the_host", || {
            live_with_window(WINDOW_ID, false, true);
        });
    }

    #[test]
    fn a_window_ends_before_its_vst3_plugin_with_the_host() {
        check("a_window_ends_before_its_vst3_plugin_with_the_host", || {
            live_with_window(VST3_WINDOW_CID, false, true);
        });
    }

    #[test]
    fn a_window_ends_before_its_plugin_in_a_process() {
        check("a_window_ends_before_its_plugin_in_a_process", || {
            live_with_window(WINDOW_ID, true, false);
        });
    }

    #[test]
    fn a_window_ends_before_its_vst3_plugin_in_a_process() {
        check("a_window_ends_before_its_vst3_plugin_in_a_process", || {
            live_with_window(VST3_WINDOW_CID, true, false);
        });
    }
}
