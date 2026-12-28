//! What an agent cannot do with the window tools: go past the level of its task, use other
//! folders, or change its own limits.

use serde_json::{Value, json};

use super::*;
use crate::mcp::companion::{Level, Scope, Side};

type Window = Harness<'static, SounderApp>;

/// One call of each window tool that acts like the mouse or the keys.
fn input_calls() -> [(&'static str, Value); 3] {
    let place = json!({ "label": "Arrangement" });
    [
        ("ui_click", json!({ "target": place })),
        ("ui_drag", json!({ "from": place, "to": place })),
        ("ui_key", json!({ "key": "Ctrl+Shift+P" })),
    ]
}

/// Ask a task, and let the agent take it. Give the number of the task.
fn take_task(harness: &mut Window, level: Level, scope: Scope) -> u32 {
    let app = harness.state_mut();
    let c = app.controller.as_ref().expect("the window runs");
    let id = app
        .agents
        .companion_mut_for_tests()
        .ask(c, "Rename", None, level, scope);
    agent_call(harness, "task_next", json!({ "wait_seconds": 0 }));
    id
}

/// The agent changes the name of the first track with a normal tool.
fn rename(harness: &mut Window) -> Answer {
    let args = json!({ "track": 1, "name": "Agent name" });
    agent_call(harness, "track_set", args)
}

/// Check that the three tools refuse with a text that has `words`, and that nothing changed.
fn check_refused(harness: &mut Window, words: &str) {
    let view = harness.state().view;
    for (tool, args) in input_calls() {
        let answer = agent_call(harness, tool, args);
        assert!(
            matches!(&answer, Answer::Error(text) if text.contains(words)),
            "{tool}: {answer:?}"
        );
    }
    assert_eq!(harness.state().view, view);
    assert!(!harness.state().palette.is_open());
    // Only `ui_find` reads: it stays.
    let found = agent_call(harness, "ui_find", json!({ "label": "arrange" }));
    assert!(matches!(found, Answer::Json(_)), "{found:?}");
}

/// Check that the three tools work.
fn check_allowed(harness: &mut Window) {
    for (tool, args) in input_calls() {
        let answer = agent_call(harness, tool, args);
        assert!(matches!(answer, Answer::Json(_)), "{tool}: {answer:?}");
    }
    assert_eq!(harness.state().view, View::Arrangement);
    assert!(harness.state().palette.is_open());
}

#[test]
fn window_tools_follow_a_read_only_task_and_the_stop() {
    let mut harness = window();
    let id = take_task(&mut harness, Level::ReadOnly, Scope::project());
    check_refused(&mut harness, "is read only");
    let app = harness.state_mut();
    let c = app.controller.as_mut().expect("the window runs");
    app.agents.companion_mut_for_tests().stop(c, id);
    check_refused(&mut harness, "The person stopped task");
    // The next task counts.
    take_task(&mut harness, Level::Apply, Scope::project());
    check_allowed(&mut harness);
}

/// All edits of a "Suggest" task go into the proposal: the window cannot put them there.
#[test]
fn window_tools_do_not_run_in_a_suggest_task() {
    let mut harness = window();
    let id = take_task(&mut harness, Level::Suggest, Scope::project());
    assert!(harness.state().agents.companion().proposal().is_none());
    check_refused(&mut harness, "Use the normal tools");
    let done = json!({ "task": id, "report": "Done." });
    agent_call(&mut harness, "task_done", done);
    // Without a task the tools work.
    check_allowed(&mut harness);
}

#[test]
fn window_tools_wait_for_the_answer_to_a_proposal() {
    let mut harness = window();
    let id = take_task(&mut harness, Level::Suggest, Scope::project());
    assert!(matches!(rename(&mut harness), Answer::Json(_)));
    check_refused(&mut harness, "waits for the answer of the person");
    let done = json!({ "task": id, "report": "Done." });
    agent_call(&mut harness, "task_done", done);
    check_refused(&mut harness, "waits for the answer of the person");
    for side in ["A Original", "B Proposal"] {
        click_label(&mut harness, side);
        let words = if side == "A Original" {
            "listens to the original"
        } else {
            "waits for the answer of the person"
        };
        check_refused(&mut harness, words);
    }
    let side = |h: &Window| h.state().agents.companion().proposal().map(|p| p.side);
    assert_eq!(side(&harness), Some(Side::Proposal));
    click_label(&mut harness, "Keep");
    assert_eq!(side(&harness), None);
    check_allowed(&mut harness);
}

#[test]
fn window_tools_refuse_a_task_for_a_part_of_the_song() {
    let mut harness = window();
    let tracks = |buses: bool| Scope {
        label: "Track 1".into(),
        tracks: (!buses).then(|| vec![TrackId(1)]),
        buses,
    };
    take_task(&mut harness, Level::Apply, tracks(false));
    check_refused(&mut harness, "Use the normal tools");
    let no_buses = Scope {
        buses: false,
        ..tracks(true)
    };
    take_task(&mut harness, Level::Apply, no_buses);
    check_refused(&mut harness, "Use the normal tools");
}

/// The calls that wait for their turn in the window get the check again.
#[test]
fn a_stop_refuses_the_window_calls_that_wait() {
    let mut harness = window();
    let id = take_task(&mut harness, Level::Apply, Scope::project());
    let click = |label: &str| json!({ "target": { "label": label } });
    let mut first = send_agent_call(&mut harness, "ui_click", click("Arrangement"));
    let mut second = send_agent_call(&mut harness, "ui_click", click("Mixer"));
    frames(&mut harness, 2);
    let app = harness.state_mut();
    let c = app.controller.as_mut().expect("the window runs");
    app.agents.companion_mut_for_tests().stop(c, id);
    frames(&mut harness, 20);
    assert!(matches!(first.try_recv(), Ok(Answer::Json(_))));
    let second = second.try_recv().expect("an answer");
    assert!(
        matches!(&second, Answer::Error(text) if text.contains("stopped task")),
        "{second:?}"
    );
    assert_eq!(harness.state().view, View::Arrangement);
}

/// Type a console line into the palette with the window tools, without Enter.
fn agent_types(harness: &mut Window, line: &str) {
    agent_call(harness, "ui_key", json!({ "key": "Ctrl+Shift+P" }));
    agent_call(harness, "ui_key", json!({ "text": format!("> {line}") }));
}

/// The error that the window shows for a path outside the folders of the agent.
fn shows_the_refusal(harness: &Window) -> bool {
    shows_text(harness, "Sounder does not let agents use")
}

#[test]
fn a_console_line_of_a_window_tool_has_the_checks_of_the_agent() {
    let mut harness = window();
    let dir = sounder_test_dir::TestDir::new("agent-palette");
    let file = dir.join("copy.sounder");
    let line = format!("save {}", file.display());
    agent_types(&mut harness, &line);
    agent_call(&mut harness, "ui_key", json!({ "key": "Enter" }));
    frames(&mut harness, 2);
    assert!(shows_the_refusal(&harness));
    assert!(!file.exists());
    // Also when the person presses Enter: the agent wrote the line.
    let mut harness = window();
    agent_types(&mut harness, &line);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(shows_the_refusal(&harness));
    assert!(!file.exists());
    // A line without a path works.
    agent_types(&mut harness, "tempo 99");
    agent_call(&mut harness, "ui_key", json!({ "key": "Enter" }));
    assert_eq!(controller(&harness).settings().tempo, 99.0);
    // The person has no such limit.
    press_key(&mut harness, Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
    type_text(&mut harness, &format!("> {line}"));
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert!(file.is_file());
}

/// "Again" of an agent runs a line of the person with the checks of the agent.
#[test]
fn again_of_an_agent_checks_the_console_line_of_the_person() {
    let mut harness = window();
    let dir = sounder_test_dir::TestDir::new("agent-again");
    let file = dir.join("a.sounderpatch");
    let mut person = |line: &str| {
        press_key(&mut harness, Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
        type_text(&mut harness, &format!("> {line}"));
        press_key(&mut harness, Key::Enter, Modifiers::NONE);
        controller(&harness).project().tracks().last().unwrap().id
    };
    let track = person("miditrack patch");
    person(&format!("patch {track} save {}", file.display()));
    person(&format!("patch {track} knob 1 Other"));
    person(&format!("patch {track} load {}", file.display()));
    // The state before the load: thus the line has something to do again.
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    let depth = |h: &Window| controller(h).history_depth();
    let before = depth(&harness);
    agent_call(&mut harness, "ui_key", json!({ "key": "F4" }));
    frames(&mut harness, 2);
    assert!(shows_the_refusal(&harness));
    assert_eq!(depth(&harness), before);
    // The person repeats the line.
    press_key(&mut harness, Key::F4, Modifiers::NONE);
    assert_eq!(depth(&harness), before + 1);
}

/// A project of the recent list gives its folder to the agent: the agent needs the folder first.
#[test]
fn an_agent_opens_no_recent_project_of_another_folder() {
    let dir = sounder_test_dir::TestDir::new("agent-recent");
    let path = dir.join("Recent song.sounder");
    let mut source = offline_controller();
    source.stop_autosave();
    source.add_track(NewTrack::Midi(None), None).unwrap();
    source.save_project(Some(path.clone())).unwrap();
    drop(source);
    let mut empty = offline_controller();
    empty.stop_autosave();
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut harness = open_window(empty, saved, View::Session);
    harness.state_mut().session.recent_projects = vec![path.clone()];
    frames(&mut harness, 3);
    let click = json!({ "target": { "label": "Recent song" } });
    agent_call(&mut harness, "ui_click", click);
    frames(&mut harness, 2);
    assert!(shows_the_refusal(&harness));
    assert!(harness.state().file.pending.is_none());
    assert_eq!(controller(&harness).project_path(), None);
}

/// The panel with "Pause agent" and "Ask the agent" is for the person only.
#[test]
fn an_agent_cannot_use_the_agent_panel() {
    let mut harness = window();
    press_key(&mut harness, Key::G, Modifiers::COMMAND | Modifiers::SHIFT);
    frames(&mut harness, 2);
    let paused = |h: &Window| h.state().agents.agent().paused();
    let refused = |answer: Answer| {
        assert!(
            matches!(&answer, Answer::Error(text) if text.contains("only for the person")),
            "{answer:?}"
        );
    };
    let pause = json!({ "label": "Pause agent" });
    refused(agent_call(
        &mut harness,
        "ui_click",
        json!({ "target": pause }),
    ));
    refused(agent_call(
        &mut harness,
        "ui_drag",
        json!({ "from": pause, "to": { "label": "Mixer" } }),
    ));
    assert!(!paused(&harness));
    // The person works in the form: the keys of the agent do not go there.
    let field = rects_of(&harness, "What to do");
    let field = field.last().expect("the text field").center();
    click_at(&mut harness, field, Modifiers::NONE);
    refused(agent_call(&mut harness, "ui_key", json!({ "text": "x" })));
    type_text(&mut harness, "Make the bass darker");
    click_exact(&mut harness, "Ask");
    let tasks = harness.state().agents.companion().tasks();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].text, "Make the bass darker");
    // The person can pause the agent, and only the person ends the pause.
    click_exact(&mut harness, "Pause agent");
    assert!(paused(&harness));
    let answer = agent_call(&mut harness, "ui_click", json!({ "target": pause }));
    assert!(matches!(&answer, Answer::Error(text) if text.contains("paused")));
    assert!(paused(&harness));
}

/// The Settings window closes for an agent on each tab, also when the person opened it.
#[test]
fn an_agent_cannot_use_the_settings() {
    let mut harness = window_with(|s| s.agent_token = "token".into());
    let before = harness.state().settings.saved().clone();
    for label in [
        "Allow MCP connections",
        "New token",
        "Allow the browser folders",
    ] {
        press_key(&mut harness, Key::Comma, Modifiers::COMMAND);
        frames(&mut harness, 2);
        click_exact(&mut harness, "Agents");
        frames(&mut harness, 2);
        assert!(!rects_of(&harness, label).is_empty(), "{label}");
        let click = json!({ "target": { "label": label } });
        let answer = agent_call(&mut harness, "ui_click", click);
        assert!(matches!(answer, Answer::Error(_)), "{label}: {answer:?}");
        assert!(!harness.state().settings.open);
    }
    let after = harness.state().settings.saved();
    assert_eq!(after.agent_server, before.agent_server);
    assert_eq!(after.agent_token, before.agent_token);
    assert_eq!(after.agent_paths, before.agent_paths);
}

/// Only the person starts a plugin scan: from the device menu, the palette or the settings.
#[test]
fn an_agent_starts_no_plugin_scan() {
    let dir = sounder_test_dir::TestDir::new("agent-scan");
    std::fs::write(dir.join("broken.clap"), "x").unwrap();
    let mut harness = window();
    // A scan of this folder gives one error.
    controller_mut(&mut harness).set_plugin_scan_source(
        vec![dir.to_path_buf()],
        sounder_plugin::catalog::Scanner::InProcess,
    );
    let scanned = |h: &Window| {
        let c = controller(h);
        c.plugin_scan_running() || !c.plugin_catalog().errors().is_empty()
    };
    let click = |label: &str| json!({ "target": { "label": label } });
    // The settings.
    settings_tabs::open_tab(&mut harness, crate::gui::settings::Tab::Plugins);
    let answer = agent_call(&mut harness, "ui_click", click("Scan all again"));
    assert!(matches!(answer, Answer::Error(_)), "{answer:?}");
    assert!(!scanned(&harness));
    // The palette: a line, and a command of the list that the person starts.
    agent_types(&mut harness, "rescan");
    agent_call(&mut harness, "ui_key", json!({ "key": "Enter" }));
    frames(&mut harness, 2);
    assert!(shows_text(&harness, "Agents cannot start a plugin scan"));
    assert!(!scanned(&harness));
    let mut harness_list = window();
    agent_call(
        &mut harness_list,
        "ui_key",
        json!({ "key": "Ctrl+Shift+P" }),
    );
    agent_call(&mut harness_list, "ui_key", json!({ "text": "rescan" }));
    agent_call(&mut harness_list, "ui_key", json!({ "key": "Enter" }));
    press_key(&mut harness_list, Key::Enter, Modifiers::NONE);
    frames(&mut harness_list, 2);
    assert!(shows_text(
        &harness_list,
        "Agents cannot start a plugin scan"
    ));
    // The device menu, with a search that leaves the button in view.
    agent_call(&mut harness, "ui_click", click("+ Add effect"));
    agent_call(&mut harness, "ui_key", json!({ "text": "zzz" }));
    assert!(!rects_of(&harness, "Rescan plugins").is_empty());
    let answer = agent_call(&mut harness, "ui_click", click("Rescan plugins"));
    assert!(
        matches!(&answer, Answer::Error(text) if text.contains("only for the person")),
        "{answer:?}"
    );
    assert!(!scanned(&harness));
    // The person can start it.
    click_exact(&mut harness, "Rescan plugins");
    wait_for(&mut harness, "the end of the scan", |h| {
        !controller(h).plugin_catalog().errors().is_empty()
    });
}
