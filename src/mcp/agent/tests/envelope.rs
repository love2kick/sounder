//! The answers and the log of the calls.

use super::*;
use crate::mcp::agent::log::LOG_LINES;
use crate::mcp::tools;

#[test]
fn log_keeps_the_undo_depth_and_pause_blocks_calls() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    let start = c.history_depth();
    let answer = call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
    assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
    call(&mut agent, &mut c, "project_info", json!({}));
    let lines: Vec<_> = agent.log().collect();
    assert_eq!(
        lines[0].undo_mark.and_then(|m| c.history_steps_to(m)),
        Some(1)
    );
    // A call that reads only makes no undo step.
    assert_eq!(lines[1].undo_mark, None);
    assert_eq!(agent.client(), Some("Test agent"));

    agent.set_paused(true);
    let answer = call(&mut agent, &mut c, "track_add", json!({ "kind": "audio" }));
    assert_eq!(answer, Answer::Error(PAUSED.into()));
    assert_eq!(c.history_depth(), start + 1);
    assert!(agent.log().last().unwrap().failed);
    agent.set_paused(false);
    assert!(matches!(
        call(&mut agent, &mut c, "project_info", json!({})),
        Answer::Json(_)
    ));
}

/// D69: the call count goes on after the log is full.
#[test]
fn the_call_count_goes_past_the_log_length() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    for _ in 0..LOG_LINES + 5 {
        call(&mut agent, &mut c, "project_info", json!({}));
    }
    assert_eq!(agent.log().count(), LOG_LINES);
    // Before phase 73 the status bar showed the log length: 20.
    assert_eq!(agent.calls(), LOG_LINES + 5);
}

#[test]
fn agent_calls_mark_what_they_change() {
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    let answer = call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }));
    assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
    let track = c.project().tracks()[0].id;
    assert!(c.agent_changed_track(track));
    call(
        &mut agent,
        &mut c,
        "clip_create",
        json!({ "track": track.0, "bar": 1 }),
    );
    let clip = c.project().tracks()[0].clips[0].id;
    assert!(c.agent_changed_clip(clip));
    // A read changes nothing and keeps the marks.
    call(&mut agent, &mut c, "project_info", json!({}));
    assert!(c.agent_changed_clip(clip));
    // An edit of the person clears the marks.
    c.rename_track(track, "Mine").unwrap();
    assert!(!c.agent_changed_track(track));
    assert!(!c.agent_changed_clip(clip));
}

/// Phase 94: each tool answers in the one envelope `{"summary",
/// "result", "messages"}` with a summary, and the stems are a list of
/// objects with RMS and peak.
#[test]
fn each_tool_answers_in_one_envelope() {
    // The window tools answer in the window (the server wraps them, see
    // `server::tests`). `task_next` waits for a task of the person.
    // `project_new` would clear the project of the other tools.
    const SKIP: [&str; 14] = [
        "task_next",
        "project_pack",
        "project_unpack",
        "version_open",
        "track_remove",
        "freeze_all",
        "project_save",
        "project_open",
        "screenshot",
        "ui_find",
        "ui_click",
        "ui_drag",
        "ui_key",
        "project_new",
    ];
    let mut c = crate::controller::offline_controller();
    let mut agent = Agent::new(Roots::default());
    two_bar_song(&mut agent, &mut c);
    let track = c.project().tracks()[0].id.0;
    call(
        &mut agent,
        &mut c,
        "device_add",
        json!({ "key": "effect:eq", "track": track }),
    );
    let device = c.project().tracks()[0].devices.last().map_or(0, |d| d.id.0);
    let clip = c.project().tracks()[0].clips[0].id.0;
    c.add_scene("one");
    // Sections after the content: their edits do not change the other tools.
    for bar in [100.0, 104.0, 108.0] {
        c.add_locator(bar * 3_840.0, "Part");
    }
    let preset = agent
        .files
        .catalog(&c)
        .entries
        .iter()
        .find(|e| e.name == "Kick" && e.item.key().contains("builtin.synth2"))
        .map(|e| e.item.key())
        .unwrap();
    let ids = json!({ "track": track, "device": device, "clip": clip, "chain": 0 });
    // The inputs of the tools with no useful required fields only.
    let inputs = json!({
        "clip_create": { "track": track, "bar": 3, "bars": 1 },
        "notes_read": { "clip": clip },
        "notes_write": { "clip": clip, "notes": [{ "start": 0, "length": 1, "pitch": 60 }] },
        "launch": { "scene": 1 },
        "params_read": { "device": device },
        "param_set": { "device": device, "param": "0", "value": 0.5 },
        "notes_transform": { "clip": clip, "transform": { "kind": "invert" } },
        "notes_generate": { "clip": clip,
            "generate": { "kind": "euclid", "steps": 16, "pulses": 5, "pitch": 36 } },
        "scene_set": { "scene": 1, "tempo": 120 },
        "track_input": { "track": track, "monitor": "auto" },
        "clip_groove": { "clip": clip },
        "render_diff": { "undo_steps": 1 },
        "render_variants": { "change": "volume", "track": track, "values": [-6, 0] },
        "pattern_view": { "track": track },
        "sound_check": { "track": track },
        "preset_info": { "preset": preset },
        "preset_preview": { "preset": preset },
        "clip_warp": { "clip": clip, "bars": 1 },
        "clip_stretch": { "clip": clip, "factor": 2.0 },
        "section_move": { "section": 1 },
        "section_duplicate": { "section": 1 },
        "section_delete": { "section": 1 },
        "section_to_scene": { "section": 1 },
        "scenes_to_arrangement": { "scenes": [1] },
        "synth_patch_read": { "track": track, "only_changed": true },
        "synth_patch_write": { "track": track,
            "patch": { "params": { "Filter 1 cutoff": "900 Hz" } } },
        "mod_route": { "track": track, "source": "LFO 3", "target": "Filter 1 cutoff" },
        "wavetable_make": { "track": track, "osc": 1, "factory": "Basic Shapes" },
    });
    // The renders of a track run last: they change the track.
    let mut list = tools::definitions();
    list.sort_by_key(|t| {
        (t.name.starts_with("track_") && t.name != "track_add") || t.name == "device_remove"
    });
    let mut answers = 0;
    for tool in list {
        if SKIP.contains(&&*tool.name) {
            continue;
        }
        let mut args = match inputs.get(&*tool.name) {
            Some(input) => input.clone(),
            None => extreme_args(&tool, &ids, "_", &Value::Null),
        };
        args.as_object_mut().map(|m| m.remove("_"));
        let (reply, answer) = tokio::sync::oneshot::channel();
        let Value::Object(args) = args else {
            panic!("an object");
        };
        agent.handle(
            &mut c,
            Call {
                tool: tool.name.to_string(),
                args,
                client: None,
                reply,
                progress: Arc::default(),
            },
        );
        let value = match raw_answer(answer) {
            Answer::Json(value) | Answer::Pictures(value, _) => value,
            Answer::Image(_) => panic!("{}: a picture alone", tool.name),
            Answer::Error(e) => {
                if std::env::var_os("SOUNDER_PRINT_FIELDS").is_some() {
                    println!("ERR {} | {e}", tool.name);
                }
                continue;
            }
        };
        let keys: Vec<&String> = value
            .as_object()
            .map(|m| m.keys().collect())
            .unwrap_or_default();
        assert!(
            super::super::super::is_envelope(&value),
            "{}: {value}",
            tool.name
        );
        assert!(
            !value["summary"].as_str().unwrap_or_default().is_empty(),
            "{}: {value}",
            tool.name
        );
        assert_eq!(keys.len(), 3);
        if std::env::var_os("SOUNDER_PRINT_FIELDS").is_some() {
            let fields: Vec<&String> = value["result"].as_object().unwrap().keys().collect();
            println!("{} | {} | {fields:?}", tool.name, value["summary"]);
        }
        answers += 1;
        c.tick();
    }
    assert!(answers >= 40, "{answers} tools answered");

    // The stems are a list of objects, also each track inside a group.
    let group = c
        .group_tracks(&[c.project().tracks()[0].id, c.project().tracks()[1].id])
        .unwrap();
    for (stems, count) in [(json!(true), 0), (json!("leaf"), 2)] {
        let (reply, answer) = tokio::sync::oneshot::channel();
        let Value::Object(args) = json!({ "range": "1-2", "tail_seconds": 0, "stems": stems })
        else {
            panic!("an object");
        };
        agent.handle(
            &mut c,
            Call {
                tool: "render".into(),
                args,
                client: None,
                reply,
                progress: Arc::default(),
            },
        );
        let Answer::Json(value) = raw_answer(answer) else {
            panic!("render gives JSON");
        };
        let list = value["result"]["stems"].as_array().expect("a list");
        let name = json!(c.project().track(group).unwrap().name);
        let members = list.iter().filter(|s| s["group"] == name).count();
        let groups = list.iter().filter(|s| s["kind"] == "group").count();
        assert_eq!(
            (members, groups),
            (count, usize::from(count == 0)),
            "{stems}: {value}"
        );
        for stem in list {
            assert!(stem.is_object());
            assert!(stem["rms_dbfs"].is_number() && stem["peak_dbfs"].is_number());
            assert!(stem["under_100hz_percent"].is_number());
        }
    }
}
