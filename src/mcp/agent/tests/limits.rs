//! The limits of the numbers and the paths, and the rights of the person.

use super::*;
use crate::console::{Access, BrowserFolders};
use crate::mcp::ears::request::check_render_length;
use crate::mcp::paths::agent_dir;
use crate::mcp::tools;
use crate::mcp::tools::Transport;
use crate::project_io::{ExportContent, ExportRange};
use std::collections::BTreeSet;

#[test]
fn console_paths_are_the_checked_paths() {
    // A relative path resolves against the project folder (here the
    // agent folder), not the working folder of the process.
    let c = crate::controller::offline_controller();
    let agent = Agent::new(Roots::default());
    let command = agent.console_command(&c, "exportmidi 1 notes").unwrap();
    let mut command = command.expect("a command");
    let Access::Paths(paths) = command.access() else {
        panic!("not a command with a path: {command:?}");
    };
    assert_eq!(paths, [&agent_dir().join("notes")]);
}

/// A console line for each command with a file or a folder. `PATH` is the place of the path.
const PATH_LINES: [&str; 29] = [
    "load PATH",
    "addclip 1 1 PATH",
    "loadslot 1 1 PATH",
    "sample 1 PATH",
    "chainsample 1 1 PATH",
    "kit 1 PATH",
    "savekit 1 PATH",
    "exportmidi 1:1 PATH",
    "exportsong PATH",
    "importsyx 1 PATH",
    "exportsyx 1 PATH",
    "vstpreset 1 load PATH",
    "vstpreset 1 save PATH",
    "open PATH",
    "save PATH",
    "collect PATH",
    "pack PATH",
    "packanyway PATH",
    "unpack PATH",
    "relink 1 PATH",
    "export PATH",
    "export stems 16 PATH",
    "patch 1 load PATH",
    "patch d1 load PATH",
    "patch 1 save PATH",
    "patch 1 sample 1 PATH",
    "wavetable 1 1 import PATH",
    "wavetable 1 1 import PATH frames=2048",
    "ref PATH",
];

/// Each console command with a file or a folder: the path goes through the check.
#[test]
fn console_paths_outside_the_folders_are_refused() {
    let c = crate::controller::offline_controller();
    let agent = Agent::new(Roots::default());
    for line in PATH_LINES {
        for (path, words) in [
            ("/outside/a.file", "does not let agents use"),
            ("../a.file", "has `..`"),
            ("a/../../a.file", "has `..`"),
        ] {
            let line = line.replace("PATH", path);
            let answer = agent.console_command(&c, &line);
            let error = answer.expect_err(&line);
            assert!(error.contains(words), "{line}: {error}");
        }
    }
    // A factory patch is no file.
    let factory = agent.console_command(&c, "patch 1 load factory:Dub delay");
    assert!(factory.is_ok(), "{factory:?}");
}

/// A relative path is in the folder of the project, also with `~`. A link does not lead out.
#[test]
fn console_paths_stay_in_the_project_folder() {
    let dir = sounder_test_dir::TestDir::new("console-paths");
    let mut c = crate::controller::offline_controller();
    c.stop_autosave();
    c.save_project(Some(dir.join("song.sounder"))).unwrap();
    let agent = Agent::new(Roots::default());
    for line in PATH_LINES {
        for path in ["a.file", "~/a.file"] {
            let line = line.replace("PATH", path);
            let mut command = agent.console_command(&c, &line).unwrap().unwrap();
            let Access::Paths(paths) = command.access() else {
                panic!("no path: {line}");
            };
            assert_eq!(paths, [&dir.join(path)], "{line}");
        }
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/usr", dir.join("link")).unwrap();
        for line in PATH_LINES {
            let line = line.replace("PATH", "link/a.file");
            let answer = agent.console_command(&c, &line);
            let error = answer.expect_err(&line);
            assert!(error.contains("does not let agents use"), "{line}: {error}");
        }
    }
}

/// The browser commands show an agent only the files of its folders, not the browser folders
/// of the person.
#[test]
fn browser_commands_use_the_folders_of_the_agent() {
    let dir = sounder_test_dir::TestDir::new("agent-browse");
    std::fs::write(dir.join("zz unique hat.wav"), "x").unwrap();
    let mut c = crate::controller::offline_controller();
    let allowed = Agent::new(Roots {
        allowed: vec![dir.to_path_buf()],
    });
    let answer = allowed.run_window_line(&mut c, "browse zz unique").unwrap();
    assert!(answer.contains("1 entries."), "{answer}");
    let none = Agent::new(Roots::default());
    for line in ["browse a", "additem 1 new", "previewitem 1", "cand add 1"] {
        for (agent, folders) in [(&none, vec![]), (&allowed, vec![dir.to_path_buf()])] {
            let mut command = agent.console_command(&c, line).unwrap().unwrap();
            let Access::Browser(found) = command.access() else {
                panic!("no folders: {line}");
            };
            assert_eq!(*found, BrowserFolders::Only(folders), "{line}");
        }
    }
}

/// A path outside the folders of the agent.
const OUTSIDE: &str = "/outside/a.file";

/// One call with a path outside the folders for each entry of `Tool::paths`: the tool, the
/// argument with the path and the input.
fn path_cases(track: u32) -> Vec<(&'static str, &'static str, Value)> {
    let zones = json!({ "zones": [{ "zone": 1, "file": OUTSIDE }] });
    let item = format!("sample:{OUTSIDE}");
    vec![
        ("project_open", "path", json!({ "path": OUTSIDE })),
        ("project_save", "path", json!({ "path": OUTSIDE })),
        ("project_pack", "path", json!({ "path": OUTSIDE })),
        ("project_unpack", "path", json!({ "path": OUTSIDE })),
        (
            "project_unpack",
            "folder",
            json!({ "path": "a.zip", "folder": OUTSIDE }),
        ),
        ("versions_list", "path", json!({ "path": OUTSIDE })),
        (
            "version_open",
            "path",
            json!({ "version": "2026-12-17_18-30-05", "path": OUTSIDE }),
        ),
        (
            "candidates",
            "paths[]",
            json!({ "action": "add", "paths": [OUTSIDE] }),
        ),
        (
            "candidates",
            "paths[]",
            json!({ "action": "remove", "paths": [OUTSIDE] }),
        ),
        (
            "candidates",
            "keys[]",
            json!({ "action": "add", "keys": [item] }),
        ),
        (
            "synth_patch_write",
            "patch.zones[].file",
            json!({ "track": track, "patch": zones }),
        ),
        (
            "wavetable_make",
            "path",
            json!({ "track": track, "osc": 1, "path": OUTSIDE }),
        ),
        ("analyze_file", "path", json!({ "path": OUTSIDE })),
        (
            "render_variants",
            "reference",
            json!({ "change": "volume", "track": track, "values": [0, 1], "reference": OUTSIDE }),
        ),
        (
            "render_variants",
            "values[].zones[].file",
            json!({ "change": "patch", "track": track, "values": [{}, zones] }),
        ),
        ("reference_compare", "path", json!({ "path": OUTSIDE })),
        (
            "timbre_compare",
            "path",
            json!({ "path": OUTSIDE, "track": track }),
        ),
        (
            "profile_build",
            "paths[]",
            json!({ "name": "a", "paths": [OUTSIDE, OUTSIDE, OUTSIDE] }),
        ),
        (
            "profile_build",
            "folder",
            json!({ "name": "a", "folder": OUTSIDE }),
        ),
        (
            "console",
            "line",
            json!({ "line": format!("load {OUTSIDE}") }),
        ),
        (
            "console",
            "line",
            json!({ "line": format!("export {OUTSIDE}") }),
        ),
    ]
}

/// Each argument of a tool with a file or a folder: the path goes through the check.
#[test]
fn tool_paths_outside_the_folders_are_refused() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
    let track = c.project().tracks()[0].id.0;
    for (tool, _, args) in path_cases(track) {
        let answer = call(&mut agent, &mut c, tool, args.clone());
        assert!(
            matches!(&answer, Answer::Error(e) if e.contains("does not let agents use")),
            "{tool} {args}: {answer:?}"
        );
    }
}

/// The table names each path, and each path of the table has a case in [`path_cases`].
#[test]
fn each_path_argument_of_the_table_has_a_case() {
    // `task_done` leaves out a picture of another folder and gives no error: see
    // `a_report_shows_only_pictures_of_the_agent_folder`.
    let mut cases = BTreeSet::from([("task_done", "pictures[]")]);
    cases.extend(path_cases(1).iter().map(|(tool, path, _)| (*tool, *path)));
    let mut declared = BTreeSet::new();
    for tool in tools::all() {
        declared.extend(tool.paths.iter().map(|path| (tool.name, *path)));
        let schema = (tool.body.schema)();
        let names = schema.get("properties").and_then(Value::as_object);
        for name in names.into_iter().flat_map(serde_json::Map::keys) {
            let words = ["path", "file", "folder", "picture", "reference"];
            // The stem must name the argument: `folder` of `clip_folder` counts too.
            let is_path = name
                .split('_')
                .any(|w| words.contains(&w.trim_end_matches('s')));
            let known = tool.paths.iter().any(|p| p.trim_end_matches("[]") == name);
            assert!(
                !is_path || known,
                "{}: name the path `{name}` in `paths`",
                tool.name
            );
        }
    }
    assert_eq!(declared, cases);
}

/// Each tool that takes the transport with an argument has this argument in its input.
#[test]
fn transport_arguments_are_in_the_input() {
    for tool in tools::all() {
        let Transport::With(fields) = tool.transport else {
            continue;
        };
        let schema = (tool.body.schema)();
        for field in fields {
            assert!(
                schema["properties"].get(*field).is_some(),
                "{}: {field}",
                tool.name
            );
        }
    }
}

#[test]
fn console_lines_leave_the_transport_to_the_person() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    c.set_playing_for_tests(true);
    let lines = [
        "play",
        "stop",
        "goto 5",
        "rec on",
        "launch 1 1",
        "scene",
        "scene 1",
        "playlines",
        "stopclip all",
        "arrangement",
        "recslot 1:1",
        "record 1 1",
        "overdubclip 1:1",
        // The key can have the mapping of a transport button or of a scene.
        "presskey Q",
    ];
    for line in lines {
        let answer = agent.console_command(&c, line);
        assert_eq!(answer, Err(PERSON_PLAYS.into()), "{line}");
    }
    for line in [
        "pos",
        "release 1 1",
        "tempo 100",
        "playlines off",
        "loop on",
    ] {
        assert!(agent.console_command(&c, line).is_ok(), "{line}");
    }
    // Without a person the agent has the transport.
    agent = agent.without_person();
    for line in lines {
        assert!(agent.console_command(&c, line).is_ok(), "{line}");
    }
    for line in ["quit", "exit", "rescan"] {
        assert!(agent.console_command(&c, line).is_err(), "{line}");
    }
}

#[test]
fn huge_and_negative_numbers_are_refused() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
    let track = c.project().tracks()[0].id.0;
    let max = u64::MAX;
    for (tool, args) in [
        (
            "transport",
            json!({ "loop_start_bar": max, "loop_bars": 1 }),
        ),
        (
            "transport",
            json!({ "loop_start_bar": 1, "loop_bars": max }),
        ),
        ("transport", json!({ "bar": max })),
        ("render", json!({ "range": format!("1-{max}") })),
        (
            "clip_create",
            json!({ "track": track, "bar": 1, "bars": 1e300 }),
        ),
        (
            "clip_create",
            json!({ "track": track, "bar": 1, "bars": -5.0 }),
        ),
        ("clip_create", json!({ "track": track, "bar": max })),
    ] {
        let answer = call(&mut agent, &mut c, tool, args.clone());
        assert!(
            matches!(answer, Answer::Error(_)),
            "{tool} {args}: {answer:?}"
        );
    }
    assert!(c.project().tracks()[0].clips.is_empty());
}

#[test]
fn long_session_clips_are_refused_before_the_render() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
    c.add_scene("A");
    let track = c.project().tracks()[0].id.0;
    let args = json!({ "track": track, "scene": 1, "bars": 1024.0 });
    let answer = call(&mut agent, &mut c, "clip_create", args);
    assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
    let result = check_render_length(
        &c,
        ExportRange::Arrangement,
        ExportContent::SessionClips,
        0.0,
    );
    assert!(result.is_err(), "1024 bars at 120 BPM are 2048 s");
}

#[test]
fn an_agent_does_not_take_the_transport_while_the_person_plays() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    // The person starts the play in the window.
    c.play();
    c.set_playing_for_tests(true);
    for (tool, args) in [
        ("transport", json!({ "action": "stop" })),
        ("transport", json!({ "bar": 5 })),
        ("stop_clips", json!({})),
        ("console", json!({ "line": "stop" })),
        ("console", json!({ "line": "goto 3" })),
    ] {
        let answer = call(&mut agent, &mut c, tool, args);
        assert!(
            matches!(&answer, Answer::Error(e) if e == PERSON_PLAYS),
            "{tool}: {answer:?}"
        );
    }
    // A tempo change does not take the transport.
    let answer = call(&mut agent, &mut c, "transport", json!({ "tempo": 128.0 }));
    assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
    // After the stop of the person, the agent can play.
    c.set_playing_for_tests(false);
    let answer = call(&mut agent, &mut c, "transport", json!({ "action": "play" }));
    assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
    // The agent owns its own play and can stop it.
    c.set_playing_for_tests(true);
    let answer = call(&mut agent, &mut c, "transport", json!({ "action": "stop" }));
    assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn an_agent_render_thread_has_a_low_priority() {
    let nice = std::thread::spawn(|| {
        crate::mcp::agent::worker::lower_this_thread();
        // SAFETY: `getpriority` reads the nice value of the calling thread.
        unsafe { libc::getpriority(libc::PRIO_PROCESS, libc::gettid() as libc::id_t) }
    })
    .join()
    .unwrap();
    assert!(nice >= 10, "nice {nice}");
}

#[test]
fn without_a_person_the_agent_takes_the_transport() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default()).without_person();
    c.play();
    c.set_playing_for_tests(true);
    let answer = call(&mut agent, &mut c, "transport", json!({ "action": "stop" }));
    assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
}

#[test]
fn extreme_numbers_in_each_tool_argument_change_nothing_bad() {
    // The tools that use files, the window or the renders have their own tests.
    // `task_next` waits for a task of the person: the tests of `companion` check it.
    const SKIP: [&str; 15] = [
        "task_next",
        "project_pack",
        "project_unpack",
        "version_open",
        "project_open",
        "project_save",
        "render",
        "analyze_file",
        "screenshot",
        "ui_find",
        "ui_click",
        "ui_drag",
        "ui_key",
        "console",
        "project_new",
    ];
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
    let track = c.project().tracks()[0].id.0;
    c.insert_scene(0).unwrap();
    call(
        &mut agent,
        &mut c,
        "clip_create",
        json!({ "track": track, "scene": 1, "bars": 1 }),
    );
    call(
        &mut agent,
        &mut c,
        "clip_create",
        json!({ "track": track, "bar": 1, "bars": 1 }),
    );
    call(
        &mut agent,
        &mut c,
        "device_add",
        json!({ "key": "effect:eq", "track": track }),
    );
    let device = c.project().tracks()[0].devices.last().map_or(0, |d| d.id.0);
    let clip = c.project().tracks()[0]
        .clips
        .first()
        .map_or(0, |cl| cl.id.0);
    assert!(device > 0 && clip > 0, "the setup made no device or clip");
    assert!(c.project().tracks()[0].slots[0].is_some());
    let ids = json!({ "track": track, "device": device, "clip": clip, "chain": 0 });
    let extremes = [
        json!(u64::MAX),
        json!(i64::MIN),
        json!(-1),
        json!(0),
        json!(1e300),
        json!(-1e300),
        json!(4.0e9),
        json!("NaN"),
        json!(""),
    ];
    let mut calls = 0;
    for tool in tools::definitions() {
        if SKIP.contains(&&*tool.name) {
            continue;
        }
        let Some(properties) = tool
            .input_schema
            .get("properties")
            .and_then(Value::as_object)
        else {
            continue;
        };
        for (field, schema) in properties {
            let kind = schema
                .get("type")
                .map(ToString::to_string)
                .unwrap_or_default();
            if !kind.contains("integer") && !kind.contains("number") {
                continue;
            }
            for value in &extremes {
                let args = extreme_args(&tool, &ids, field, value);
                let answer = call(&mut agent, &mut c, &tool.name, args.clone());
                assert!(
                    !matches!(answer, Answer::Error(ref e) if e.is_empty()),
                    "{} {args}",
                    tool.name
                );
                calls += 1;
                c.tick();
                let settings = c.settings();
                assert!(
                    settings.tempo.is_finite()
                        && settings.loop_range.start().is_finite()
                        && settings.loop_range.end().is_finite(),
                    "{} {args}",
                    tool.name
                );
                let text = c.project_file_text();
                if let Err(error) = sounder_model::ProjectFile::from_text(&text) {
                    panic!("{} {args}: {error}", tool.name);
                }
            }
        }
    }
    // The notes and the automation points carry numbers too.
    for value in [json!(1e300), json!(-1e300), json!(u64::MAX), json!(-1)] {
        for note in [
            json!({ "start": value, "length": 1.0, "pitch": 60 }),
            json!({ "start": 0.0, "length": value, "pitch": 60 }),
            json!({ "start": 0.0, "length": 1.0, "pitch": value }),
            json!({ "start": 0.0, "length": 1.0, "pitch": 60, "velocity": value }),
        ] {
            call(
                &mut agent,
                &mut c,
                "notes_write",
                json!({ "track": track, "scene": 1, "notes": [note] }),
            );
        }
        call(
            &mut agent,
            &mut c,
            "automation_write",
            json!({ "owner": "master", "target": "volume",
                    "points": [{ "beat": value, "value": 0.5 }, { "beat": 1.0, "value": value }] }),
        );
        c.tick();
        let text = c.project_file_text();
        if let Err(error) = sounder_model::ProjectFile::from_text(&text) {
            panic!("notes or points with {value}: {error}");
        }
    }
    assert!(calls > 200, "{calls}");
}

#[test]
fn agents_do_not_map_the_program_buttons() {
    let mut c = crate::controller::offline_controller();
    let agent = Agent::new(Roots::default());
    for line in ["mapkey Q button play", "learnbutton undo"] {
        let answer = agent.console_command(&c, line);
        assert!(answer.unwrap_err().contains("Ask the person"), "{line}");
    }
    agent.console_command(&c, "mapkey Q scene up").unwrap();
    // A key of an agent that runs a transport button makes the agent the owner of the play.
    let play = sounder_model::LearnTarget::Program(sounder_model::ProgramButton::Play);
    c.start_key_learn(play);
    c.press_key("Q");
    c.set_surface_waker(std::sync::Arc::new(|| {}));
    let before = c.begin_agent_edit();
    let line = agent.console_command(&c, "presskey Q").unwrap().unwrap();
    line.run(&mut c).unwrap();
    c.end_agent_edit(&before);
    assert!(
        c.take_program_presses().is_empty(),
        "the window gets nothing"
    );
    c.set_playing_for_tests(true);
    assert!(!c.person_has_transport());
}
