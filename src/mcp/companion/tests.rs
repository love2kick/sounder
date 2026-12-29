use std::sync::Arc;

use super::*;
use crate::controller::{NewTrack, offline_controller};
use crate::mcp::Call;
use crate::mcp::agent::Agent;
use crate::mcp::paths::Roots;

/// Send one tool call and give the receiver of its answer.
fn send(
    agent: &mut Agent,
    c: &mut Controller,
    tool: &str,
    args: Value,
) -> oneshot::Receiver<Answer> {
    let (reply, answer) = oneshot::channel();
    let Value::Object(args) = args else {
        panic!("the input is an object");
    };
    agent.handle(
        c,
        Call {
            tool: tool.into(),
            args,
            client: Some("Test agent".into()),
            reply,
            progress: Arc::default(),
        },
    );
    answer
}

/// Run one tool call and give its answer.
fn call(agent: &mut Agent, c: &mut Controller, tool: &str, args: Value) -> Answer {
    crate::mcp::unwrap_answer(
        send(agent, c, tool, args)
            .blocking_recv()
            .expect("an answer"),
    )
}

/// A project with two audio tracks, "One" and "Two".
fn two_tracks() -> Controller {
    let mut c = offline_controller();
    for name in ["One", "Two"] {
        let id = c.add_track(NewTrack::Audio, None).unwrap();
        c.rename_track(id, name).unwrap();
    }
    c
}

fn name(c: &Controller, track: u32) -> String {
    c.project().track(TrackId(track)).unwrap().name.clone()
}

/// A scope with only track 1.
fn track_one() -> Scope {
    Scope {
        label: "Track 1 One".into(),
        tracks: Some(vec![TrackId(1)]),
        buses: false,
    }
}

/// Ask a task about track 1 and let the agent take it.
fn take(agent: &mut Agent, c: &mut Controller, level: Level) -> u32 {
    let id = agent
        .companion_mut()
        .ask(c, "Rename", None, level, track_one());
    let answer = call(agent, c, "task_next", json!({ "wait_seconds": 0 }));
    let Answer::Json(task) = answer else {
        panic!("a task: {answer:?}");
    };
    assert_eq!(task["task"], id);
    assert_eq!(task["scope"]["tracks"], json!([1]));
    id
}

fn rename(agent: &mut Agent, c: &mut Controller, track: u32, to: &str) -> Answer {
    call(agent, c, "track_set", json!({ "track": track, "name": to }))
}

#[test]
fn task_next_waits_until_the_person_asks() {
    let mut c = two_tracks();
    let mut agent = Agent::new(Roots::default());
    let mut answer = send(
        &mut agent,
        &mut c,
        "task_next",
        json!({ "wait_seconds": 30 }),
    );
    agent.tick(&c);
    assert!(answer.try_recv().is_err(), "no task yet: the call waits");
    assert!(agent.companion().agent_waits());
    agent.companion_mut().ask(
        &c,
        "Master the song",
        None,
        Level::Suggest,
        Scope::project(),
    );
    agent.tick(&c);
    let Ok(Answer::Json(task)) = answer.try_recv() else {
        panic!("the waiting call gets the task");
    };
    assert_eq!(task["text"], "Master the song");
    assert_eq!(task["scope"]["buses"], true);
    assert!(task["scope"]["tracks"].is_null(), "all tracks");
    assert_eq!(task["context"]["target"]["kind"], "project");
    // Without a task a short wait ends with no task.
    let answer = call(
        &mut agent,
        &mut c,
        "task_next",
        json!({ "wait_seconds": 0 }),
    );
    agent.tick(&c);
    assert!(
        matches!(answer, Answer::Json(ref v) if v["task"].is_null()),
        "{answer:?}"
    );
}

#[test]
fn a_report_shows_only_pictures_of_the_agent_folder() {
    let mut c = two_tracks();
    let mut agent = Agent::new(Roots::default());
    let id = take(&mut agent, &mut c, Level::ReadOnly);
    let outside = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    let pictures = json!([outside, "../a.png", "/outside/a.png"]);
    let answer = call(
        &mut agent,
        &mut c,
        "task_done",
        json!({ "task": id, "report": "Done.", "pictures": pictures }),
    );
    assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
    let task = agent.companion().tasks().iter().find(|t| t.id == id);
    let report = task.and_then(|t| t.report.as_ref()).expect("a report");
    assert!(report.pictures.is_empty(), "{:?}", report.pictures);
}

#[cfg(unix)]
#[test]
fn a_report_shows_no_picture_behind_a_link() {
    let dir = sounder_test_dir::TestDir::new("report-link");
    let outside = sounder_test_dir::TestDir::new("report-outside");
    let mut c = two_tracks();
    c.stop_autosave();
    c.save_project(Some(dir.join("song.sounder"))).unwrap();
    let folder = crate::mcp::ears::agent_folder(&c);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(outside.join("a.png"), "x").unwrap();
    std::fs::write(folder.join("own.png"), "x").unwrap();
    std::os::unix::fs::symlink(outside.join("a.png"), folder.join("link.png")).unwrap();
    std::os::unix::fs::symlink(&*outside, folder.join("linked")).unwrap();
    let mut agent = Agent::new(Roots::default());
    let id = take(&mut agent, &mut c, Level::ReadOnly);
    let pictures = json!(["own.png", "link.png", "linked/a.png"]);
    let args = json!({ "task": id, "report": "Done.", "pictures": pictures });
    call(&mut agent, &mut c, "task_done", args);
    let report = agent.companion().task(id).unwrap().report.as_ref();
    assert_eq!(report.unwrap().pictures, [folder.join("own.png")]);
}

#[test]
fn a_read_only_task_refuses_and_undoes_an_edit() {
    let mut c = two_tracks();
    let mut agent = Agent::new(Roots::default());
    take(&mut agent, &mut c, Level::ReadOnly);
    let depth = c.history_depth();
    let answer = rename(&mut agent, &mut c, 1, "Agent");
    assert!(
        matches!(answer, Answer::Error(ref e) if e.contains("read only")),
        "{answer:?}"
    );
    assert_eq!(name(&c, 1), "One");
    assert_eq!(c.history_depth(), depth);
}

#[test]
fn an_edit_outside_the_scope_is_refused_and_a_new_track_is_allowed() {
    let mut c = two_tracks();
    let mut agent = Agent::new(Roots::default());
    take(&mut agent, &mut c, Level::Apply);
    let answer = rename(&mut agent, &mut c, 2, "Agent");
    assert!(
        matches!(answer, Answer::Error(ref e) if e.contains("outside the scope")),
        "{answer:?}"
    );
    assert_eq!(name(&c, 2), "Two");
    let answer = call(&mut agent, &mut c, "track_add", json!({ "kind": "audio" }));
    assert!(
        matches!(answer, Answer::Json(_)),
        "a new track is allowed: {answer:?}"
    );
    assert!(matches!(
        rename(&mut agent, &mut c, 1, "Agent"),
        Answer::Json(_)
    ));
}

#[test]
fn an_apply_task_is_one_undo_step_at_the_end() {
    let mut c = two_tracks();
    let mut agent = Agent::new(Roots::default());
    let id = take(&mut agent, &mut c, Level::Apply);
    let depth = c.history_depth();
    rename(&mut agent, &mut c, 1, "First");
    rename(&mut agent, &mut c, 1, "Second");
    assert_eq!(c.history_depth(), depth + 2);
    let answer = call(
        &mut agent,
        &mut c,
        "task_done",
        json!({ "task": id, "report": "Renamed twice", "numbers": { "steps": 2 } }),
    );
    assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
    assert_eq!(c.history_depth(), depth + 1);
    assert_eq!(c.undo_label(), Some("Agent task: Rename"));
    let task = agent.companion().task(id).unwrap();
    assert_eq!(task.state, TaskState::Done);
    assert_eq!(task.report.as_ref().unwrap().numbers["steps"], 2);
    // The task is in the agent history of the project.
    assert!(read_history(&c).iter().any(|t| t["text"] == "Rename"));
}

#[test]
fn a_synth_proposal_is_one_a_b_step_with_its_changes() {
    let mut c = two_tracks();
    let mut agent = Agent::new(Roots::default());
    let id = take(&mut agent, &mut c, Level::Suggest);
    let depth = c.history_depth();
    let Answer::Json(added) = call(&mut agent, &mut c, "track_add", json!({ "kind": "midi" }))
    else {
        panic!("track_add");
    };
    let track = added["track"].as_u64().unwrap() as u32;
    let cutoff = |c: &Controller| {
        let instrument = c
            .project()
            .track(TrackId(track))
            .unwrap()
            .instrument
            .clone();
        instrument.unwrap().params[sounder_dsp::synth2::FILTER1 + sounder_dsp::synth2::CUTOFF]
    };
    let write = json!({ "track": track, "patch": { "params": { "Filter 1 cutoff": 700 } } });
    call(&mut agent, &mut c, "synth_patch_write", write);
    let route = json!({ "track": track, "source": "LFO 3", "target": "Filter 1 cutoff" });
    call(&mut agent, &mut c, "mod_route", route);
    assert_eq!(c.history_depth(), depth + 1, "the proposal is one step");
    let changes = &agent.companion().proposal().unwrap().changes;
    assert!(
        changes.iter().any(|l| l.starts_with("Filter 1 cutoff")),
        "{changes:?}"
    );
    assert!(changes.iter().any(|l| l.contains("LFO 3")), "{changes:?}");
    call(
        &mut agent,
        &mut c,
        "task_done",
        json!({ "task": id, "report": "Done" }),
    );
    let companion = agent.companion_mut();
    companion.listen(&mut c, Side::Original).unwrap();
    assert!(
        c.project().track(TrackId(track)).is_none(),
        "A has no new synth"
    );
    companion.listen(&mut c, Side::Proposal).unwrap();
    assert_eq!(cutoff(&c), 700.0, "B has the synth change");
    companion.throw_away(&mut c).unwrap();
    assert_eq!(c.history_depth(), depth);
}

#[test]
fn a_suggest_task_makes_one_proposal_that_the_person_keeps_or_throws_away() {
    for keep in [true, false] {
        let mut c = two_tracks();
        let mut agent = Agent::new(Roots::default());
        let id = take(&mut agent, &mut c, Level::Suggest);
        let depth = c.history_depth();
        rename(&mut agent, &mut c, 1, "First");
        rename(&mut agent, &mut c, 1, "Second");
        assert_eq!(c.history_depth(), depth + 1, "the proposal is one step");
        let commit = call(&mut agent, &mut c, "proposal_commit", json!({ "task": id }));
        assert!(matches!(commit, Answer::Error(_)), "the person decides");
        call(
            &mut agent,
            &mut c,
            "task_done",
            json!({ "task": id, "report": "Done" }),
        );
        let companion = agent.companion_mut();
        companion.listen(&mut c, Side::Original).unwrap();
        assert_eq!(name(&c, 1), "One", "A plays the original");
        companion.listen(&mut c, Side::Proposal).unwrap();
        assert_eq!(name(&c, 1), "Second", "B plays the proposal");
        if keep {
            companion.keep(&mut c).unwrap();
            assert_eq!(name(&c, 1), "Second");
            assert_eq!(c.history_depth(), depth + 1);
        } else {
            companion.throw_away(&mut c).unwrap();
            assert_eq!(name(&c, 1), "One");
            assert_eq!(c.history_depth(), depth);
        }
        assert!(companion.proposal().is_none());
    }
}

#[test]
fn an_agent_edit_waits_while_the_person_listens_to_the_original() {
    let mut c = two_tracks();
    let mut agent = Agent::new(Roots::default());
    take(&mut agent, &mut c, Level::Suggest);
    rename(&mut agent, &mut c, 1, "First");
    agent
        .companion_mut()
        .listen(&mut c, Side::Original)
        .unwrap();
    let answer = rename(&mut agent, &mut c, 1, "Second");
    assert!(
        matches!(answer, Answer::Error(ref e) if e.contains("original (A)")),
        "{answer:?}"
    );
    // Reading is still allowed.
    assert!(matches!(
        call(&mut agent, &mut c, "project_info", json!({})),
        Answer::Json(_)
    ));
}

#[test]
fn stop_undoes_the_edits_and_blocks_the_agent_until_task_next() {
    let mut c = two_tracks();
    let mut agent = Agent::new(Roots::default());
    let id = take(&mut agent, &mut c, Level::Apply);
    let depth = c.history_depth();
    rename(&mut agent, &mut c, 1, "First");
    call(
        &mut agent,
        &mut c,
        "task_progress",
        json!({ "task": id, "text": "Half done" }),
    );
    let text = agent.companion_mut().stop(&mut c, id);
    assert!(text.contains("1 edits"), "{text}");
    assert_eq!(name(&c, 1), "One");
    assert_eq!(c.history_depth(), depth);
    let answer = rename(&mut agent, &mut c, 1, "Again");
    assert!(
        matches!(answer, Answer::Error(ref e) if e.contains("stopped")),
        "{answer:?}"
    );
    let answer = call(
        &mut agent,
        &mut c,
        "task_done",
        json!({ "task": id, "report": "x" }),
    );
    assert!(matches!(answer, Answer::Error(_)));
    call(
        &mut agent,
        &mut c,
        "task_next",
        json!({ "wait_seconds": 0 }),
    );
    agent.tick(&c);
    assert!(matches!(
        rename(&mut agent, &mut c, 1, "Again"),
        Answer::Json(_)
    ));
}

#[test]
fn context_read_gives_the_scope_tracks_and_the_live_values() {
    let mut c = two_tracks();
    let mut agent = Agent::new(Roots::default());
    let id = take(&mut agent, &mut c, Level::ReadOnly);
    let Answer::Json(context) = call(&mut agent, &mut c, "context_read", json!({})) else {
        panic!("a context");
    };
    let tracks = context["tracks"].as_array().unwrap();
    assert_eq!(tracks.len(), 1, "only the track of the scope");
    assert_eq!(tracks[0]["name"], "One");
    assert_eq!(context["now"]["tempo"], 120.0);
    let Answer::Json(list) = call(&mut agent, &mut c, "task_list", json!({})) else {
        panic!("a list");
    };
    assert_eq!(list["tasks"][0]["task"], id);
}

/// The archive gets the project one time for each task, before its first change.
#[test]
fn a_task_keeps_a_version_before_its_first_change() {
    let dir = sounder_test_dir::TestDir::new("task-version");
    let mut c = two_tracks();
    c.use_archive(&dir, false);
    let mut agent = Agent::new(Roots::default());
    let versions = |c: &Controller| c.version_lister(true, true)().versions;
    let id = take(&mut agent, &mut c, Level::ReadOnly);
    rename(&mut agent, &mut c, 1, "X");
    assert!(versions(&c).is_empty());
    let args = json!({ "task": id, "report": "Done." });
    call(&mut agent, &mut c, "task_done", args);

    take(&mut agent, &mut c, Level::Apply);
    call(&mut agent, &mut c, "project_info", json!({}));
    assert!(versions(&c).is_empty());
    let before = c.project_file_text();
    for name in ["A", "B"] {
        rename(&mut agent, &mut c, 1, name);
    }
    let versions = versions(&c);
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].reason(), "Before an agent task");
    let text = crate::project_io::archive::read_version_text(&versions[0].path);
    assert_eq!(text.unwrap(), before);
}
