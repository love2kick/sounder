//! The window tools of the agent and the proposal bar.

use super::*;

/// Quick win of the v5.4 review: `ui_find` also finds the texts of plain labels.
#[test]
fn agent_window_tools_find_plain_labels() {
    use serde_json::json;
    let mut harness = window();
    let Answer::Json(found) = agent_call(&mut harness, "ui_find", json!({ "label": "underruns" }))
    else {
        panic!("ui_find gives JSON");
    };
    assert!(found["count"].as_u64().unwrap() >= 1, "{found}");
}

/// The MCP window tools: find a widget, click it, press keys and drag.
#[test]
fn agent_window_tools_find_click_press_and_drag() {
    use serde_json::json;
    let mut harness = window();
    let Answer::Json(found) = agent_call(&mut harness, "ui_find", json!({ "label": "arrange" }))
    else {
        panic!("ui_find gives JSON");
    };
    assert!(found["count"].as_u64().unwrap() >= 1, "{found}");
    assert_eq!(found["widgets"][0]["label"], "Arrangement");

    let clicked = agent_call(
        &mut harness,
        "ui_click",
        json!({ "target": { "label": "arrangement" } }),
    );
    assert_eq!(clicked, Answer::Json(json!("Clicked `Arrangement`.")));
    assert_eq!(harness.state().view, View::Arrangement);

    agent_call(&mut harness, "ui_key", json!({ "key": "Ctrl+Shift+P" }));
    assert!(harness.state().palette.is_open());
    agent_call(&mut harness, "ui_key", json!({ "key": "Escape" }));
    assert!(!harness.state().palette.is_open());

    harness.state_mut().view = View::Session;
    frames(&mut harness, 2);
    find_in_browser(&mut harness, "EQ");
    let handle = rects_of(&harness, super::super::mixer::DRAG_HINT)[0];
    let to = handle.right_center() + egui::vec2(40.0, 0.0);
    let before = controller(&harness)
        .project()
        .track(TrackId(1))
        .unwrap()
        .devices
        .len();
    agent_call(
        &mut harness,
        "ui_drag",
        json!({ "from": { "label": "EQ" }, "to": { "x": to.x, "y": to.y } }),
    );
    let devices = &controller(&harness)
        .project()
        .track(TrackId(1))
        .unwrap()
        .devices;
    assert_eq!(devices.len(), before + 1);

    // The Settings window has the folders of the agents: the window tools close it.
    agent_call(&mut harness, "ui_key", json!({ "key": "Ctrl+Comma" }));
    assert!(!harness.state().settings.open);

    let missing = agent_call(
        &mut harness,
        "ui_click",
        json!({ "target": { "label": "no such widget" } }),
    );
    assert!(matches!(missing, Answer::Error(text) if text.contains("ui_find")));
}

/// W-031: a proposal shows the bar with A, B, Keep and Throw away. "Keep"
/// keeps the edit as one undo step, "Throw away" removes it.
#[test]
fn the_proposal_bar_listens_keeps_and_throws_away() {
    use crate::mcp::companion::{Level, Scope, Side};
    let mut harness = window();
    let name = |h: &Harness<'static, SounderApp>| controller(h).project().tracks()[0].name.clone();
    let before = name(&harness);
    for keep in [true, false] {
        {
            let app = harness.state_mut();
            let c = app.controller.as_mut().expect("the window runs");
            let companion = app.agents.companion_mut_for_tests();
            let id = companion.ask(c, "Rename", None, Level::Suggest, Scope::project());
            let (reply, answer) = tokio::sync::oneshot::channel();
            companion.task_next(c, 0.0, reply);
            assert!(matches!(answer.blocking_recv(), Ok(Answer::Json(_))));
            let guard = companion.before_call(c, "track_set").unwrap();
            let prints = crate::controller::Fingerprints::of(c.project());
            let depth = c.history_depth();
            c.rename_track(sounder_model::TrackId(1), "Agent name")
                .unwrap();
            c.squash_history(depth, "Agent: track_set");
            companion
                .after_call(c, &guard, &prints, "track_set")
                .unwrap();
            companion
                .done(c, id, "Renamed", serde_json::Map::new(), &[])
                .unwrap();
        }
        frames(&mut harness, 2);
        assert!(shows_text(&harness, "Agent proposal (task"));
        click_label(&mut harness, "A Original");
        assert_eq!(name(&harness), before, "A plays the original");
        assert_eq!(
            harness
                .state()
                .agents
                .companion()
                .proposal()
                .map(|p| p.side),
            Some(Side::Original)
        );
        click_label(&mut harness, "B Proposal");
        assert_eq!(name(&harness), "Agent name");
        if keep {
            click_label(&mut harness, "Keep");
            assert_eq!(name(&harness), "Agent name");
            press_key(&mut harness, Key::Z, Modifiers::COMMAND);
            assert_eq!(name(&harness), before, "the proposal is one undo step");
        } else {
            click_label(&mut harness, "Throw away");
            assert_eq!(name(&harness), before);
        }
        assert!(harness.state().agents.companion().proposal().is_none());
        assert!(!shows_text(&harness, "Agent proposal (task"));
    }
}
