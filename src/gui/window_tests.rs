//! Window tests: the real Sounder window in `egui_kittest`, without an audio
//! device and without a display.
//!
//! A test makes the window with [`window`], then clicks, drags and presses
//! keys like a person, and reads the result from the controller, the window
//! state or the AccessKit tree (widgets by their label). Nothing is written to
//! the home folder: the settings have no file, the autosave is off, and the
//! demo project opens as a template. The browser reads the user presets.
//!
//! Run them with `cargo test window_tests`. See `docs/manual-tests.md` for
//! the manual tests that these tests replace.

use std::collections::VecDeque;

use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sounder_model::ClipId;

use super::*;
use crate::controller::offline_controller;
use crate::mcp::{Answer, Call};

/// The window size of the tests: the size of the plan (1400 × 860 points).
const SIZE: Vec2 = Vec2::new(1400.0, 860.0);

/// The most frames that the tests wait for a worker thread (a scan, an import).
const WAIT_FRAMES: usize = 400;

/// Make the Sounder window for a test with the demo project, in the Session view.
fn window() -> Harness<'static, SounderApp> {
    let mut controller = offline_controller();
    let dir = crate::demo::find_dir().expect("the source tree has the demo");
    controller
        .open_template(&dir.join(crate::demo::PROJECT_FILE), crate::demo::NAME)
        .expect("the demo opens");
    controller.stop_autosave();
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut harness = Harness::builder()
        .with_size(SIZE)
        .with_max_steps(WAIT_FRAMES as u64)
        .allow_missing_glyphs()
        // Two combo boxes have no label yet (see the notes of phase 60 in the plan).
        .with_accessibility_check(false)
        .build_eframe(move |cc| {
            settings::apply_theme(&cc.egui_ctx, saved.theme);
            let mut app = SounderApp::new(controller, SettingsUi::new(saved, None));
            app.view = View::Session;
            app
        });
    frames(&mut harness, 3);
    harness
}

/// Run `count` frames. Each frame first runs the input hook of the app, as
/// `eframe` does.
fn frames(harness: &mut Harness<'static, SounderApp>, count: usize) {
    for _ in 0..count {
        let ctx = harness.ctx.clone();
        let mut input = std::mem::take(harness.input_mut());
        eframe::App::raw_input_hook(harness.state_mut(), &ctx, &mut input);
        *harness.input_mut() = input;
        harness.step();
    }
}

/// Run frames until `done` tells that the window is ready, at most [`WAIT_FRAMES`].
///
/// # Panics
///
/// Panics with `what` if the window is not ready after [`WAIT_FRAMES`] frames.
fn wait_for(
    harness: &mut Harness<'static, SounderApp>,
    what: &str,
    mut done: impl FnMut(&mut Harness<'static, SounderApp>) -> bool,
) {
    for _ in 0..WAIT_FRAMES {
        if done(harness) {
            return;
        }
        frames(harness, 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the window does not show {what}");
}

/// Run one frame for each list of input events, then one more frame for the result.
fn play(harness: &mut Harness<'static, SounderApp>, events: VecDeque<Vec<Event>>) {
    for list in events {
        harness.input_mut().events.extend(list);
        frames(harness, 1);
    }
    frames(harness, 1);
}

/// Click at `pos` with `modifiers`, as a person does (see [`ui_driver::click_events`]).
fn click_at(harness: &mut Harness<'static, SounderApp>, pos: Pos2, modifiers: Modifiers) {
    play(
        harness,
        ui_driver::click_events(pos, PointerButton::Primary, modifiers, 1),
    );
}

/// Press and release `key` with `modifiers`.
fn press_key(harness: &mut Harness<'static, SounderApp>, key: Key, modifiers: Modifiers) {
    play(harness, ui_driver::key_events(key, modifiers));
}

/// Give the rectangles of the AccessKit nodes with exactly the label `label`.
fn rects_of(harness: &Harness<'static, SounderApp>, label: &str) -> Vec<Rect> {
    harness
        .query_all_by_label(label)
        .map(|node| node.rect())
        .collect()
}

/// Give the labels of all AccessKit nodes that start with `prefix`.
fn labels_with(harness: &Harness<'static, SounderApp>, prefix: &str) -> Vec<String> {
    harness
        .query_all_by(|node| node.label().is_some_and(|l| l.starts_with(prefix)))
        .filter_map(|node| node.accesskit_node().label())
        .collect()
}

/// Give the pairs of text rectangles in `nodes` that overlap by more than one point.
fn overlaps(nodes: &[(String, Rect)]) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for (index, (a, ra)) in nodes.iter().enumerate() {
        for (b, rb) in &nodes[index + 1..] {
            let common = ra.intersect(*rb);
            // A text inside the area of another text (a hint in its field) is not an overlap.
            let nested = ra.contains_rect(*rb) || rb.contains_rect(*ra);
            if !nested && common.width() > 1.0 && common.height() > 1.0 {
                found.push((a.clone(), b.clone()));
            }
        }
    }
    found
}

/// Give the screen rectangle of the timeline clip `id` in the Arrangement view.
fn timeline_clip(harness: &Harness<'static, SounderApp>, id: ClipId) -> Rect {
    let controller = controller(harness);
    let tempo = controller.settings().tempo;
    let (track, clip) = controller.project().clip(id).expect("the clip exists");
    harness
        .state()
        .arrangement
        .timeline_rect(track, clip.start(), clip.end(tempo))
        .filter(|rect| rect.is_positive())
        .expect("the clip shows in the view")
}

/// Give the number of clips on the timeline of all tracks.
fn timeline_clip_count(harness: &Harness<'static, SounderApp>) -> usize {
    controller(harness)
        .project()
        .tracks()
        .iter()
        .map(|t| t.clips.len())
        .sum()
}

/// Drag with the primary button from `from` to `to` in steps, as a person does.
fn drag(harness: &mut Harness<'static, SounderApp>, from: Pos2, to: Pos2) {
    play(harness, ui_driver::drag_events(from, to, Modifiers::NONE));
}

/// Type `text` into the widget with the keyboard focus.
fn type_text(harness: &mut Harness<'static, SounderApp>, text: &str) {
    play(
        harness,
        VecDeque::from([vec![Event::Text(text.to_owned())]]),
    );
}

/// Give the painted texts of the last frame inside `area`, as (text, rectangle).
fn texts_in(harness: &Harness<'static, SounderApp>, area: Rect) -> Vec<(String, Rect)> {
    harness
        .output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::epaint::Shape::Text(text) if !text.galley.text().trim().is_empty() => {
                let rect = text.visual_bounding_rect().intersect(clipped.clip_rect);
                Some((text.galley.text().to_owned(), rect))
            }
            _ => None,
        })
        .filter(|(_, rect)| rect.is_positive() && area.intersects(*rect))
        .collect()
}

/// Tell if a painted text in the last frame starts with `prefix`.
fn shows_text(harness: &Harness<'static, SounderApp>, prefix: &str) -> bool {
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    texts_in(harness, all)
        .iter()
        .any(|(text, _)| text.starts_with(prefix))
}

/// Click the AccessKit node with the label that starts with `prefix`.
fn click_label(harness: &mut Harness<'static, SounderApp>, prefix: &str) {
    let label = labels_with(harness, prefix)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("no widget {prefix}"));
    let rect = rects_of(harness, &label)[0];
    click_at(harness, rect.center(), Modifiers::NONE);
}

/// Open the browser section "Samples" and close the sections above it, so
/// that the samples are in the view.
fn open_samples(harness: &mut Harness<'static, SounderApp>) {
    wait_for(harness, "the samples", |h| {
        !labels_with(h, "Samples (").is_empty()
    });
    for prefix in ["Instruments (", "Audio effects (", "Samples ("] {
        click_label(harness, prefix);
    }
}

/// Give the controller of the window.
fn controller<'h>(harness: &'h Harness<'static, SounderApp>) -> &'h Controller {
    harness
        .state()
        .controller
        .as_ref()
        .expect("the window runs")
}

#[test]
fn window_opens_with_the_demo_and_tab_changes_the_view() {
    let mut harness = window();
    assert!(!rects_of(&harness, "Browser").is_empty());
    assert_eq!(harness.state().view, View::Session);
    press_key(&mut harness, Key::Tab, Modifiers::NONE);
    assert_eq!(harness.state().view, View::Arrangement);
}

/// K-002: Tab goes through the three views.
#[test]
#[ignore = "D18, phase 61: the first Tab also gives the keyboard focus to a widget"]
fn tab_goes_through_all_views() {
    let mut harness = window();
    for view in [View::Arrangement, View::Mixer, View::Session] {
        press_key(&mut harness, Key::Tab, Modifiers::NONE);
        assert_eq!(harness.state().view, view);
    }
}

/// K-002 and W-020: F1 opens the help, Ctrl+Shift+P the command palette.
#[test]
fn f1_opens_the_help_and_ctrl_shift_p_the_palette() {
    let mut harness = window();
    press_key(&mut harness, Key::F1, Modifiers::NONE);
    assert!(harness.state().help.open);
    let mut harness = window();
    press_key(&mut harness, Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
    assert!(harness.state().palette.is_open());
}

/// W-016 step 4 and D16: Ctrl+click two clips, Ctrl+D copies both, one Ctrl+Z removes both.
#[test]
fn ctrl_click_selects_two_clips_and_ctrl_d_duplicates_both() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let (a, b) = (ClipId(11), ClipId(15));
    let (rect_a, rect_b) = (timeline_clip(&harness, a), timeline_clip(&harness, b));
    let before = timeline_clip_count(&harness);
    click_at(&mut harness, rect_a.center(), Modifiers::NONE);
    click_at(&mut harness, rect_b.center(), Modifiers::COMMAND);
    assert_eq!(harness.state().arrangement.selected_clips(), [a, b]);
    press_key(&mut harness, Key::D, Modifiers::COMMAND);
    assert_eq!(timeline_clip_count(&harness), before + 2);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    assert_eq!(timeline_clip_count(&harness), before);
}

/// D16: the "Duplicate" button of the Arrangement view copies all selected clips.
#[test]
#[ignore = "D16, phase 61: the button sends `DuplicateClip` for the main clip only"]
fn duplicate_button_duplicates_all_selected_clips() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let (rect_a, rect_b) = (
        timeline_clip(&harness, ClipId(11)),
        timeline_clip(&harness, ClipId(15)),
    );
    let before = timeline_clip_count(&harness);
    click_at(&mut harness, rect_a.center(), Modifiers::NONE);
    click_at(&mut harness, rect_b.center(), Modifiers::COMMAND);
    let button = rects_of(&harness, "Duplicate")[0];
    click_at(&mut harness, button.center(), Modifiers::NONE);
    assert_eq!(timeline_clip_count(&harness), before + 2);
}

/// W-016 step 6 and D2: Ctrl+C and Ctrl+V put a copy after the clicked clip and select it.
#[test]
fn copy_and_paste_puts_the_copy_after_the_clicked_clip() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let id = ClipId(11);
    let rect = timeline_clip(&harness, id);
    let (track, end) = {
        let controller = controller(&harness);
        let (track, clip) = controller
            .project()
            .clip(id)
            .expect("the demo has the clip");
        (track, clip.end(controller.settings().tempo))
    };
    let before = timeline_clip_count(&harness);
    click_at(&mut harness, rect.center(), Modifiers::NONE);
    press_key(&mut harness, Key::C, Modifiers::COMMAND);
    press_key(&mut harness, Key::V, Modifiers::COMMAND);
    assert_eq!(timeline_clip_count(&harness), before + 1);
    let selected = harness.state().arrangement.selected_clips();
    let copy = selected
        .first()
        .and_then(|id| controller(&harness).project().clip(*id))
        .expect("the copy is selected");
    assert_eq!(copy.0, track);
    assert!(
        (copy.1.start() - end).abs() < 1.0,
        "the copy starts at the end of the clip"
    );
    let copy = copy.1.id;
    assert_eq!(harness.state().arrangement.selected_clips(), [copy]);
}

/// W-003 step 3 and D1: drag an effect from the browser to a track header.
#[test]
fn browser_drag_of_an_effect_to_a_track_header_adds_it() {
    let mut harness = window();
    let track = TrackId(1);
    let count = |h: &Harness<'static, SounderApp>| {
        controller(h)
            .project()
            .track(track)
            .map_or(0, |t| t.devices.len())
    };
    let before = count(&harness);
    let from = rects_of(&harness, "EQ")[0].center();
    // The header of the first track: right of its drag handle.
    let handle = rects_of(&harness, "Drag the track to a new position")[0];
    let to = handle.right_center() + egui::vec2(40.0, 0.0);
    drag(&mut harness, from, to);
    assert_eq!(count(&harness), before + 1);
    let devices = &controller(&harness).project().track(track).unwrap().devices;
    assert_eq!(devices.last().map(|d| d.name()), Some("EQ"));
}

/// W-003 step 14: the search shows the number of results, or tags to try.
#[test]
fn browser_search_shows_the_result_count_or_tags() {
    let mut harness = window();
    wait_for(&mut harness, "the samples", |h| {
        !labels_with(h, "Samples (").is_empty()
    });
    press_key(&mut harness, Key::F, Modifiers::COMMAND);
    type_text(&mut harness, "zzzz");
    assert!(shows_text(&harness, "No item for"));
    press_key(&mut harness, Key::A, Modifiers::COMMAND);
    type_text(&mut harness, "kick");
    assert!(shows_text(&harness, "2 results"));
}

/// D17: a click on a browser row selects it, and the line at the bottom says what Enter does.
#[test]
#[ignore = "D17, phase 61: a widget inside `dnd_drag_source` gets no clicks in egui 0.38"]
fn browser_click_selects_a_row() {
    let mut harness = window();
    click_label(&mut harness, "Sampler");
    assert!(shows_text(&harness, "Double-click or Enter"));
}

/// D13: each folder of "Samples" has one header, and a click on it opens it.
#[test]
#[ignore = "D13, phase 61: the group `audio` comes before and after `audio/drums`, and its two headers have the same ID"]
fn browser_sample_folders_have_one_header_each_and_open() {
    let mut harness = window();
    harness.ctx.options_mut(|o| o.warn_on_id_clash = false);
    open_samples(&mut harness);
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    let headers: Vec<(String, Rect)> = texts_in(&harness, all)
        .into_iter()
        .filter(|(text, _)| text.starts_with("audio ("))
        .collect();
    // The demo has 9 files in `audio` and 8 in `audio/drums`.
    assert_eq!(headers.len(), 1, "{headers:?}");
    click_at(&mut harness, headers[0].1.center(), Modifiers::NONE);
    assert!(shows_text(&harness, "bass_sounder_120"));
}
/// D12: no text of the browser is on top of another text.
#[test]
#[ignore = "D12, phase 61: egui paints the ID clash warnings of D13 over the folder names"]
fn browser_samples_show_no_text_over_text() {
    let mut harness = window();
    open_samples(&mut harness);
    let area = harness.state().browser.rect().expect("the browser shows");
    assert_eq!(overlaps(&texts_in(&harness, area)), []);
}

/// W-021: no text is on top of another text in the three views at 1400 × 860 points.
#[test]
fn views_show_no_text_over_text_at_1400_by_860() {
    let mut harness = window();
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    for view in [View::Session, View::Arrangement, View::Mixer] {
        harness.state_mut().view = view;
        frames(&mut harness, 3);
        assert_eq!(overlaps(&texts_in(&harness, all)), [], "{view:?}");
    }
}

/// Run a window tool call of an agent and give its answer.
fn agent_call(
    harness: &mut Harness<'static, SounderApp>,
    tool: &str,
    args: serde_json::Value,
) -> Answer {
    let (reply, mut answer) = tokio::sync::oneshot::channel();
    let serde_json::Value::Object(args) = args else {
        panic!("the input is an object");
    };
    let call = Call {
        tool: tool.to_owned(),
        args,
        client: None,
        reply,
        progress: Default::default(),
    };
    let ctx = harness.ctx.clone();
    ui_driver::start(&ctx, call);
    for _ in 0..WAIT_FRAMES {
        frames(harness, 1);
        if let Ok(answer) = answer.try_recv() {
            return answer;
        }
    }
    panic!("no answer for {tool}");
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
    let handle = rects_of(&harness, "Drag the track to a new position")[0];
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
