//! Window tests: the real Sounder window in `egui_kittest`, without an audio
//! device and without a display.
//!
//! A test makes the window with [`window`], then clicks, drags and presses
//! keys like a person, and reads the result from the controller, the window
//! state or the AccessKit tree (widgets by their label). Nothing is written to
//! the home folder: the settings have no file, the autosave is off, and the
//! demo project opens as a template. The browser reads the user presets.
//!
//! Run them with `cargo test window_tests`.

use std::collections::VecDeque;

use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sounder_engine::InstrumentKind;
use sounder_model::ClipId;
use sounder_modkit::Source;

use super::*;
use crate::controller::offline_controller;
use crate::mcp::{Answer, Call};
use crate::settings::Theme;

mod add_instrument;
mod again;
mod automation_chooser;
mod automation_lanes;
mod browser_walk;
mod candidates;
mod cells;
mod clip_envelope;
mod delay_panel;
mod distortion_panel;
mod draw_lanes;
mod edge_scroll;
mod edge_scroll_notes;
mod eq_panel;
mod grid_play;
mod groups;
mod keys_scale;
mod knob_wheel;
mod line_light;
mod lines;
mod mixer;
mod mixer_width;
mod monitor;
mod names;
mod notes;
mod notes_editor;
mod pad_editor;
mod pad_handles;
mod pad_lights;
mod pad_mutes;
mod pad_names;
mod panel_sizes;
mod pictures;
#[cfg(windows)]
mod plugin_real_window;
#[cfg(any(target_os = "linux", windows))]
mod plugin_windows;
mod record_target;
mod repairs;
mod reverb_panel;
mod settings_tabs;
mod shapers;
mod space;
mod try_sample;
mod try_sound;
mod value_texts;
mod workflow;

/// The window size of the tests: the size of the plan (1400 × 860 points).
const SIZE: Vec2 = Vec2::new(1400.0, 860.0);

/// The most frames that the tests wait for a worker thread (a scan, an import).
const WAIT_FRAMES: usize = 400;

/// The shortest time that the tests wait for a worker thread. Frames with
/// optimized dependencies are fast: 400 frames can end before a render of the
/// unoptimized engine.
const WAIT_TIME: Duration = Duration::from_secs(20);

/// Make the Sounder window for a test with the demo project, in the Session view.
fn window() -> Harness<'static, SounderApp> {
    window_with(|_| {})
}

/// Make the Sounder window like [`window`], with changed settings.
fn window_with(
    change: impl FnOnce(&mut crate::settings::Settings),
) -> Harness<'static, SounderApp> {
    let mut controller = offline_controller();
    let dir = crate::demo::find_dir().expect("the source tree has the demo");
    controller
        .open_template(&dir.join(crate::demo::PROJECT_FILE), crate::demo::NAME)
        .expect("the demo opens");
    controller.stop_autosave();
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    change(&mut saved);
    open_window(controller, saved, View::Session)
}

/// Open the Sounder window for a test with `controller` and the settings `saved`.
fn open_window(
    controller: Controller,
    saved: crate::settings::Settings,
    view: View,
) -> Harness<'static, SounderApp> {
    let builder = Harness::builder().with_size(SIZE);
    build_window(builder, controller, saved, view)
}

/// Open the Sounder window with `builder`, which gives the size and the pixel ratio.
fn build_window(
    builder: egui_kittest::HarnessBuilder<SounderApp>,
    controller: Controller,
    saved: crate::settings::Settings,
    view: View,
) -> Harness<'static, SounderApp> {
    let look = saved.clone();
    let mut harness = builder
        .with_max_steps(WAIT_FRAMES as u64)
        .allow_missing_glyphs()
        .build_eframe(move |cc| {
            settings::apply_interface(&cc.egui_ctx, &saved);
            let mut app = SounderApp::new(controller, SettingsUi::new(saved, None));
            app.view = view;
            app
        });
    // The harness sets its own theme after the build of the app.
    settings::apply_look(&harness.ctx, &look);
    frames(&mut harness, 3);
    harness
}

/// Make the Sounder window for a test with an empty project and two MIDI
/// tracks of the default synth, each with a timeline clip of one bar.
fn midi_window() -> (Harness<'static, SounderApp>, [sounder_model::TrackId; 2]) {
    use crate::controller::{ClipRef, NewTrack};
    let mut controller = offline_controller();
    controller.stop_autosave();
    let mut tracks = Vec::new();
    for _ in 0..2 {
        let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
        let clip = controller
            .insert_timeline_midi_clip(track, 0.0, 3840.0)
            .unwrap();
        controller
            .set_notes(
                ClipRef::Timeline(clip),
                vec![sounder_model::Note::new(0.0, 1920.0, 60, 100)],
                "Notes",
            )
            .unwrap();
        tracks.push(track);
    }
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let harness = open_window(controller, saved, View::Arrangement);
    (harness, [tracks[0], tracks[1]])
}

/// Run frames until the renders of the window end, at most one minute.
fn wait_renders(harness: &mut Harness<'static, SounderApp>) {
    let start = std::time::Instant::now();
    while controller(harness).is_rendering() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "the render hangs"
        );
        frames(harness, 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    frames(harness, 2);
}

/// Click the AccessKit node with exactly the label `label`.
fn click_exact(harness: &mut Harness<'static, SounderApp>, label: &str) {
    let rect = *rects_of(harness, label)
        .first()
        .unwrap_or_else(|| panic!("no widget {label}"));
    click_at(harness, rect.center(), Modifiers::NONE);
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

/// Run frames until `done` tells that the window is ready, at most
/// [`WAIT_FRAMES`] frames or [`WAIT_TIME`], what takes longer.
///
/// # Panics
///
/// Panics with `what` if the window is not ready after that.
fn wait_for(
    harness: &mut Harness<'static, SounderApp>,
    what: &str,
    mut done: impl FnMut(&mut Harness<'static, SounderApp>) -> bool,
) {
    let start = std::time::Instant::now();
    let mut count = 0;
    while count < WAIT_FRAMES || start.elapsed() < WAIT_TIME {
        if done(harness) {
            return;
        }
        frames(harness, 1);
        count += 1;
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

/// Search the browser for `text` (Ctrl+F, then the text).
fn find_in_browser(harness: &mut Harness<'static, SounderApp>, text: &str) {
    press_key(harness, Key::F, Modifiers::COMMAND);
    type_text(harness, text);
    press_key(harness, Key::Escape, Modifiers::NONE);
    frames(harness, 2);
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

/// The "What's new" window fits in the window: its OK button is on the
/// screen, and Escape closes it.
#[test]
fn whats_new_fits_in_the_window_and_escape_closes_it() {
    let mut harness = window();
    harness.state_mut().show_whats_new = true;
    frames(&mut harness, 3);
    let screen = Rect::from_min_size(Pos2::ZERO, SIZE);
    let ok = rects_of(&harness, "OK");
    assert_eq!(ok.len(), 1, "{ok:?}");
    assert!(
        screen.contains_rect(ok[0]),
        "the OK button is at {:?}",
        ok[0]
    );
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    assert!(!harness.state().show_whats_new);
}

/// K-002: Tab goes through the three views.
#[test]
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
    // D70: Escape closes the Help window.
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    assert!(!harness.state().help.open);
    assert!(!harness.state().palette.is_open());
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
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    assert!(
        texts_in(&harness, all)
            .iter()
            .any(|(text, _)| text.ends_with("+ 1 more ▾"))
    );
    // The clip menu of the toolbar has the buttons (phase 76: one toolbar row).
    click_label(&mut harness, "c11 ");
    let button = rects_of(&harness, "Duplicate")[0];
    click_at(&mut harness, button.center(), Modifiers::NONE);
    assert_eq!(timeline_clip_count(&harness), before + 2);
    click_label(&mut harness, "c11 ");
    let button = rects_of(&harness, "Delete")[0];
    click_at(&mut harness, button.center(), Modifiers::NONE);
    assert_eq!(timeline_clip_count(&harness), before);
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
    // The search puts the row of the EQ at the top of the list: in the full
    // list it is the last visible row.
    find_in_browser(&mut harness, "EQ");
    let from = rects_of(&harness, "EQ")[0].center();
    // The header of the first track: right of its drag handle.
    let handle = rects_of(&harness, super::mixer::DRAG_HINT)[0];
    let to = handle.right_center() + egui::vec2(40.0, 0.0);
    drag(&mut harness, from, to);
    assert_eq!(count(&harness), before + 1);
    let devices = &controller(&harness).project().track(track).unwrap().devices;
    assert_eq!(devices.last().map(|d| d.name()).as_deref(), Some("EQ"));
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
    // The demo folder can hold local renders of the demo songs (git-ignored), so the
    // count is at least the two kick samples in git.
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    let count = texts_in(&harness, all).into_iter().find_map(|(text, _)| {
        text.split_once(" results")
            .and_then(|(n, _)| n.parse::<usize>().ok())
    });
    assert!(count.is_some_and(|n| n >= 2), "result count: {count:?}");
}

/// D17: a click on a browser row selects it, and the line at the bottom says what Enter does.
#[test]
fn browser_click_selects_a_row() {
    let mut harness = window();
    click_label(&mut harness, "Sampler");
    assert!(shows_text(&harness, "Double-click or Enter"));
}

/// D13: each folder of "Samples" has one header, and a click on it opens it.
#[test]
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
fn browser_samples_show_no_text_over_text() {
    let mut harness = window();
    open_samples(&mut harness);
    let area = harness.state().browser.rect().expect("the browser shows");
    assert_eq!(overlaps(&texts_in(&harness, area)), []);
    // The folders open: the rows and their kind badges stay apart.
    for prefix in ["audio (", "audio/drums ("] {
        click_label(&mut harness, prefix);
        assert_eq!(overlaps(&texts_in(&harness, area)), [], "{prefix}");
    }
    assert!(shows_text(&harness, "bass_sounder_120"));
    // A selected sample shows its facts at the bottom, apart from the other texts.
    click_label(&mut harness, "bass_sounder_120");
    wait_for(&mut harness, "the facts of the sample", |h| {
        shows_text(h, "Double-click or Enter") && !shows_text(h, "Reading the file")
    });
    frames(&mut harness, 2);
    assert_eq!(overlaps(&texts_in(&harness, area)), []);
}

/// A long file name in the "Recent" list does not make the browser wider.
#[test]
fn a_long_recent_name_does_not_widen_the_browser() {
    let dir = sounder_test_dir::TestDir::new("long-name");
    let file = dir.join(format!("{}.wav", "a very long sample name ".repeat(8)));
    std::fs::write(&file, b"").unwrap();
    let key = format!("sample:{}", file.display());
    let folder = dir.to_path_buf();
    let mut harness = window_with(move |saved| {
        saved.user_folders = vec![folder];
        saved.recent = vec![key];
    });
    let narrow = harness
        .state()
        .browser
        .rect()
        .expect("the browser shows")
        .width();
    wait_for(&mut harness, "the recent list", |h| {
        !labels_with(h, "Recent (").is_empty()
    });
    click_label(&mut harness, "Recent (");
    frames(&mut harness, 3);
    assert!(shows_text(&harness, "a very long sample name"));
    let width = harness
        .state()
        .browser
        .rect()
        .expect("the browser shows")
        .width();
    assert!(width <= narrow + 1.0, "{narrow} -> {width}");
}

/// D14 and D15: an automation lane shows its target, its value, its scale and
/// the value of the point under the pointer. A new volume lane starts at the fader.
#[test]
fn automation_lanes_show_the_target_and_the_values() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    let (track, target, info, point) = {
        let controller = controller(&harness);
        let track = controller
            .project()
            .tracks()
            .iter()
            .find(|t| !t.automation.is_empty())
            .expect("the demo has a lane");
        let lane = &track.automation[0];
        let info = controller
            .target_info(track.id, lane.target)
            .expect("the target exists");
        let point = lane.envelope.points()[0];
        (track.id, lane.target, info, point)
    };
    frames(&mut harness, 3);
    for part in [info.label.part(), &info.label.param] {
        let short: String = part.chars().take(6).collect();
        assert!(shows_text(&harness, &short), "the header names {part}");
    }
    let start_value = controller(&harness)
        .project()
        .track(track)
        .and_then(|t| sounder_model::automation::lane(&t.automation, target))
        .and_then(|l| l.envelope.value_at(0.0, info.scale.holds()))
        .expect("the lane has a value");
    assert!(shows_text(&harness, &info.scale.format(start_value)));
    let [top, _, bottom] = envelope::scale_texts(info.scale);
    assert!(shows_text(&harness, &top) && shows_text(&harness, &bottom));

    // The pointer on a point shows its time and value.
    let at = harness
        .state()
        .arrangement
        .lane_point(track, 0, (point.tick, point.value), info.scale)
        .expect("the lane shows");
    play(
        &mut harness,
        VecDeque::from([vec![Event::PointerMoved(at)]]),
    );
    let time = sounder_core::time::MusicalPosition::from_ticks(
        point.tick,
        controller(&harness).settings().time_signature,
    );
    assert!(
        shows_text(
            &harness,
            &format!("{time} · {}", info.scale.format(point.value))
        ),
        "the label of the point"
    );
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    assert_eq!(overlaps(&texts_in(&harness, all)), []);

    // A new volume lane is a flat line at the fader value.
    let (track, fader) = controller(&harness)
        .project()
        .tracks()
        .iter()
        .find(|t| t.automation.is_empty())
        .map(|t| (t.id, t.channel.volume))
        .expect("the demo has a track without lanes");
    harness
        .state_mut()
        .controller
        .as_mut()
        .expect("the window runs")
        .add_automation_lane(
            sounder_model::AutomationOwner::Track(track),
            sounder_model::AutomationTarget::Volume,
        )
        .expect("the track has a volume");
    frames(&mut harness, 2);
    let volume = controller(&harness)
        .project()
        .track(track)
        .and_then(|t| {
            sounder_model::automation::lane(&t.automation, sounder_model::AutomationTarget::Volume)
        })
        .map(|l| l.envelope.points().to_vec())
        .expect("the lane exists");
    assert_eq!(volume.len(), 1);
    assert_eq!((volume[0].tick, volume[0].value), (0.0, fader));
    assert!(shows_text(&harness, "Volume"));
}

/// L-015: "Map" on an LFO, then a click on the Cutoff knob of a filter makes
/// the knob a target. The knob keeps its value.
#[test]
fn map_mode_of_a_modulator_connects_the_clicked_knob() {
    let mut harness = window();
    let track = controller(&harness)
        .project()
        .tracks()
        .iter()
        .find(|t| !t.is_midi() && t.devices.is_empty())
        .map(|t| t.id)
        .expect("the demo has an audio track without devices");
    let (filter, lfo) = {
        let c = harness
            .state_mut()
            .controller
            .as_mut()
            .expect("the window runs");
        let mut add = |kind| {
            c.insert_device(
                ChannelTarget::Track(track),
                None,
                &crate::controller::DeviceChoice::Builtin(kind),
            )
            .expect("the track takes the device")
        };
        (
            add(sounder_model::DeviceKind::Filter),
            add(sounder_model::DeviceKind::Lfo),
        )
    };
    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Track(track));
    frames(&mut harness, 3);
    let cutoff = controller(&harness)
        .project()
        .device(filter)
        .map(|d| d.params[sounder_dsp::effects::filter::CUTOFF])
        .expect("the filter exists");
    let map = rects_of(&harness, "Map");
    assert_eq!(map.len(), 1, "one modulator box");
    click_at(&mut harness, map[0].center(), Modifiers::NONE);
    assert_eq!(controller(&harness).modulation_mapping(), Some(lfo));
    let knob = rects_of(&harness, "Cutoff")[0];
    click_at(&mut harness, knob.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let c = controller(&harness);
    assert_eq!(c.modulation_mapping(), None, "the map mode ends");
    let model = c.project().device(lfo).expect("the LFO exists");
    assert_eq!(model.modulation.len(), 1);
    assert_eq!(
        model.modulation[0].target,
        sounder_model::AutomationTarget::Device(filter, sounder_dsp::effects::filter::CUTOFF)
    );
    assert_eq!(
        c.project()
            .device(filter)
            .map(|d| d.params[sounder_dsp::effects::filter::CUTOFF]),
        Some(cutoff),
        "the knob keeps its value"
    );
    assert!(
        shows_text(&harness, "Filter: Cutoff"),
        "the target row names the parameter"
    );
    assert!(!shows_text(&harness, "No targets"));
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

/// D18: the Tab key of an agent goes through the views as the Tab of a person does.
#[test]
fn agent_tab_goes_through_all_views() {
    let mut harness = window();
    for view in [View::Arrangement, View::Mixer, View::Session] {
        agent_call(&mut harness, "ui_key", serde_json::json!({ "key": "Tab" }));
        assert_eq!(harness.state().view, view);
    }
}

/// Phase 102: a click on each main tab shows its view. The tabs are one row
/// at the top of the view, with "☰ Browser" and "?" at the right end.
#[test]
fn a_click_on_each_main_tab_shows_its_view() {
    let mut harness = window();
    for (label, view) in [
        ("Arrangement", View::Arrangement),
        ("Mixer", View::Mixer),
        ("Session", View::Session),
    ] {
        click_exact(&mut harness, label);
        assert_eq!(harness.state().view, view, "{label}");
        assert_eq!(harness.state().tabs.extra(), None);
    }
    let tabs: Vec<Rect> = ["Session", "Arrangement", "Mixer"]
        .iter()
        .map(|label| rects_of(&harness, label)[0])
        .collect();
    assert!(tabs.windows(2).all(|pair| pair[0].right() < pair[1].left()));
    assert!(
        tabs.iter()
            .all(|rect| (rect.top() - tabs[0].top()).abs() < 1.0)
    );
    let browser = rects_of(&harness, "☰ Browser")[0];
    let help = rects_of(&harness, "?")[0];
    assert!(tabs[2].right() < browser.left() && browser.right() < help.left());
    let view = harness.state().layout_rects.0;
    assert!(
        (tabs[0].bottom() - view.top()).abs() < 2.0,
        "the tabs join the view: {tabs:?} {view:?}"
    );
}

/// Phase 102: Ctrl+Tab and Ctrl+Shift+Tab go through the tabs, Ctrl+1 to
/// Ctrl+9 go to a tab by number, and Tab still switches the main views.
#[test]
fn ctrl_tab_cycles_the_tabs_and_ctrl_numbers_pick_one() {
    let mut harness = window();
    for view in [View::Arrangement, View::Mixer, View::Session] {
        press_key(&mut harness, Key::Tab, Modifiers::COMMAND);
        assert_eq!(harness.state().view, view);
    }
    press_key(
        &mut harness,
        Key::Tab,
        Modifiers::COMMAND | Modifiers::SHIFT,
    );
    assert_eq!(harness.state().view, View::Mixer);
    press_key(&mut harness, Key::Num2, Modifiers::COMMAND);
    assert_eq!(harness.state().view, View::Arrangement);
    press_key(&mut harness, Key::Num9, Modifiers::COMMAND);
    assert_eq!(harness.state().view, View::Mixer);
    press_key(&mut harness, Key::Num1, Modifiers::COMMAND);
    assert_eq!(harness.state().view, View::Session);
    press_key(&mut harness, Key::Tab, Modifiers::NONE);
    assert_eq!(harness.state().view, View::Arrangement);
    // Alt+4 and Alt+5 have the old keys of the bottom area.
    press_key(&mut harness, Key::Num4, Modifiers::ALT);
    assert_eq!(harness.state().settings.saved().detail_tab, DetailTab::Clip);
    press_key(&mut harness, Key::Num5, Modifiers::ALT);
    assert_eq!(
        harness.state().settings.saved().detail_tab,
        DetailTab::Devices
    );
}

/// Open the clip of the editor as a tab with the "Open as a tab" button of
/// the detail area, and give the tab.
fn open_clip_tab(harness: &mut Harness<'static, SounderApp>, clip: ClipRef) -> ViewTab {
    harness.state_mut().editor.open(clip);
    harness.state_mut().show_detail(DetailTab::Clip);
    frames(harness, 2);
    click_exact(harness, "Open as a tab");
    tabs::clip_tab(clip)
}

/// Phase 102: a clip editor tab opens from the detail area and shows the
/// editor in the central area. The detail area shows the devices then.
/// Ctrl+W and a middle-click close the tab, the main view comes back.
#[test]
fn a_clip_editor_tab_opens_and_closes() {
    let (mut harness, _) = midi_window();
    let tab = open_clip_tab(&mut harness, ClipRef::Timeline(ClipId(1)));
    assert_eq!(harness.state().tabs.extra(), Some(tab));
    assert_eq!(labels_with(&harness, "✎ "), ["✎ MIDI clip"]);
    let editor = harness.state().editor_rect.expect("the editor shows");
    assert!(harness.state().layout_rects.0.contains_rect(editor));
    // The clip tab uses the full window: only the bar of the devices shows.
    assert!(shows_text(&harness, "Devices hidden"));
    harness.state_mut().set_detail_hidden(false);
    frames(&mut harness, 2);
    assert!(shows_text(&harness, "The clip editor is in its tab"));
    // A text field gets Ctrl+W: the tab stays.
    find_in_browser(&mut harness, "x");
    press_key(&mut harness, Key::F, Modifiers::COMMAND);
    press_key(&mut harness, Key::W, Modifiers::COMMAND);
    assert!(harness.state().tabs.contains(tab));
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    click_exact(&mut harness, "✎ MIDI clip");
    press_key(&mut harness, Key::W, Modifiers::COMMAND);
    assert!(!harness.state().tabs.contains(tab));
    assert_eq!(harness.state().tabs.extra(), None);
    assert_eq!(harness.state().view, View::Arrangement);

    let tab = open_clip_tab(&mut harness, ClipRef::Timeline(ClipId(1)));
    let rect = rects_of(&harness, "✎ MIDI clip")[0];
    play(
        &mut harness,
        ui_driver::click_events(rect.center(), PointerButton::Middle, Modifiers::NONE, 1),
    );
    assert!(!harness.state().tabs.contains(tab));
    let tab = open_clip_tab(&mut harness, ClipRef::Timeline(ClipId(1)));
    click_exact(&mut harness, "Close ✎ MIDI clip");
    assert!(!harness.state().tabs.contains(tab));
}

/// Phase 102: a deleted clip closes its tab.
#[test]
fn a_deleted_clip_closes_its_tab() {
    let (mut harness, _) = midi_window();
    let tab = open_clip_tab(&mut harness, ClipRef::Timeline(ClipId(2)));
    harness
        .state_mut()
        .controller
        .as_mut()
        .unwrap()
        .delete_clip(ClipId(2))
        .unwrap();
    frames(&mut harness, 2);
    assert!(!harness.state().tabs.contains(tab));
    assert_eq!(harness.state().view, View::Arrangement);
}

/// Phase 102: a drag moves a tab, and the tab order survives a restart of
/// the window with the saved window layout.
#[test]
fn the_tab_order_survives_a_restart_of_the_window_layout() {
    let mut harness = window();
    let target = ChannelTarget::Master;
    harness.state_mut().devices.show_channel(target);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 2);
    click_exact(&mut harness, "Open as a tab");
    let tab = ViewTab::Devices(target);
    assert_eq!(harness.state().tabs.extra(), Some(tab));
    assert!(shows_text(&harness, "The devices are in their tab"));
    let from = rects_of(&harness, "Master devices")[0].center();
    let to = rects_of(&harness, "Session")[0].left_center() + Vec2::new(6.0, 0.0);
    drag(&mut harness, from, to);
    let order: Vec<ViewTab> = harness.state().tabs.list().collect();
    assert_eq!(
        order,
        [tab, ViewTab::Session, ViewTab::Arrangement, ViewTab::Mixer]
    );
    let saved = harness.state().settings.saved().clone();
    assert_eq!(saved.view_tabs, order);
    let harness = window_with(move |settings| {
        settings.view_tabs = saved.view_tabs;
        settings.view_tabs_project = saved.view_tabs_project;
    });
    assert_eq!(harness.state().tabs.list().collect::<Vec<_>>(), order);
    assert_eq!(harness.state().view, View::Session);
    assert_eq!(harness.state().tabs.extra(), None);
}

/// Phase 102: the tab menu moves and closes tabs, and a tab that an agent
/// opens with the window tools has the agent mark.
#[test]
fn the_tab_menu_moves_and_closes_tabs_and_agent_tabs_have_the_mark() {
    use serde_json::json;
    let mut harness = window();
    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Master);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 2);
    agent_call(
        &mut harness,
        "ui_click",
        json!({ "target": { "label": "Open as a tab" } }),
    );
    let tab = ViewTab::Devices(ChannelTarget::Master);
    assert!(harness.state().tabs.agent_mark(tab));
    let rect = rects_of(&harness, "Master devices")[0];
    play(
        &mut harness,
        ui_driver::click_events(rect.center(), PointerButton::Secondary, Modifiers::NONE, 1),
    );
    click_exact(&mut harness, "Move to the left");
    assert_eq!(harness.state().tabs.list().nth(2), Some(tab));
    assert!(harness.state().tabs.agent_mark(tab));
    click_exact(&mut harness, "Master devices");
    assert!(!harness.state().tabs.agent_mark(tab), "the person saw it");
    let rect = rects_of(&harness, "Session")[0];
    play(
        &mut harness,
        ui_driver::click_events(rect.center(), PointerButton::Secondary, Modifiers::NONE, 1),
    );
    click_exact(&mut harness, "Close other tabs");
    assert!(!harness.state().tabs.contains(tab));
    assert_eq!(harness.state().view, View::Session);
}

/// Phase 102: the agent panel opens as a tab, and Ctrl+Shift+G then goes to it.
#[test]
fn the_agent_panel_opens_as_a_tab() {
    let mut harness = window();
    press_key(&mut harness, Key::G, Modifiers::COMMAND | Modifiers::SHIFT);
    assert!(harness.state().agents.show_panel);
    // The agent panel is above the detail area, which has its own button.
    let rects = rects_of(&harness, "Open as a tab");
    let top = rects
        .iter()
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap();
    click_at(&mut harness, top.center(), Modifiers::NONE);
    assert_eq!(harness.state().tabs.extra(), Some(ViewTab::Agent));
    assert!(!harness.state().agents.show_panel);
    assert!(shows_text(&harness, "Pause agent"));
    press_key(&mut harness, Key::Num1, Modifiers::COMMAND);
    assert_eq!(harness.state().tabs.extra(), None);
    press_key(&mut harness, Key::G, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(harness.state().tabs.extra(), Some(ViewTab::Agent));
}

/// Phase 102: a narrow window makes the tabs narrower, then the "»" menu
/// lists the tabs that do not fit.
#[test]
fn a_narrow_window_puts_the_last_tabs_into_the_overflow_menu() {
    let (mut harness, tracks) = midi_window();
    let state = harness.state_mut();
    for tab in [
        ViewTab::TimelineClip(ClipId(1)),
        ViewTab::TimelineClip(ClipId(2)),
        ViewTab::Devices(ChannelTarget::Track(tracks[0])),
        ViewTab::Devices(ChannelTarget::Track(tracks[1])),
        ViewTab::Devices(ChannelTarget::Master),
        ViewTab::Agent,
    ] {
        state.tabs.open(tab, false);
    }
    harness.set_size(Vec2::new(900.0, 700.0));
    frames(&mut harness, 3);
    assert!(
        rects_of(&harness, "»").len() == 1,
        "the overflow menu shows"
    );
    let shown = harness
        .query_all_by(|node| node.role() == egui::accesskit::Role::Tab)
        .count();
    assert!((3..9).contains(&shown), "{shown} tabs show");
    click_exact(&mut harness, "»");
    click_exact(&mut harness, "Agent");
    assert_eq!(harness.state().tabs.extra(), Some(ViewTab::Agent));
    assert!(
        !rects_of(&harness, "Agent").is_empty(),
        "the active tab shows"
    );
}

/// W-023: the device panel shows the impulse row of a convolution reverb and
/// the measure of an external instrument.
#[test]
fn device_panel_shows_the_impulse_and_the_measure() {
    use crate::controller::{DeviceChoice, InstrumentChoice, NewTrack};
    let mut harness = window();
    let track = {
        let controller = harness.state_mut().controller.as_mut().unwrap();
        let track = controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::External))),
                None,
            )
            .unwrap();
        controller
            .insert_device(
                sounder_engine::ChannelTarget::Track(track),
                None,
                &DeviceChoice::Builtin(sounder_engine::DeviceKind::Convolution),
            )
            .unwrap();
        track
    };
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    frames(&mut harness, 4);
    assert!(shows_text(&harness, "Factory space: Hall"));
    assert!(!rects_of(&harness, "Measure").is_empty());
}

/// W-035: the Wave page of Synth v2 shows the user table and the warps of
/// each oscillator in the panel of the default height, with no text over text.
#[test]
fn the_wave_page_shows_the_tables_and_the_warps() {
    use sounder_core::wave::{FRAME_SIZE, TableData};

    use crate::controller::mods::ModOwner;
    use crate::controller::{InstrumentChoice, NewTrack};
    let mut harness = window();
    let track = {
        let controller = harness.state_mut().controller.as_mut().unwrap();
        let track = controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2))),
                None,
            )
            .unwrap();
        let samples = (0..2 * FRAME_SIZE)
            .map(|n| (n as f32 * 0.01).sin())
            .collect();
        let table = TableData::new("Glass", samples).unwrap();
        controller
            .set_wavetable(ModOwner::Track(track), 0, Some(table))
            .unwrap();
        track
    };
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    synth_panel::set_page(&harness.ctx, track, 9);
    frames(&mut harness, 4);
    assert_eq!(rects_of(&harness, "Import…").len(), 3);
    assert!(shows_text(&harness, "Glass · 2 frames"));
    assert!(shows_text(&harness, "No user table"));
    let depth = rects_of(&harness, "Depth 2");
    assert_eq!(depth.len(), 3);
    // The last row of knobs fits in the window.
    assert!(
        depth.iter().all(|rect| rect.bottom() < SIZE.y - 30.0),
        "{depth:?}"
    );
    let panel = Rect::from_min_max(egui::pos2(0.0, SIZE.y * 0.4), SIZE.to_pos2());
    assert_eq!(overlaps(&texts_in(&harness, panel)), []);
}

/// Give the rectangle with exactly the label `label` that is nearest to `near`.
fn nearest_rect(harness: &Harness<'static, SounderApp>, label: &str, near: Pos2) -> Rect {
    rects_of(harness, label)
        .into_iter()
        .min_by(|a, b| {
            a.center()
                .distance(near)
                .total_cmp(&b.center().distance(near))
        })
        .unwrap_or_else(|| panic!("no widget {label}"))
}

/// W-036: the wavetable editor makes a table from a formula, draws a frame,
/// morphs from a key frame, puts a factory table and draws a remap curve.
/// Each edit is one undo step.
#[test]
fn the_wavetable_editor_draws_morphs_and_undoes() {
    use crate::controller::mods::ModOwner;
    use crate::controller::{InstrumentChoice, NewTrack};
    let mut harness = window();
    let track = harness
        .state_mut()
        .controller
        .as_mut()
        .unwrap()
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2))),
            None,
        )
        .unwrap();
    let owner = ModOwner::Track(track);
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    synth_panel::set_page(&harness.ctx, track, 9);
    frames(&mut harness, 4);
    assert_eq!(rects_of(&harness, "Edit…").len(), 3);
    assert_eq!(rects_of(&harness, "Factory").len(), 3);
    click_exact(&mut harness, "Edit…");
    frames(&mut harness, 2);
    assert_eq!(harness.state().wave_editor.target(), Some((track, 0)));
    let table =
        |h: &Harness<'static, SounderApp>| controller(h).waves(owner).unwrap().tables[0].clone();
    let undo_label =
        |h: &Harness<'static, SounderApp>| controller(h).undo_label().map(str::to_owned);
    // The formula of a new window makes a table of 64 frames.
    click_exact(&mut harness, "New table");
    let formula = table(&harness).expect("the formula makes a table");
    assert_eq!(
        (formula.name.as_str(), formula.frame_count()),
        ("Formula", 64)
    );
    assert_eq!(undo_label(&harness).as_deref(), Some("Wave formula"));
    // A freehand drag on the canvas changes frame 1 in one undo step.
    let line = rects_of(&harness, "Line")[0];
    let draw = nearest_rect(&harness, "Draw", line.center());
    let canvas = egui::pos2(draw.left() + 240.0, draw.bottom() + 90.0);
    drag(
        &mut harness,
        canvas - egui::vec2(120.0, 0.0),
        canvas + egui::vec2(120.0, -50.0),
    );
    let drawn = table(&harness).unwrap();
    assert_ne!(drawn.frame(0), formula.frame(0));
    assert_eq!(drawn.frame(1), formula.frame(1));
    assert_eq!(undo_label(&harness).as_deref(), Some("Draw wave"));
    // Frame 1 as the only key: the morph copies it to all 64 frames.
    click_exact(&mut harness, "Key frame");
    click_exact(&mut harness, "Morph");
    let morphed = table(&harness).unwrap();
    assert_eq!(morphed.frame_count(), 64);
    assert_eq!(morphed.frame(40), drawn.frame(0));
    assert_eq!(undo_label(&harness).as_deref(), Some("Morph frames"));
    // A remap curve: a drag on the empty square adds a point.
    let remap = rects_of(&harness, "Remap curve")[0];
    let square = egui::pos2(remap.left() + 70.0, remap.bottom() + 74.0);
    drag(&mut harness, square, square + egui::vec2(20.0, -30.0));
    assert_eq!(
        controller(&harness).waves(owner).unwrap().remaps[0].len(),
        1
    );
    // The factory menu of the window.
    let key = rects_of(&harness, "Key frame")[0];
    let factory = nearest_rect(&harness, "Factory", key.center());
    click_at(&mut harness, factory.center(), Modifiers::NONE);
    let pwm = nearest_rect(&harness, "PWM", factory.center());
    click_at(&mut harness, pwm.center(), Modifiers::NONE);
    assert_eq!(table(&harness).unwrap().name, "PWM");
    // Undo goes back one edit at a time.
    let c = harness.state_mut().controller.as_mut().unwrap();
    c.undo().unwrap();
    assert_eq!(
        c.waves(owner).unwrap().tables[0].as_deref(),
        Some(&*morphed)
    );
    c.undo().unwrap();
    assert!(c.waves(owner).unwrap().remaps[0].is_empty());
    c.undo().unwrap();
    assert_eq!(c.waves(owner).unwrap().tables[0].as_deref(), Some(&*drawn));
}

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
    let handle = rects_of(&harness, super::mixer::DRAG_HINT)[0];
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

/// Phase 71: a drag in the frame of the overview strip moves the view.
#[test]
fn a_drag_on_the_overview_moves_the_arrangement_view() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let (strip, scroll) = harness.state().arrangement.overview_state();
    assert!(strip.is_positive(), "the overview shows");
    assert_eq!(scroll, 0.0);
    // The frame of the view starts at the left end: press inside it.
    let from = Pos2::new(strip.left() + 30.0, strip.center().y);
    drag(&mut harness, from, from + egui::vec2(150.0, 0.0));
    let (_, scroll) = harness.state().arrangement.overview_state();
    assert!(scroll > 960.0, "the view moved to tick {scroll}");
    assert!(!harness.state().arrangement.follow());
}

/// Phase 71: Alt+Right moves the selected clip by one grid step, Alt+Shift+Left
/// by one bar, and Ctrl+Z takes both nudges back in one step.
#[test]
fn alt_arrow_keys_nudge_the_selected_clip() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let id = ClipId(11);
    let start = |h: &Harness<'static, SounderApp>| {
        controller(h)
            .project()
            .clip(id)
            .expect("the clip exists")
            .1
            .start()
    };
    let before = start(&harness);
    let rect = timeline_clip(&harness, id);
    click_at(&mut harness, rect.center(), Modifiers::NONE);
    press_key(&mut harness, Key::ArrowRight, Modifiers::ALT);
    assert_eq!(
        start(&harness),
        before + 960.0,
        "one quarter note (the snap)"
    );
    press_key(
        &mut harness,
        Key::ArrowRight,
        Modifiers::ALT | Modifiers::SHIFT,
    );
    assert_eq!(start(&harness), before + 960.0 + 3_840.0, "one bar");
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    assert_eq!(start(&harness), before);
}

/// Phase 71: Ctrl+click on the S button of a track solos this track only.
#[test]
fn ctrl_click_on_solo_solos_one_track_only() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let tracks: Vec<TrackId> = controller(&harness)
        .project()
        .tracks()
        .iter()
        .take(3)
        .map(|t| t.id)
        .collect();
    let solo_button = |h: &Harness<'static, SounderApp>, track: TrackId| {
        let row = h
            .state()
            .arrangement
            .timeline_rect(track, 0.0, 1.0)
            .expect("the track shows");
        rects_of(h, "S")
            .into_iter()
            .find(|r| row.y_range().contains(r.center().y) && r.right() <= row.left())
            .expect("the track header has a solo button")
    };
    for track in &tracks[..2] {
        let button = solo_button(&harness, *track);
        click_at(&mut harness, button.center(), Modifiers::NONE);
    }
    let soloed = |h: &Harness<'static, SounderApp>| -> Vec<bool> {
        tracks
            .iter()
            .map(|t| controller(h).project().track(*t).unwrap().channel.solo)
            .collect()
    };
    assert_eq!(soloed(&harness), [true, true, false]);
    let button = solo_button(&harness, tracks[2]);
    click_at(&mut harness, button.center(), Modifiers::COMMAND);
    assert_eq!(soloed(&harness), [false, false, true]);
}

/// Search the browser for a demo sample and give the center of its row.
fn sample_row(harness: &mut Harness<'static, SounderApp>, name: &str) -> Pos2 {
    find_in_browser(harness, name);
    let browser = harness.state().browser.rect().expect("the browser shows");
    let row = |h: &Harness<'static, SounderApp>| {
        rects_of(h, name)
            .into_iter()
            .find(|r| browser.contains(r.center()))
    };
    wait_for(harness, "the sample row", |h| row(h).is_some());
    row(harness).expect("the row shows").center()
}

/// Make the window like [`window`] with the detail area at the height "S":
/// the grid of the demo (3 scenes and 5 free rows) and its "Stop clip" row
/// fit into the Session view with free area under them.
fn short_panel_window() -> Harness<'static, SounderApp> {
    window_with(|s| s.device_panel_height = crate::settings::PANEL_HEIGHTS[0].1)
}

/// Give a point on the free area of the Session view: under the "Stop clip"
/// row of the demo, right of the scene column. Use [`short_panel_window`].
fn free_session_point(harness: &Harness<'static, SounderApp>) -> Pos2 {
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    let stop = texts_in(harness, all)
        .into_iter()
        .find(|(text, _)| text.starts_with("Stop clip"))
        .expect("the Session view shows the stop row")
        .1;
    Pos2::new(stop.right() + 400.0, stop.bottom() + 60.0)
}

/// D56: a sample from the browser lands on the timeline of a track lane at
/// the bar under the pointer, not in a slot.
#[test]
fn a_sample_dropped_on_a_lane_lands_on_the_timeline_at_the_pointer() {
    drop_sample_on_lane(window());
}

/// The same drop with the detail area at the height "L": the Arrangement
/// view shows about two tracks (phase 73 saw "Nothing takes the drop here").
#[test]
fn a_sample_dropped_on_a_lane_lands_with_a_high_detail_area() {
    let high = crate::settings::PANEL_HEIGHTS[2].1;
    drop_sample_on_lane(window_with(|s| s.device_panel_height = high));
}

/// Drag a demo sample from the browser onto a free bar of track 2 in the
/// Arrangement view. Check the drop label and the new clip at that bar.
fn drop_sample_on_lane(mut harness: Harness<'static, SounderApp>) {
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let track = TrackId(2);
    let clips = |h: &Harness<'static, SounderApp>| -> Vec<f64> {
        controller(h)
            .project()
            .track(track)
            .unwrap()
            .clips
            .iter()
            .map(|c| c.start())
            .collect()
    };
    let before = clips(&harness);
    // The first visible bar of track 2 that has no clip.
    let tempo = controller(&harness).settings().tempo;
    let (bar, lane) = (0..32)
        .map(|b| f64::from(b) * 3_840.0)
        .filter(|&tick| {
            controller(&harness)
                .project()
                .track(track)
                .unwrap()
                .clips
                .iter()
                .all(|c| c.end(tempo) <= tick || c.start() >= tick + 3_840.0)
        })
        .find_map(|tick| {
            let rect = harness
                .state()
                .arrangement
                .timeline_rect(track, tick, tick + 960.0)?;
            (rect.is_positive() && rect.width() > 10.0).then_some((tick, rect))
        })
        .expect("track 2 has a free bar in the view");
    let from = sample_row(&mut harness, "perc_crossed_120");
    // Near the start of the bar: the full song shows, so a bar is narrow.
    let to = lane.left_center() + egui::vec2(2.0, 0.0);
    let mut events = ui_driver::drag_events(from, to, Modifiers::NONE);
    let released = |list: &Vec<Event>| {
        list.iter()
            .any(|e| matches!(e, Event::PointerButton { pressed: false, .. }))
    };
    let at = events
        .iter()
        .position(released)
        .expect("a drag has a release");
    let release = events.split_off(at);
    for list in events {
        harness.input_mut().events.extend(list);
        frames(&mut harness, 1);
    }
    // The label next to the pointer tells the place before the drop.
    // The views keep their place during the drag (the info view stays one
    // line): the lane is still under the pointer.
    assert!(
        harness.state().arrangement.timeline.contains(to),
        "the lane moved away from the pointer"
    );
    assert!(
        shows_text(&harness, "Put perc_crossed_120 on 2 Funky beat at bar"),
        "the drop label names the timeline"
    );
    for list in release {
        harness.input_mut().events.extend(list);
        frames(&mut harness, 1);
    }
    wait_for(&mut harness, "the clip", |h| {
        clips(h).len() == before.len() + 1
    });
    let after = clips(&harness);
    assert_eq!(after.len(), before.len() + 1, "{after:?}");
    assert!(after.contains(&bar), "a clip at tick {bar}: {after:?}");
}

/// D57: a sample dropped on the free area of the Session view under the
/// clips makes a new track.
#[test]
fn a_sample_dropped_on_the_free_session_area_makes_a_track() {
    let mut harness = short_panel_window();
    let count = |h: &Harness<'static, SounderApp>| controller(h).project().tracks().len();
    let before = count(&harness);
    let to = free_session_point(&harness);
    let from = sample_row(&mut harness, "perc_crossed_120");
    drag(&mut harness, from, to);
    wait_for(&mut harness, "the new track", |h| count(h) == before + 1);
}

/// D55: the window tools give the visible part of a browser row at the
/// list edge, so a drag by the label of the last row starts.
#[test]
fn agent_drag_of_the_last_visible_browser_row_starts() {
    use serde_json::json;
    let mut harness = short_panel_window();
    open_samples(&mut harness);
    for prefix in ["audio (", "audio/drums ("] {
        click_label(&mut harness, prefix);
    }
    let panel = harness.state().browser.rect().expect("the browser shows");
    // No row is selected: the info box under the list is folded.
    let list_bottom = panel.bottom() - super::browser::FOLDED_FOOTER_HEIGHT;
    let names = [
        "bass_sounder_120",
        "beat_funky_120",
        "drums_main_120",
        "fx_alien_shot",
        "hats_filtered_120",
        "perc_crossed_120",
        "vocal_check_this_out",
        "vocal_count_in",
        "vocal_word_up",
        "clap",
        "crash",
        "hat_closed",
        "hat_open",
        "kick",
        "ride",
        "rim",
        "snare",
    ];
    let mut rows = Vec::new();
    for name in names {
        let Answer::Json(found) = agent_call(&mut harness, "ui_find", json!({ "label": name }))
        else {
            panic!("ui_find gives JSON");
        };
        for widget in found["widgets"].as_array().unwrap() {
            let center = Pos2::new(
                widget["x"].as_f64().unwrap() as f32,
                widget["y"].as_f64().unwrap() as f32,
            );
            let height = widget["height"].as_f64().unwrap() as f32;
            if panel.x_range().contains(center.x) && widget["label"].as_str() == Some(name) {
                rows.push((name, center, height));
            }
        }
    }
    // The press point of each row is on the visible part of the list.
    let (name, center, height) = rows
        .iter()
        .copied()
        .max_by(|a, b| a.1.y.total_cmp(&b.1.y))
        .expect("the list shows rows");
    assert!(
        rows.iter().all(|(_, c, _)| c.y < list_bottom),
        "a row center under the list: {rows:?}, list ends at {list_bottom}"
    );
    assert!(
        center.y + height / 2.0 <= list_bottom + 1.0,
        "{name}: {center:?} {height}"
    );
    let before = controller(&harness).project().tracks().len();
    let to = free_session_point(&harness);
    let answer = agent_call(
        &mut harness,
        "ui_drag",
        json!({ "from": { "label": name }, "to": { "x": to.x, "y": to.y } }),
    );
    assert!(matches!(answer, Answer::Json(_)), "{answer:?}");
    wait_for(&mut harness, "the new track", |h| {
        controller(h).project().tracks().len() == before + 1
    });
}

/// Give the audio clip `id` of the window project.
fn audio_clip(
    harness: &Harness<'static, SounderApp>,
    id: ClipId,
) -> sounder_model::AudioTimelineClip {
    match &controller(harness)
        .project()
        .clip(id)
        .expect("the clip exists")
        .1
        .content
    {
        sounder_model::TimelineContent::Audio(audio) => audio.clone(),
        sounder_model::TimelineContent::Midi(_) => panic!("clip {id} is not an audio clip"),
    }
}

/// W-026: Ctrl+Shift+W shows the labelled panel of the selected audio clip
/// in the Clip tab, with no text over text.
#[test]
fn ctrl_shift_w_shows_the_labelled_panel_of_an_audio_clip() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let id = ClipId(11);
    assert!(
        audio_clip(&harness, id).warp.is_some(),
        "the demo loop has warp"
    );
    let rect = timeline_clip(&harness, id);
    click_at(&mut harness, rect.center(), Modifiers::NONE);
    // The toolbar tells the warp of the clip without a hover.
    assert!(
        shows_text(&harness, "W 120.0"),
        "the toolbar shows the warp"
    );
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 2);
    press_key(&mut harness, Key::W, Modifiers::COMMAND | Modifiers::SHIFT);
    frames(&mut harness, 2);
    for label in ["Warp", "Original", "Mode", "Gain", "Transpose"] {
        assert!(shows_text(&harness, label), "the panel shows {label}");
    }
    assert!(!rects_of(&harness, "Follow the tempo").is_empty());
    assert!(
        !rects_of(&harness, "Snap").is_empty(),
        "the warp view has Snap"
    );
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    assert_eq!(overlaps(&texts_in(&harness, all)), []);
    // The checkbox of the panel turns warp off.
    click_label(&mut harness, "Follow the tempo");
    assert_eq!(audio_clip(&harness, id).warp, None);
}

/// W-026: W turns warp of the selected audio clip off and on when the
/// computer keyboard piano is off. With the piano on, W is a note.
#[test]
fn w_turns_warp_of_the_selected_clip_off_and_on() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let id = ClipId(11);
    let rect = timeline_clip(&harness, id);
    click_at(&mut harness, rect.center(), Modifiers::NONE);
    press_key(&mut harness, Key::W, Modifiers::NONE);
    assert!(audio_clip(&harness, id).warp.is_some(), "the piano plays W");
    press_key(&mut harness, Key::K, Modifiers::COMMAND | Modifiers::SHIFT);
    press_key(&mut harness, Key::W, Modifiers::NONE);
    assert_eq!(audio_clip(&harness, id).warp, None);
    press_key(&mut harness, Key::W, Modifiers::NONE);
    assert!(audio_clip(&harness, id).warp.is_some());
}

/// W-026: the menu of an audio clip has the warp items and Quantize audio,
/// and the hover text tells the warp.
#[test]
fn the_menu_and_the_hover_of_an_audio_clip_tell_the_warp() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let id = ClipId(11);
    let center = timeline_clip(&harness, id).center();
    harness.input_mut().events.push(Event::PointerMoved(center));
    frames(&mut harness, 3);
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    assert!(
        texts_in(&harness, all)
            .iter()
            .any(|(text, _)| text.contains("Warp 120.0 BPM, ")),
        "the hover text tells the warp"
    );
    play(
        &mut harness,
        ui_driver::click_events(center, PointerButton::Secondary, Modifiers::NONE, 1),
    );
    for label in ["Warp off", "Open in the Clip tab", "Quantize audio"] {
        assert!(
            !labels_with(&harness, label).is_empty(),
            "the menu has {label}"
        );
    }
    click_label(&mut harness, "Warp off");
    assert_eq!(audio_clip(&harness, id).warp, None);
}

/// Give the role and the rectangle of each widget of the AccessKit tree
/// that a person clicks or drags.
fn controls(harness: &Harness<'static, SounderApp>) -> Vec<(String, egui::Role, Rect)> {
    use egui::Role;
    harness
        .query_all_by(|node| {
            matches!(
                node.role(),
                Role::Button
                    | Role::CheckBox
                    | Role::Slider
                    | Role::SpinButton
                    | Role::ComboBox
                    | Role::Link
                    | Role::TextInput
            )
        })
        .map(|node| {
            let label = node.accesskit_node().label().unwrap_or_default();
            (label, node.accesskit_node().role(), node.rect())
        })
        .collect()
}

/// Give the rectangle of the top bar of the view (the view tabs and the
/// toolbar rows): the controls there do not scroll.
fn view_bar(harness: &Harness<'static, SounderApp>, rows: f32) -> Rect {
    let (view, _) = harness.state().layout_rects;
    Rect::from_min_max(view.min, egui::pos2(view.right(), view.top() + rows))
}

/// W-027: the transport, the view tabs, the toolbars and the status bar of
/// each view fit a 1400 × 860 window: no control is cut by the window edge.
#[test]
fn the_bars_of_each_view_fit_the_window() {
    let mut harness = window();
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    for view in [View::Session, View::Arrangement, View::Mixer] {
        harness.state_mut().view = view;
        frames(&mut harness, 3);
        // The transport row and the status bar: nothing goes out of the window.
        let transport = Rect::from_min_max(Pos2::ZERO, egui::pos2(SIZE.x, 60.0));
        let status = Rect::from_min_max(egui::pos2(0.0, SIZE.y - 30.0), SIZE.to_pos2());
        for bar in [transport, status, view_bar(&harness, 60.0)] {
            let outside: Vec<_> = controls(&harness)
                .into_iter()
                .filter(|(_, _, rect)| bar.intersects(*rect) && !all.contains_rect(*rect))
                .map(|(label, _, rect)| format!("'{label}' at {rect:?}"))
                .collect();
            assert_eq!(outside, Vec::<String>::new(), "{view:?}");
        }
        assert_eq!(overlaps(&texts_in(&harness, all)), [], "{view:?}");
    }
}

/// W-027: with a clip selected, the toolbar of the Arrangement view is one
/// row at 1400 points: the clip menu and the warp line are next to "Fit".
#[test]
fn the_arrangement_toolbar_is_one_row_with_a_selected_clip() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let rect = timeline_clip(&harness, ClipId(15));
    click_at(&mut harness, rect.center(), Modifiers::NONE);
    let fit = rects_of(&harness, "Fit")[0];
    let menu: Vec<String> = labels_with(&harness, "c15 ")
        .into_iter()
        .filter(|label| label.ends_with('▾'))
        .collect();
    assert_eq!(menu.len(), 1, "the clip menu shows: {menu:?}");
    let menu = rects_of(&harness, &menu[0])[0];
    let warp = labels_with(&harness, "W 120");
    assert!(!warp.is_empty(), "the warp line shows");
    let warp = rects_of(&harness, &warp[0])[0];
    for rect in [menu, warp] {
        assert!(
            (rect.center().y - fit.center().y).abs() < 4.0,
            "{rect:?} {fit:?}"
        );
        assert!(rect.right() <= SIZE.x, "{rect:?}");
    }
}

/// The warp line of a narrow window has a shorter text on the same row, and
/// its hint keeps the mode.
#[test]
fn a_narrow_arrangement_toolbar_keeps_the_warp_line_on_its_row() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    harness
        .state_mut()
        .update_settings(|s| s.show_browser = false);
    frames(&mut harness, 2);
    let rect = timeline_clip(&harness, ClipId(11));
    click_at(&mut harness, rect.center(), Modifiers::NONE);
    assert!(shows_text(&harness, "W 120.0 Beats"));
    for width in [1130.0, 1160.0, 1200.0] {
        harness.set_size(egui::Vec2::new(width, SIZE.y));
        frames(&mut harness, 3);
        let fit = rects_of(&harness, "Fit")[0];
        let label = ["W 120.0 Beats", "W 120.0", "W"]
            .into_iter()
            .find(|label| shows_text(&harness, label))
            .expect("the warp line shows");
        let warp = rects_of(&harness, label)[0];
        assert!(warp.height() < 1.5 * fit.height(), "{width}: {warp:?}");
        let offset = (warp.center().y - fit.center().y).abs();
        assert!(offset < 4.0, "{width}: {warp:?} {fit:?}");
        assert!(warp.right() <= width, "{width}: {warp:?}");
        if width == 1130.0 {
            assert_eq!(label, "W 120.0");
            harness.hover_at(warp.center());
            wait_for(&mut harness, "the hint has the full text", |h| {
                let texts = texts_in(h, Rect::from_min_size(Pos2::ZERO, SIZE));
                texts
                    .iter()
                    .any(|(text, _)| text.starts_with("Warp 120.0 BPM, Beats"))
            });
        }
    }
}

/// W-027: the strips of the mixer fit the view at the heights S and M of
/// the detail area: the faders are at least 120 points high and not cut.
#[test]
fn the_mixer_strips_fit_the_view_with_the_detail_area() {
    let mut harness = window();
    harness.state_mut().view = View::Mixer;
    for height in [240.0, crate::settings::DEFAULT_PANEL_HEIGHT] {
        let ctx = harness.ctx.clone();
        harness.state_mut().set_panel_height(&ctx, height);
        frames(&mut harness, 4);
        let (view, _) = harness.state().layout_rects;
        // The strips scroll to the right: only the top and the bottom must not cut them.
        let cut: Vec<String> = controls(&harness)
            .into_iter()
            .filter(|(_, _, rect)| view.x_range().contains(rect.center().x))
            .filter(|(_, _, rect)| {
                let inside = rect.intersect(view).height() > 1.0;
                inside && (rect.top() < view.top() - 1.0 || rect.bottom() > view.bottom() + 1.0)
            })
            .map(|(label, role, rect)| format!("{role:?} '{label}' at {rect:?}"))
            .collect();
        assert_eq!(cut, Vec::<String>::new(), "{height}");
        let faders: Vec<Rect> = controls(&harness)
            .into_iter()
            .filter(|(_, role, rect)| {
                *role == egui::Role::Slider && rect.height() > rect.width() * 3.0
            })
            .map(|(_, _, rect)| rect)
            .filter(|rect| view.intersects(*rect))
            .collect();
        assert!(!faders.is_empty(), "{height}: the faders show");
        for fader in faders {
            assert!(fader.height() >= 119.0, "{height}: {fader:?}");
            assert!(view.contains_rect(fader), "{height}: {fader:?} in {view:?}");
        }
    }
}

/// W-027: a long device chain scrolls. A click on a device in the chain
/// strip shows its box in the detail area, and a click on a device title
/// folds the box to its title.
#[test]
fn a_long_device_chain_scrolls_to_the_clicked_device_and_folds() {
    use sounder_model::DeviceKind;
    let mut harness = window();
    let track = controller(&harness).project().tracks()[0].id;
    // Another channel shows: a new device of the shown channel scrolls into the view.
    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Master);
    frames(&mut harness, 2);
    {
        let c = harness
            .state_mut()
            .controller
            .as_mut()
            .expect("the window runs");
        for kind in [
            DeviceKind::Eq,
            DeviceKind::Compressor,
            DeviceKind::Delay,
            DeviceKind::Reverb,
            DeviceKind::Lfo,
        ] {
            c.insert_device(
                ChannelTarget::Track(track),
                None,
                &crate::controller::DeviceChoice::Builtin(kind),
            )
            .expect("the track takes the device");
        }
    }
    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 3);
    let (_, detail) = harness.state().layout_rects;
    let maps = rects_of(&harness, "Map");
    assert!(
        maps.iter().all(|rect| !detail.contains_rect(*rect)),
        "the LFO is out of the view before the click: {maps:?}"
    );
    // The chain strip at the top of the chain has a box for each device.
    let strip = texts_in(&harness, detail)
        .into_iter()
        .find(|(text, _)| text.contains("LFO") && text.starts_with('●'))
        .expect("the chain strip shows the LFO");
    click_at(&mut harness, strip.1.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    let map = rects_of(&harness, "Map");
    assert!(
        map.iter().any(|rect| detail.contains_rect(*rect)),
        "the click scrolls the LFO into the view: {map:?} in {detail:?}"
    );
    // A click on the title folds the box: its knobs go away.
    let lfo_title = texts_in(&harness, detail)
        .into_iter()
        .find(|(text, _)| text == "LFO 1")
        .expect("the LFO box has its title");
    click_at(&mut harness, lfo_title.1.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(
        rects_of(&harness, "Map").is_empty(),
        "the folded LFO shows no Map"
    );
}

/// W-027: Escape closes the floating window that opened last, and after a
/// click into another window, that window.
#[test]
fn escape_closes_the_floating_window_with_the_focus() {
    let mut harness = window();
    press_key(&mut harness, Key::F1, Modifiers::NONE);
    harness.state_mut().show_history = true;
    frames(&mut harness, 3);
    assert!(harness.state().help.open && harness.state().show_history);
    // The history opened last: Escape closes it.
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    assert!(!harness.state().show_history);
    assert!(harness.state().help.open);
    // A click outside the floating windows: Escape does not close the Help.
    click_at(&mut harness, egui::pos2(450.0, 400.0), Modifiers::NONE);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    assert!(harness.state().help.open);
    // A click into the Help gives it the focus again.
    let help = shows_text(&harness, "Sounder ");
    assert!(help);
    let version = texts_in(&harness, Rect::from_min_size(Pos2::ZERO, SIZE))
        .into_iter()
        .find(|(text, _)| text.starts_with("Sounder ") && text.contains('.'))
        .expect("the Help shows the version");
    click_at(&mut harness, version.1.center(), Modifiers::NONE);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    assert!(!harness.state().help.open);
}

/// W-027: the Devices tab follows the track of a clicked slot clip when no
/// track is selected, so the Clip tab and the Devices tab show one track.
#[test]
fn the_devices_tab_follows_the_track_of_the_selected_clip() {
    let mut harness = window();
    harness.state_mut().selected_track = None;
    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Master);
    frames(&mut harness, 2);
    let (view, _) = harness.state().layout_rects;
    let slot = texts_in(&harness, view)
        .into_iter()
        .find(|(text, _)| text.starts_with("vocal_count"))
        .expect("the Session view shows the count-in slot");
    click_at(&mut harness, slot.1.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let track = controller(&harness)
        .project()
        .tracks()
        .iter()
        .find(|t| t.name == "Count-in")
        .map(|t| t.id)
        .expect("the demo has the count-in track");
    assert_eq!(harness.state().selected_track, None);
    assert_eq!(
        harness.state().devices.channel(),
        Some(ChannelTarget::Track(track))
    );
}

/// W-027: a toast shows in the view: above the detail area, the info view and the status bar.
#[test]
fn a_toast_shows_above_the_status_bar() {
    let mut harness = window();
    harness.state_mut().add_notice(Notice {
        kind: NoticeKind::Info,
        text: "A test notice with some words".into(),
    });
    frames(&mut harness, 3);
    // The status bar also shows the last message: the toast is the other text.
    let texts: Vec<Rect> = texts_in(&harness, Rect::from_min_size(Pos2::ZERO, SIZE))
        .into_iter()
        .filter(|(text, _)| text.contains("A test notice"))
        .map(|(_, rect)| rect)
        .collect();
    let bottom = harness.state().layout_rects.0.bottom();
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert!(
        texts.iter().any(|rect| rect.bottom() <= bottom),
        "{texts:?} under the view at {bottom}"
    );
}

/// W-027: the browser takes the full height at the left, and its info line
/// is one line until a row is selected: the list gets the room.
#[test]
fn the_browser_list_takes_the_full_height() {
    let harness = window();
    let browser = harness.state().browser.rect().expect("the browser shows");
    assert!(browser.height() > SIZE.y - 140.0, "{browser:?}");
    let line = texts_in(&harness, browser)
        .into_iter()
        .find(|(text, _)| text.starts_with("Select an item"))
        .expect("the info line shows");
    assert!(line.1.height() < 20.0, "one line: {:?}", line.1);
    assert!(line.1.top() > SIZE.y - 120.0, "at the bottom: {:?}", line.1);
}

/// W-027: a change in the Settings window applies at once, without "Apply".
#[test]
fn a_settings_change_applies_at_once() {
    let mut harness = window();
    click_label(&mut harness, "Settings");
    frames(&mut harness, 2);
    assert!(rects_of(&harness, "Apply").is_empty(), "no Apply button");
    click_exact(&mut harness, "Appearance");
    frames(&mut harness, 2);
    click_exact(&mut harness, "Light");
    frames(&mut harness, 2);
    assert_eq!(
        harness.state().settings.saved().theme,
        crate::settings::Theme::Light
    );
    assert_eq!(harness.ctx.theme(), egui::Theme::Light);
    // U-8: the high contrast theme is egui's dark theme with wide lines.
    click_exact(&mut harness, "High contrast");
    frames(&mut harness, 2);
    assert_eq!(
        harness.state().settings.saved().theme,
        crate::settings::Theme::HighContrast
    );
    assert_eq!(
        super::theme::theme_of(&harness.ctx.global_style().visuals),
        crate::settings::Theme::HighContrast
    );
}

/// A-011: Settings → Controllers adds a surface. Without its ports it
/// does not open, and "Test" tells why.
#[test]
fn settings_add_a_controller_without_ports() {
    let mut harness = window();
    click_label(&mut harness, "Settings");
    frames(&mut harness, 2);
    click_exact(&mut harness, "MIDI");
    frames(&mut harness, 2);
    assert!(!rects_of(&harness, "No controllers.").is_empty());
    click_label(&mut harness, "+ Add a controller");
    frames(&mut harness, 2);
    let surfaces = &harness.state().settings.saved().surfaces;
    assert_eq!(surfaces.len(), 1);
    assert_eq!(
        surfaces[0].kind,
        crate::settings::SurfaceKind::MackieControl
    );
    assert!(!rects_of(&harness, "Test").is_empty());
    let controller = harness.state().controller.as_ref().unwrap();
    assert!(controller.surfaces().is_empty(), "no ports, no surface");
}

/// Phase 77: the sampler box has "Loop follows the tempo". A click turns
/// it on with the tempo of the file name.
#[test]
fn the_sampler_turns_loop_follows_the_tempo_on() {
    use crate::controller::{InstrumentChoice, NewTrack};
    let mut harness = window();
    let track = {
        let controller = harness.state_mut().controller.as_mut().unwrap();
        let track = controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Sampler))),
                None,
            )
            .unwrap();
        let buffer = sounder_core::buffer::AudioBuffer::new(48_000, vec![vec![0.0; 96_000]]);
        controller.set_sample_for_test(
            track,
            0,
            sounder_model::SamplerSample::new(
                std::sync::Arc::new(buffer),
                Some("/loops/break_92.wav".into()),
            ),
        );
        track
    };
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    frames(&mut harness, 4);
    click_label(&mut harness, "Loop follows the tempo");
    frames(&mut harness, 2);
    let warp = controller(&harness)
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .and_then(|i| i.sample(0))
        .and_then(|s| s.warp)
        .expect("the sample has warp");
    assert_eq!(warp.tempo, 92.0);
    assert!(shows_text(&harness, "÷2") && shows_text(&harness, "×2"));
}

/// Phase 77: "Envelope" in the Clip tab of a timeline clip shows the clip
/// envelopes under the warp view.
#[test]
fn a_timeline_clip_shows_its_clip_envelopes() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let rect = timeline_clip(&harness, ClipId(11));
    click_at(&mut harness, rect.center(), Modifiers::NONE);
    press_key(&mut harness, Key::W, Modifiers::COMMAND | Modifiers::SHIFT);
    frames(&mut harness, 2);
    assert!(!shows_text(&harness, "Clip envelope"));
    click_label(&mut harness, "Envelope");
    frames(&mut harness, 2);
    assert!(
        shows_text(&harness, "Clip envelope"),
        "the envelope editor shows"
    );
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    assert_eq!(overlaps(&texts_in(&harness, all)), []);
}

/// Phase 77: a scene with a tempo and a time signature shows them on its button.
#[test]
fn a_scene_button_shows_its_tempo_and_meter() {
    let mut harness = window();
    {
        let controller = harness.state_mut().controller.as_mut().unwrap();
        controller.set_scene_tempo(0, Some(128.0)).unwrap();
        controller
            .set_scene_signature(0, sounder_core::time::TimeSignature::new(3, 4))
            .unwrap();
    }
    frames(&mut harness, 2);
    let labels = labels_with(&harness, "1 ");
    assert!(
        labels.iter().any(|l| l.starts_with("1 128 3/4 · ")),
        "{labels:?}"
    );
}

/// D71: a press on a drum pad plays it with the velocity of the press height, and the
/// release ends the note.
#[test]
fn a_press_on_a_drum_pad_plays_it_and_the_release_ends_it() {
    use crate::controller::{InstrumentChoice, NewTrack};
    let mut harness = window();
    let track = {
        let controller = harness.state_mut().controller.as_mut().unwrap();
        controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Drums))),
                None,
            )
            .unwrap()
    };
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    frames(&mut harness, 4);
    let rect = super::drums::pad_rect(&harness.ctx, track, 0).expect("the pads show");
    harness
        .state_mut()
        .controller
        .as_mut()
        .unwrap()
        .sent
        .clear();
    // A press near the top of the pad, then the release in a later frame.
    let pos = Pos2::new(rect.center().x, rect.top() + 2.0);
    let press = vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
    ];
    let release = vec![Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    }];
    play(&mut harness, VecDeque::from([press, Vec::new(), release]));
    let pads: Vec<String> = controller(&harness)
        .sent
        .iter()
        .filter(|c| c.starts_with("PadNote"))
        .cloned()
        .collect();
    assert_eq!(pads.len(), 2, "{pads:?}");
    let velocity = |c: &str| -> u8 {
        c.trim_end_matches(')')
            .rsplit(", ")
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    assert!(velocity(&pads[0]) >= 120, "{pads:?}");
    assert_eq!(velocity(&pads[1]), 0, "{pads:?}");
}

/// D73: a drag of a warp marker moves it to the place of the release.
#[test]
fn a_drag_of_a_warp_marker_moves_it() {
    use crate::browser::BrowserItem;
    use crate::controller::Place;
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    // The audio of the opened demo waits for an output: import a new loop instead.
    let track = TrackId(2);
    let file = crate::demo::find_dir()
        .unwrap()
        .join("audio/drums_main_120.wav");
    let tick = 3_840.0 * 40.0;
    harness
        .state_mut()
        .controller
        .as_mut()
        .unwrap()
        .use_item(&BrowserItem::Sample(file), Place::Timeline(track, tick))
        .unwrap();
    let find = |h: &Harness<'static, SounderApp>| {
        controller(h)
            .project()
            .track(track)
            .unwrap()
            .clips
            .iter()
            .find(|c| c.start() == tick)
            .map(|c| c.id)
    };
    let mut id = None;
    wait_for(&mut harness, "the audio of the new clip", |h| {
        id = find(h);
        id.is_some_and(|id| {
            let c = h.state_mut().controller.as_mut().unwrap();
            c.add_warp_marker(id, 48_000).is_ok()
        })
    });
    let id = id.unwrap();
    harness.state_mut().editor.open(ClipRef::Timeline(id));
    harness.state_mut().show_detail(DetailTab::Clip);
    frames(&mut harness, 3);
    // Snap off: the marker lands at the pointer.
    click_label(&mut harness, "Snap");
    let before = audio_clip(&harness, id).markers[0].tick;
    let handle = harness
        .ctx
        .data(|d| d.get_temp::<Vec<Rect>>(egui::Id::unique("warp-marker-handles")))
        .and_then(|rects| rects.first().copied())
        .expect("the warp view shows the marker");
    drag(
        &mut harness,
        handle.center(),
        handle.center() + Vec2::new(100.0, 0.0),
    );
    let after = audio_clip(&harness, id).markers[0].tick;
    assert!(
        after > before + 1.0,
        "the marker stayed at {before}, now {after}"
    );
}

/// Measure the frames of a big project (phase 83): the Arrangement still,
/// scrolled and zoomed, and the Session grid. Run with
/// `SOUNDER_STRESS=<project file> cargo test --release -p sounder big_project_frames -- --ignored --nocapture`.
#[test]
#[ignore = "a measure, not a check"]
fn big_project_frames() {
    use std::time::Instant;
    let Some(path) = std::env::var_os("SOUNDER_STRESS").map(std::path::PathBuf::from) else {
        return;
    };
    let mut controller = offline_controller();
    controller.open_project(&path).expect("the project opens");
    controller.stop_autosave();
    controller.start_waiting_imports(48_000);
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut harness = Harness::builder()
        .with_size(SIZE)
        .with_max_steps(WAIT_FRAMES as u64)
        .allow_missing_glyphs()
        .with_accessibility_check(false)
        .build_eframe(move |cc| {
            settings::apply_theme(&cc.egui_ctx, saved.theme);
            settings::apply_interface(&cc.egui_ctx, &saved);
            let mut app = SounderApp::new(controller, SettingsUi::new(saved, None));
            app.view = View::Arrangement;
            app
        });
    // Wait for the audio, the warp renders and the overviews.
    for _ in 0..600 {
        frames(&mut harness, 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    let measure = |harness: &mut Harness<'static, SounderApp>,
                   name: &str,
                   change: &dyn Fn(&mut SounderApp, usize)| {
        let mut times = Vec::new();
        for frame in 0..60 {
            change(harness.state_mut(), frame);
            let t = Instant::now();
            frames(harness, 1);
            times.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        let mean = times.iter().sum::<f64>() / times.len() as f64;
        println!(
            "{name}: mean {mean:.2} ms, median {:.2}, p95 {:.2}, max {:.2}",
            times[times.len() / 2],
            times[times.len() * 95 / 100],
            times[times.len() - 1]
        );
    };
    // Fit the song in the view: all clips of the rows in view show.
    // The audio tracks are the second half: scroll them into view.
    harness.state_mut().arrangement.zoom = 4.0;
    harness.state_mut().arrangement.track_scroll = 1_792.0;
    for _ in 0..200 {
        frames(&mut harness, 1);
        std::thread::sleep(Duration::from_millis(5));
    }
    measure(&mut harness, "arrangement still", &|_, _| {});
    measure(&mut harness, "arrangement scroll", &|app, frame| {
        app.arrangement.scroll = (frame % 30) as f64 * 240.0;
    });
    measure(&mut harness, "arrangement track scroll", &|app, frame| {
        app.arrangement.track_scroll = 1_792.0 + (frame % 30) as f32 * 7.0;
    });
    measure(&mut harness, "arrangement zoom", &|app, frame| {
        app.arrangement.zoom = 4.0 * 1.1_f32.powi((frame % 16) as i32 - 8);
    });
    harness.state_mut().view = View::Session;
    frames(&mut harness, 3);
    measure(&mut harness, "session still", &|_, _| {});
}

/// Give the controller of the window to change it like an agent does.
fn controller_mut<'h>(harness: &'h mut Harness<'static, SounderApp>) -> &'h mut Controller {
    harness
        .state_mut()
        .controller
        .as_mut()
        .expect("the window runs")
}

/// W-030 step 2: a new track (here from an agent) selects itself, its device
/// panel shows, and the computer keyboard plays it. Pinned keys stay on their
/// track. No track is armed by the selection (phase 130).
#[test]
fn a_new_track_selects_itself_and_gets_the_keys() {
    use crate::controller::{InstrumentChoice, NewTrack};
    use sounder_model::InstrumentKind;
    let mut harness = window();
    let tracks = controller(&harness).project().tracks();
    let chords = tracks.iter().find(|t| t.is_midi()).unwrap().id;
    controller_mut(&mut harness)
        .set_armed(chords, true)
        .expect("the track arms");
    let armed = controller(&harness).armed_track();
    assert_eq!(armed, Some(chords));
    let drums = Some(InstrumentChoice::Builtin(InstrumentKind::Drums));
    let first = controller_mut(&mut harness)
        .add_track(NewTrack::Midi(drums), None)
        .expect("the track comes");
    frames(&mut harness, 2);
    assert_eq!(harness.state().selected_track, Some(first));
    assert_eq!(
        harness.state().devices.channel(),
        Some(ChannelTarget::Track(first))
    );
    assert_eq!(controller(&harness).keys_track(), Some(first));
    // The pad grid of the drum machine shows at once.
    assert!(!rects_of(&harness, "Note repeat 1/16").is_empty() || shows_text(&harness, "1 · "));

    let synth = Some(InstrumentChoice::Builtin(InstrumentKind::Synth2));
    let second = controller_mut(&mut harness)
        .add_track(NewTrack::Midi(synth), None)
        .expect("the track comes");
    // The Session view scrolls to the new track in a few frames.
    frames(&mut harness, 6);
    assert_eq!(harness.state().selected_track, Some(second));
    assert_eq!(controller(&harness).keys_track(), Some(second));
    // A click on the header of a MIDI track gives it the keys, unless they are pinned.
    let header = |h: &Harness<'static, SounderApp>, id: TrackId| {
        let model = controller(h).project().track(id).unwrap();
        let name = format!("{} {}", model.id, model.name);
        let (view, _) = h.state().layout_rects;
        texts_in(h, view)
            .into_iter()
            .find(|(text, _)| *text == name)
            .map(|(_, rect)| rect.center())
            .expect("the header shows")
    };
    toggle_pin(&mut harness);
    // The armed track of the user plays too, and the status bar tells it.
    let keys = format!("Keys: C3 · vel 100 → {second} Synth 1 + 1 armed (pinned)");
    assert!(shows_text(&harness, &keys));
    let at = header(&harness, first);
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(harness.state().selected_track, Some(first));
    assert_eq!(
        controller(&harness).keys_track(),
        Some(second),
        "pinned keys stay on their track"
    );
    toggle_pin(&mut harness);
    assert_eq!(
        controller(&harness).keys_track(),
        Some(first),
        "free keys go to the selected track"
    );
    let at = header(&harness, second);
    click_at(&mut harness, at, Modifiers::NONE);
    let at = header(&harness, first);
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).keys_track(), Some(first));
    assert_eq!(controller(&harness).armed_track(), armed, "no arm changes");
}

/// Click "Pin the keys to this track" in the menu of "Keys" in the status bar.
fn toggle_pin(harness: &mut Harness<'static, SounderApp>) {
    let label = labels_with(harness, "Keys: ").remove(0);
    let at = rects_of(harness, &label)[0].center();
    play(
        harness,
        ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1),
    );
    frames(harness, 2);
    click_label(harness, "Pin the keys");
    frames(harness, 2);
}

/// Move the pointer to `at` with no button.
fn hover(harness: &mut Harness<'static, SounderApp>, at: Pos2) {
    play(harness, VecDeque::from([vec![Event::PointerMoved(at)]]));
    frames(harness, 2);
}

/// Phase 130, R-2: the selection of a MIDI track arms nothing. Phase 149: a recording
/// into a cell of another track needs no arm and does not move the keys track.
#[test]
fn a_selection_arms_nothing_and_a_cell_records_without_the_arm() {
    let (mut harness, [first, second]) = midi_window();
    harness.state_mut().view = View::Session;
    controller_mut(&mut harness).add_scenes_until(2);
    frames(&mut harness, 2);
    let name = |h: &Harness<'static, SounderApp>, id: TrackId| {
        let (view, _) = h.state().layout_rects;
        let text = format!("{id} {}", controller(h).project().track(id).unwrap().name);
        let mut found = texts_in(h, view).into_iter();
        let found = found.find(|(t, _)| *t == text);
        found.expect("the header shows").1.center()
    };
    for track in [first, second] {
        let at = name(&harness, track);
        click_at(&mut harness, at, Modifiers::NONE);
        frames(&mut harness, 2);
        assert_eq!(controller(&harness).keys_track(), Some(track));
        assert_eq!(controller(&harness).armed_track(), None);
    }

    // The keys are on the second track, the first track records.
    let slot = harness.state().session.slot_rect((first, 0)).unwrap();
    click_at(
        &mut harness,
        slot.left_center() + Vec2::new(40.0, 0.0),
        Modifiers::NONE,
    );
    controller_mut(&mut harness).sent.clear();
    press_key(&mut harness, Key::R, Modifiers::COMMAND);
    frames(&mut harness, 2);
    let sent = controller(&harness).sent.join("\n");
    assert!(
        sent.contains(&format!("RecordLine {{ track: {first:?}, scene: 0")),
        "{sent}"
    );
    assert!(!sent.contains("SetArmed"));
    assert_eq!(controller(&harness).armed_track(), None);
    assert_eq!(controller(&harness).keys_track(), Some(second));
}

/// Phase 130, R-4 and phase 149: the slot menu starts the overdub into one clip. Only then
/// the clip shows "●", in all themes, and a click on it ends the overdub. Nothing moves.
#[test]
fn the_overdub_of_a_clip_shows_its_mark_only_while_it_runs() {
    let (mut harness, [first, second]) = midi_window();
    harness.state_mut().view = View::Session;
    let c = controller_mut(&mut harness);
    c.add_scene("one");
    c.insert_midi_clip(first, 0, Some(1)).unwrap();
    frames(&mut harness, 2);
    let mark = "● Overdub clip";
    let slot = harness.state().session.slot_rect((first, 0)).unwrap();
    let from_menu = |harness: &mut Harness<'static, SounderApp>, item: &str| {
        play(
            harness,
            ui_driver::click_events(slot.center(), PointerButton::Secondary, Modifiers::NONE, 1),
        );
        frames(harness, 2);
        // The transport bar has a "● Overdub" too: the menu item is under it.
        let named = |label: String| label.starts_with(item) && !label.ends_with("clip");
        let nodes = harness.query_all_by(|node| node.label().is_some_and(named));
        let rects = nodes.map(|node| node.rect());
        let rect = rects.max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
        click_at(harness, rect.center(), Modifiers::NONE);
        frames(harness, 2);
    };
    for theme in [
        crate::settings::Theme::Dark,
        crate::settings::Theme::Light,
        crate::settings::Theme::HighContrast,
    ] {
        settings::apply_theme(&harness.ctx, theme);
        frames(&mut harness, 2);
        let slot = harness.state().session.slot_rect((first, 0)).unwrap();
        hover(&mut harness, slot.center());
        assert!(rects_of(&harness, mark).is_empty(), "no mark on a hover");
        harness.state_mut().keyboard.enabled = false;
        from_menu(&mut harness, "● Overdub");
        assert!(harness.state().keyboard.enabled, "the keys play the notes");
        assert_eq!(controller(&harness).clip_overdub(), Some((first, 0)));
        assert_eq!(controller(&harness).armed_track(), None);
        assert_eq!(controller(&harness).keys_track(), Some(second));
        assert!(shows_text(
            &harness,
            &format!("Keys: C3 · vel 100 → {first} ")
        ));
        hover(&mut harness, Pos2::new(2.0, 2.0));
        let rect = rects_of(&harness, mark)[0];
        assert!(slot.contains_rect(rect));
        let now = harness.state().session.slot_rect((first, 0));
        assert_eq!(now, Some(slot), "no control moves");
        click_at(&mut harness, rect.center(), Modifiers::NONE);
        frames(&mut harness, 2);
        assert_eq!(controller(&harness).clip_overdub(), None);
        assert!(rects_of(&harness, mark).is_empty());
    }
    from_menu(&mut harness, "● Overdub");
    from_menu(&mut harness, "End the overdub");
    assert_eq!(controller(&harness).clip_overdub(), None);
}

/// Click the button with exactly the label `label`.
fn click_button(harness: &mut Harness<'static, SounderApp>, label: &str) {
    let rect = harness
        .query_all_by(|node| {
            node.label().as_deref() == Some(label) && node.role() == egui::accesskit::Role::Button
        })
        .map(|node| node.rect())
        .next()
        .unwrap_or_else(|| panic!("no button {label}"));
    click_at(harness, rect.center(), Modifiers::NONE);
}

/// W-030: the Session grid scrolls to the selected track. The selected header
/// is in the view at 1400 points, also for the last track.
#[test]
fn the_session_grid_scrolls_to_the_selected_track() {
    let mut harness = window();
    let last = controller(&harness)
        .project()
        .tracks()
        .last()
        .map(|t| (t.id, format!("{} {}", t.id, t.name)))
        .expect("the demo has tracks");
    let header_in_view = |h: &Harness<'static, SounderApp>| {
        let (view, _) = h.state().layout_rects;
        texts_in(h, view)
            .iter()
            .any(|(text, rect)| *text == last.1 && view.contains_rect(*rect))
    };
    assert!(
        !header_in_view(&harness),
        "the last track is right of the view at the start"
    );
    harness.state_mut().select_track(last.0);
    frames(&mut harness, 4);
    assert!(header_in_view(&harness), "the grid scrolls to {}", last.1);
}

/// W-030 step 4: with no open clip, the Clip tab shows a clip of the selected track.
#[test]
fn the_clip_tab_shows_a_clip_of_the_selected_track() {
    let mut harness = window();
    assert!(harness.state().editor.clip().is_none());
    let track = controller(&harness)
        .project()
        .tracks()
        .iter()
        .find(|t| t.slots.iter().any(Option::is_some))
        .map(|t| t.id)
        .expect("the demo has a track with a slot clip");
    harness.state_mut().select_track(track);
    harness.state_mut().show_detail(DetailTab::Clip);
    frames(&mut harness, 2);
    let clip = harness.state().editor.clip().expect("the tab opens a clip");
    assert!(
        matches!(clip, ClipRef::Slot(t, _) if t == track),
        "{clip:?}"
    );
    assert!(!shows_text(&harness, "No clip."));
}

/// W-030 step 5: with Follow on, a stop (a jump of the stopped play head)
/// scrolls the Arrangement view to the play head, and "Fit" shows bar 1.
#[test]
fn a_stop_with_follow_and_fit_show_the_start() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    harness.state_mut().arrangement.scroll = 200_000.0;
    // The play head stopped at 0 after it was somewhere else.
    harness.state_mut().arrangement.last_position = 50_000.0;
    frames(&mut harness, 2);
    assert!(
        harness.state().arrangement.scroll < 1.0,
        "the view follows the stop: {}",
        harness.state().arrangement.scroll
    );
    // "Fit" from a scrolled view (Follow is off after a zoom) shows bar 1.
    harness.state_mut().arrangement.scroll = 200_000.0;
    frames(&mut harness, 1);
    click_button(&mut harness, "Fit");
    frames(&mut harness, 2);
    assert_eq!(harness.state().arrangement.scroll, 0.0);
}

/// W-030 step 7: "To the arrangement, at the play head" in the scene menu
/// puts the clips of the scene on the timeline, and one Ctrl+Z takes them back.
#[test]
fn the_scene_menu_copies_its_clips_to_the_arrangement() {
    let mut harness = window();
    let (view, _) = harness.state().layout_rects;
    let scene = controller(&harness).project().scenes()[0].name.clone();
    let button = texts_in(&harness, view)
        .into_iter()
        .find(|(text, _)| text.ends_with(&scene))
        .expect("the Session view shows the first scene");
    let slots = controller(&harness)
        .project()
        .tracks()
        .iter()
        .filter(|t| t.slots.first().is_some_and(Option::is_some))
        .count();
    let before = timeline_clip_count(&harness);
    play(
        &mut harness,
        ui_driver::click_events(
            button.1.center(),
            PointerButton::Secondary,
            Modifiers::NONE,
            1,
        ),
    );
    click_label(&mut harness, "To the arrangement, at the play head");
    frames(&mut harness, 2);
    // The copies start at the play head (bar 1) and replace the clips there.
    let at_start = controller(&harness)
        .project()
        .tracks()
        .iter()
        .filter(|t| t.slots.first().is_some_and(Option::is_some))
        .filter(|t| {
            t.clips
                .iter()
                .any(|c| c.start() == 0.0 && c.name == t.slots[0].as_ref().unwrap().name)
        })
        .count();
    assert_eq!(at_start, slots);
    assert!(shows_text(
        &harness,
        &format!("Line \"{scene}\" is in the arrangement: {slots} clips")
    ));
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(timeline_clip_count(&harness), before);
}

/// W-030 step 8: "Export" writes the file of the project name in the project
/// folder without a file dialog, and "Show in folder" comes after it.
#[test]
fn export_writes_the_default_file_in_the_project_folder() {
    // A small project and a short bar: a bar of the demo takes 7 seconds in the
    // debug build, and more than `WAIT_TIME` while all other tests run.
    let (mut harness, _) = midi_window();
    controller_mut(&mut harness).set_tempo(480.0);
    let folder = sounder_test_dir::TestDir::new("export-test");
    let project = folder.join("beat.sounder");
    controller_mut(&mut harness)
        .save_project(Some(project.clone()))
        .expect("the project saves");
    {
        let form = &mut harness.state_mut().file.export;
        form.open = true;
        form.range = file::RangeChoice::Bars;
        form.bars = (1, 1);
        form.tail_seconds = 0.0;
    }
    frames(&mut harness, 2);
    assert!(shows_text(&harness, "File: beat.wav"));
    // P-1: the window tells the thread count of the export.
    let threads = crate::controller::threads_text(crate::project_io::export_threads());
    assert!(shows_text(&harness, &format!("The export uses {threads}.")));
    click_button(&mut harness, "Export");
    wait_for(&mut harness, "the finished export", |h| {
        controller(h).last_export_file().is_some()
    });
    frames(&mut harness, 2);
    assert!(folder.join("beat.wav").is_file());
    assert!(!rects_of(&harness, "Show in folder").is_empty());
}

/// P-2: the plugin scan runs in the background, and the status bar shows it.
#[cfg(unix)]
#[test]
fn the_status_bar_shows_the_plugin_scan() {
    use std::os::unix::fs::PermissionsExt;

    let mut harness = window();
    let dir = sounder_test_dir::TestDir::new("scan-bar");
    let plugins = dir.join("plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::write(plugins.join("slow.clap"), "x").unwrap();
    let program = dir.join("slow-scan.sh");
    std::fs::write(&program, "#!/bin/sh\nsleep 1\necho 'Ok([])'\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let live = controller_mut(&mut harness);
    live.set_plugin_scan_source(
        vec![plugins],
        sounder_plugin::catalog::Scanner::Isolated {
            program,
            timeout: Duration::from_secs(10),
        },
    );
    live.start_scan(crate::controller::Rescan::Changed);
    wait_for(&mut harness, "the scan progress", |h| {
        shows_text(h, "Plugins: 0 of 1 scanned")
    });
    wait_for(&mut harness, "the end of the scan", |h| {
        !controller(h).plugin_scan_running()
    });
    frames(&mut harness, 2);
    assert!(!shows_text(&harness, "Plugins: "));
}

/// W-030: a mixer strip has no remove button. The track menu deletes the
/// track, and Ctrl+Z brings it back.
#[test]
fn the_mixer_strip_has_no_remove_button_and_the_menu_deletes() {
    let mut harness = window();
    harness.state_mut().view = View::Mixer;
    frames(&mut harness, 3);
    assert!(rects_of(&harness, "Remove").is_empty());
    let count = controller(&harness).project().tracks().len();
    let (view, _) = harness.state().layout_rects;
    let first = &controller(&harness).project().tracks()[0];
    let name = format!("{} {}", first.id, first.name);
    let strip = texts_in(&harness, view)
        .into_iter()
        .find(|(text, _)| *text == name)
        .expect("the mixer shows the first strip");
    play(
        &mut harness,
        ui_driver::click_events(
            strip.1.center(),
            PointerButton::Secondary,
            Modifiers::NONE,
            1,
        ),
    );
    click_label(&mut harness, "Delete the track");
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).project().tracks().len(), count - 1);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).project().tracks().len(), count);
}

/// W-030: a device that comes new in the shown chain is selected and
/// scrolls into view (here the last of five, an LFO).
#[test]
fn a_new_device_scrolls_into_view() {
    use sounder_model::DeviceKind;
    let mut harness = window();
    let track = controller(&harness).project().tracks()[0].id;
    harness.state_mut().select_track(track);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 2);
    for kind in [
        DeviceKind::Eq,
        DeviceKind::Compressor,
        DeviceKind::Delay,
        DeviceKind::Reverb,
        DeviceKind::Lfo,
    ] {
        controller_mut(&mut harness)
            .insert_device(
                ChannelTarget::Track(track),
                None,
                &crate::controller::DeviceChoice::Builtin(kind),
            )
            .expect("the track takes the device");
        frames(&mut harness, 3);
    }
    let (_, detail) = harness.state().layout_rects;
    let map = rects_of(&harness, "Map");
    assert!(
        map.iter().any(|rect| detail.contains_rect(*rect)),
        "the new LFO is in the view: {map:?} in {detail:?}"
    );
}

/// W-030: the very first start (no settings) shows no "What's new". A new
/// version shows five lines and "More…".
#[test]
fn whats_new_waits_for_the_second_start_and_is_short() {
    let mut harness = window_with(|s| s.whats_new_seen.clear());
    frames(&mut harness, 2);
    assert!(!harness.state().show_whats_new);
    assert_eq!(
        harness.state().settings.saved().whats_new_seen,
        whats_new_title()
    );
    let mut harness = window_with(|s| s.whats_new_seen = "Sounder 0.1.0".into());
    frames(&mut harness, 2);
    assert!(harness.state().show_whats_new);
    assert!(!rects_of(&harness, "More…").is_empty());
    let bullets = texts_in(&harness, Rect::from_min_size(Pos2::ZERO, SIZE))
        .into_iter()
        .filter(|(text, _)| text == "•")
        .count();
    assert_eq!(bullets, WHATS_NEW_SHORT);
}

/// W-031: "Ask the agent…" in the track menu opens the form with the track
/// as the scope, and "Ask" puts the task in the queue.
#[test]
fn ask_the_agent_from_the_track_menu_puts_a_task_in_the_queue() {
    let mut harness = window();
    let handle = rects_of(&harness, super::mixer::DRAG_HINT)[0];
    play(
        &mut harness,
        ui_driver::click_events(
            handle.right_center() + egui::vec2(40.0, 0.0),
            PointerButton::Secondary,
            Modifiers::NONE,
            1,
        ),
    );
    click_label(&mut harness, "Ask the agent…");
    assert!(harness.state().agents.show_panel, "the agent panel opens");
    assert!(shows_text(&harness, "Track 1 "), "the scope is the track");
    // "Ask" waits for a text.
    assert!(harness.state().agents.companion().tasks().is_empty());
    let field = rects_of(&harness, "What to do");
    click_at(
        &mut harness,
        field.last().expect("the text field").center(),
        Modifiers::NONE,
    );
    type_text(&mut harness, "Make the bass darker");
    click_label(&mut harness, "Ask");
    let tasks = harness.state().agents.companion().tasks();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].text, "Make the bass darker");
    assert_eq!(
        tasks[0].scope.tracks.as_deref(),
        Some(&[sounder_model::TrackId(1)][..])
    );
    // Without a server the panel says how to start one.
    assert!(shows_text(&harness, "The MCP server is off."));
}

/// W-031: the palette has "Ask the agent…" for the whole project.
#[test]
fn the_palette_asks_the_agent_about_the_project() {
    let mut harness = window();
    press_key(&mut harness, Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
    type_text(&mut harness, "Ask the agent");
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(harness.state().agents.show_panel);
    assert!(shows_text(&harness, "The project"));
}

/// W-031: a proposal shows the bar with A, B, Keep and Throw away. "Keep"
/// keeps the edit as one undo step, "Throw away" removes it.
#[test]
fn the_proposal_bar_listens_keeps_and_throws_away() {
    use crate::mcp::companion::{AskTarget, Level, Side};
    let mut harness = window();
    let name = |h: &Harness<'static, SounderApp>| controller(h).project().tracks()[0].name.clone();
    let before = name(&harness);
    for keep in [true, false] {
        {
            let app = harness.state_mut();
            let c = app.controller.as_mut().expect("the window runs");
            let companion = app.agents.companion_mut_for_tests();
            let id = companion.ask(
                c,
                "Rename",
                None,
                Level::Suggest,
                AskTarget::Track(sounder_model::TrackId(1)),
            );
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

/// D92: the track menu of the Arrangement view freezes one MIDI track: the
/// item is in the menu itself, not in a submenu of the routing.
#[test]
fn the_arrangement_track_menu_freezes_one_midi_track() {
    let (mut harness, [a, b]) = midi_window();
    let track = &controller(&harness).project().tracks()[0];
    let name = format!("{} {}", track.id, track.name);
    let header = texts_in(&harness, Rect::from_min_size(Pos2::ZERO, SIZE))
        .into_iter()
        .find(|(text, _)| *text == name)
        .expect("the header shows the track name");
    play(
        &mut harness,
        ui_driver::click_events(
            header.1.center(),
            PointerButton::Secondary,
            Modifiers::NONE,
            1,
        ),
    );
    click_exact(&mut harness, "Freeze to audio");
    wait_renders(&mut harness);
    assert!(controller(&harness).is_frozen(a), "the track is frozen");
    assert!(!controller(&harness).is_frozen(b), "only that track");
}

/// Phase 93: the menu of a MIDI clip freezes its track: the clip becomes an
/// audio clip in the same place. "Back to MIDI…" in the track menu asks and
/// gives the MIDI clip back.
#[test]
fn the_clip_menu_freezes_the_track_and_back_to_midi_restores_it() {
    let (mut harness, [a, _]) = midi_window();
    let (clip_name, clip_start) = {
        let clip = &controller(&harness).project().track(a).unwrap().clips[0];
        (clip.name.clone(), clip.start())
    };
    let clip_text = texts_in(&harness, Rect::from_min_size(Pos2::ZERO, SIZE))
        .into_iter()
        .find(|(text, _)| text.contains(&clip_name))
        .expect("the clip shows its name");
    play(
        &mut harness,
        ui_driver::click_events(
            clip_text.1.center(),
            PointerButton::Secondary,
            Modifiers::NONE,
            1,
        ),
    );
    click_exact(&mut harness, "Freeze track to audio");
    wait_renders(&mut harness);
    frames(&mut harness, 2);
    let track = controller(&harness).project().track(a).unwrap().clone();
    assert!(controller(&harness).is_frozen(a));
    assert_eq!(track.clips.len(), 1);
    assert_eq!(track.clips[0].start(), clip_start, "the same place");
    assert!(matches!(
        track.clips[0].content,
        sounder_model::TimelineContent::Audio(_)
    ));
    let name = format!("{} {}", track.id, track.name);
    let header = texts_in(&harness, Rect::from_min_size(Pos2::ZERO, SIZE))
        .into_iter()
        .find(|(text, _)| *text == name)
        .expect("the header shows the track name");
    play(
        &mut harness,
        ui_driver::click_events(
            header.1.center(),
            PointerButton::Secondary,
            Modifiers::NONE,
            1,
        ),
    );
    click_exact(&mut harness, "Back to MIDI…");
    click_exact(&mut harness, "Back to MIDI");
    frames(&mut harness, 2);
    assert!(!controller(&harness).is_frozen(a));
    let track = controller(&harness).project().track(a).unwrap();
    assert!(track.is_midi());
    assert!(matches!(
        track.clips[0].content,
        sounder_model::TimelineContent::Midi(_)
    ));
}

/// D94: a frozen clip draws its waveform in the Arrangement view, and so
/// does a clip that streams from disk: no "streams from disk" on the clip.
#[test]
fn frozen_and_streamed_clips_draw_a_waveform() {
    let (mut harness, [a, _]) = midi_window();
    let track = &controller(&harness).project().tracks()[0];
    let name = format!("{} {}", track.id, track.name);
    let header = texts_in(&harness, Rect::from_min_size(Pos2::ZERO, SIZE))
        .into_iter()
        .find(|(text, _)| *text == name)
        .expect("the header shows the track name");
    play(
        &mut harness,
        ui_driver::click_events(
            header.1.center(),
            PointerButton::Secondary,
            Modifiers::NONE,
            1,
        ),
    );
    click_exact(&mut harness, "Freeze to audio");
    wait_renders(&mut harness);
    let frozen = controller(&harness).project().track(a).unwrap().clips[0].clone();
    wait_for(&mut harness, "the waveform of the frozen clip", |h| {
        h.state().arrangement.has_wave(frozen.id)
    });

    // The same audio as a long file: it streams from disk.
    let file = frozen.file.clone().expect("the frozen clip has a file");
    controller_mut(&mut harness).set_stream_threshold(0.0);
    controller_mut(&mut harness).load(file).unwrap();
    wait_for(&mut harness, "the streamed clip", |h| {
        let tracks = controller(h).project().tracks();
        tracks.len() == 3
            && tracks[2].clips.first().is_some_and(|c| {
                matches!(&c.content, sounder_model::TimelineContent::Audio(audio)
                    if matches!(audio.clip.source, sounder_model::ClipSource::Stream(_)))
            })
    });
    let streamed = controller(&harness).project().tracks()[2].clips[0].id;
    wait_for(&mut harness, "the waveform of the streamed clip", |h| {
        h.state().arrangement.has_wave(streamed)
    });
    let everywhere = Rect::from_min_size(Pos2::ZERO, SIZE);
    assert!(
        texts_in(&harness, everywhere)
            .iter()
            .all(|(text, _)| text != "streams from disk"),
        "the clip has no stream text: {:?}",
        texts_in(&harness, everywhere)
            .into_iter()
            .filter(|(t, _)| t.contains("streams"))
            .collect::<Vec<_>>()
    );
}

/// D91: Edit → "Freeze all MIDI tracks" freezes each MIDI track, and the
/// status bar tells the progress while the renders run.
#[test]
fn the_edit_menu_freezes_all_midi_tracks_and_shows_the_progress() {
    let (mut harness, [a, b]) = midi_window();
    click_exact(&mut harness, "Edit");
    click_exact(&mut harness, "Freeze all MIDI tracks");
    frames(&mut harness, 1);
    assert!(
        shows_text(&harness, "Freezing"),
        "the status bar tells the progress"
    );
    wait_renders(&mut harness);
    assert!(controller(&harness).is_frozen(a) && controller(&harness).is_frozen(b));
    assert!(!shows_text(&harness, "Freezing"));
}

/// Give the rectangles of the AccessKit nodes `label` in the order of the
/// grid rows (top to bottom), each row from the left.
fn grid_order(harness: &Harness<'static, SounderApp>, label: &str) -> Vec<Rect> {
    let mut rects = rects_of(harness, label);
    rects.sort_by(|a, b| {
        a.top()
            .total_cmp(&b.top())
            .then(a.left().total_cmp(&b.left()))
    });
    rects
}

/// Phase 101: a project with tracks and no scenes shows a grid of free rows
/// with "+ 4 bars" under each MIDI track. A click on "+ 4 bars" in row 3 makes
/// three scenes and a clip, and opens the clip. Two undo steps take back
/// the clip and the scenes.
#[test]
fn a_project_without_scenes_shows_free_rows_and_a_click_makes_a_scene() {
    let (mut harness, [first, second]) = midi_window();
    harness.state_mut().view = View::Session;
    frames(&mut harness, 3);
    let rows = super::session::MIN_ROWS;
    assert_eq!(grid_order(&harness, "+ 4 bars").len(), 2 * rows);
    assert_eq!(grid_order(&harness, "■").len(), 2 * rows);
    assert!(controller(&harness).project().scenes().is_empty());
    for scene in 0..rows {
        let a = harness.state().session.slot_rect((first, scene)).unwrap();
        let b = harness.state().session.slot_rect((second, scene)).unwrap();
        assert_eq!((a.top(), a.size()), (b.top(), b.size()), "row {scene}");
    }

    // The first "+ 4 bars" of row 3 is the slot of the first track.
    let add = grid_order(&harness, "+ 4 bars")[4];
    click_at(&mut harness, add.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let project = controller(&harness).project();
    assert_eq!(project.scenes().len(), 3);
    assert!(project.slot(first, 2).is_some());
    assert!(project.slot(first, 0).is_none() && project.slot(second, 2).is_none());
    assert_eq!(harness.state().editor.clip(), Some(ClipRef::Slot(first, 2)));
    assert_eq!(grid_order(&harness, "+ 4 bars").len(), 2 * rows - 1);

    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert!(controller(&harness).project().scenes().is_empty());
}

/// Phase 101: a full slot and an empty slot in one row have the same
/// rectangle size and top, and the scene button lines up with them.
#[test]
fn full_and_empty_slots_have_one_size() {
    let harness = window();
    let project = controller(&harness).project();
    let tracks = project.tracks();
    let full = tracks
        .iter()
        .find(|t| t.slots.first().is_some_and(Option::is_some))
        .expect("the demo has a clip in scene 1")
        .id;
    let empty = tracks
        .iter()
        .find(|t| t.slots.first().is_some_and(Option::is_none))
        .expect("the demo has an empty slot in scene 1")
        .id;
    let session = &harness.state().session;
    let full = session.slot_rect((full, 0)).expect("the full slot shows");
    let empty = session.slot_rect((empty, 0)).expect("the empty slot shows");
    assert_eq!(full.size(), empty.size());
    assert_eq!(full.top(), empty.top());
    // The free row under the last scene has slots of the same size.
    let free = session
        .slot_rect((tracks[0].id, project.scenes().len()))
        .expect("the free row shows");
    assert_eq!(free.size(), full.size());
    let scene = grid_order(&harness, "1 Intro")[0];
    assert!(
        (scene.center().y - full.center().y).abs() < 1.0,
        "{scene:?} {full:?}"
    );
}

/// Phase 101: a sample from the browser dropped on an empty slot of a free
/// row goes into that slot, and the rows down to it become scenes.
#[test]
fn a_sample_dropped_on_a_free_row_slot_makes_the_scene() {
    let mut harness = window();
    let scenes = controller(&harness).project().scenes().len();
    let track = TrackId(2);
    let to = harness
        .state()
        .session
        .slot_rect((track, scenes + 1))
        .expect("the second free row shows")
        .center();
    let from = sample_row(&mut harness, "perc_crossed_120");
    drag(&mut harness, from, to);
    wait_for(&mut harness, "the clip in the slot", |h| {
        controller(h).project().slot(track, scenes + 1).is_some()
    });
    let project = controller(&harness).project();
    assert_eq!(project.scenes().len(), scenes + 2);
    assert_eq!(
        project.slot(track, scenes + 1).unwrap().name,
        "perc_crossed_120"
    );
}

/// Add a track with a Synth v2 and show page `page` of its panel.
fn synth2_page(harness: &mut Harness<'static, SounderApp>, page: usize) -> sounder_engine::TrackId {
    use crate::controller::{InstrumentChoice, NewTrack};
    let track = controller_mut(harness)
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2))),
            None,
        )
        .unwrap();
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    synth_panel::set_page(&harness.ctx, track, page);
    frames(harness, 4);
    track
}

/// Give the parameter values of the instrument of `track`.
fn instrument_values(
    harness: &Harness<'static, SounderApp>,
    track: sounder_engine::TrackId,
) -> Vec<f32> {
    controller(harness)
        .project()
        .track(track)
        .and_then(|t| t.instrument.as_ref())
        .map(|i| i.params.clone())
        .unwrap()
}

/// W-037: the Route page links two blocks with a drag from a port, sets the
/// level and removes the link from the menu of the level, and the preset
/// buttons set the fixed flow. Each change is one undo step.
#[test]
fn the_route_page_draws_links_with_levels_and_undoes() {
    use crate::controller::mods::ModOwner;
    use sounder_core::route::{Node, RoutePatch};
    let mut harness = window();
    let track = synth2_page(&mut harness, synth_panel::ROUTE_PAGE);
    let owner = ModOwner::Track(track);
    let graph = rects_of(&harness, route_page::GRAPH_LABEL)[0];
    assert!(graph.bottom() < SIZE.y - 60.0, "{graph:?}");
    assert_eq!(rects_of(&harness, "Filter → FX").len(), 1);
    // The knobs of the selected block (FX 1) are next to the graph.
    assert!(!rects_of(&harness, "Key track").is_empty());
    let links =
        |h: &Harness<'static, SounderApp>| controller(h).route(owner).unwrap().links.clone();
    let undo_label =
        |h: &Harness<'static, SounderApp>| controller(h).undo_label().map(str::to_owned);
    // A drag from the output of Osc 2 to the box of FX 2 links them.
    let link = (Node::Osc(1), Node::Insert(1));
    let mut expected = RoutePatch::classic_links(false);
    expected.push(sounder_core::route::Link::new(link.0, link.1));
    let (from, middle) = route_page::test_points(Node::Osc(1), true, link, &expected);
    let (to, _) = route_page::test_points(Node::Insert(1), false, link, &expected);
    drag(
        &mut harness,
        graph.min + from,
        graph.min + to + egui::vec2(20.0, 0.0),
    );
    frames(&mut harness, 2);
    assert_eq!(links(&harness), expected);
    assert_eq!(undo_label(&harness).as_deref(), Some("Voice route"));
    // The menu of the level sets 50 %, then removes the link.
    let label = graph.min + middle;
    for item in ["Level 50%", "Remove link"] {
        play(
            &mut harness,
            ui_driver::click_events(label, PointerButton::Secondary, Modifiers::NONE, 1),
        );
        click_exact(&mut harness, item);
        frames(&mut harness, 2);
    }
    assert!(!links(&harness).iter().any(|l| (l.from, l.to) == link));
    controller_mut(&mut harness).undo().unwrap();
    let level = controller(&harness)
        .route(owner)
        .unwrap()
        .level(link.0, link.1);
    assert_eq!(level, Some(0.5));
    // A drag on the level moves it up.
    drag(&mut harness, label, label - egui::vec2(0.0, 30.0));
    frames(&mut harness, 2);
    let level = controller(&harness)
        .route(owner)
        .unwrap()
        .level(link.0, link.1);
    assert!((level.unwrap() - 0.8).abs() < 0.05, "{level:?}");
    // "Parallel" removes the links and sets the routing parameter.
    click_exact(&mut harness, "Parallel");
    assert!(links(&harness).is_empty());
    assert_eq!(
        instrument_values(&harness, track)[sounder_dsp::synth2::FILTER_ROUTING],
        1.0
    );
    // A click on a box shows its knobs.
    let (filter, _) = route_page::test_points(Node::Filter(1), true, link, &[]);
    click_at(
        &mut harness,
        graph.min + filter - egui::vec2(20.0, 0.0),
        Modifiers::NONE,
    );
    frames(&mut harness, 2);
    assert!(!rects_of(&harness, "Morph").is_empty());
    let panel = Rect::from_min_max(egui::pos2(0.0, SIZE.y * 0.4), SIZE.to_pos2());
    assert_eq!(overlaps(&texts_in(&harness, panel)), []);
}

/// W-038: the FX page moves an effect in the chain, turns it on and shows
/// its knobs, and A/B swaps the whole state (the effect chain and the voice route).
#[test]
fn the_fx_page_orders_the_chain_and_a_b_keeps_the_route() {
    use crate::controller::mods::ModOwner;
    use sounder_core::route::Node;
    use sounder_dsp::synth2::{self as s2, Fx};
    let mut harness = window();
    let track = synth2_page(&mut harness, synth_panel::FX_PAGE);
    let order = |h: &Harness<'static, SounderApp>| s2::chain_order(&instrument_values(h, track));
    assert_eq!(order(&harness), Fx::ALL);
    let first = rects_of(&harness, "Hyper")[0];
    // The compressor moves one place to the left: before the delay.
    let in_row = |h: &Harness<'static, SounderApp>, label: &str| {
        rects_of(h, label)
            .into_iter()
            .find(|r| (r.center().y - first.center().y).abs() < 2.0)
            .unwrap_or_else(|| panic!("no {label} in the row of the chain"))
    };
    let chip = in_row(&harness, "Compressor");
    click_at(&mut harness, chip.center(), Modifiers::NONE);
    assert!(shows_text(&harness, "Compressor (off)"));
    let left = in_row(&harness, "◀");
    click_at(&mut harness, left.center(), Modifiers::NONE);
    assert_eq!(order(&harness)[5..7], [Fx::Compressor, Fx::Delay]);
    assert_eq!(
        controller(&harness).undo_label(),
        Some("Instrument parameters")
    );
    // Turn it on: its knobs stay without "(off)".
    controller_mut(&mut harness)
        .set_instrument_param(track, s2::COMP_ON, 1.0)
        .unwrap();
    frames(&mut harness, 2);
    assert!(!rects_of(&harness, "Down").is_empty());
    assert!(!shows_text(&harness, "Compressor (off)"));
    // A keeps this state. B gets a voice route and no compressor.
    click_exact(&mut harness, "B");
    let owner = ModOwner::Track(track);
    controller_mut(&mut harness)
        .link_nodes(owner, Node::Filter(1), Node::Insert(0), 1.0)
        .unwrap();
    controller_mut(&mut harness)
        .set_instrument_param(track, s2::COMP_ON, 0.0)
        .unwrap();
    frames(&mut harness, 2);
    click_exact(&mut harness, "A");
    assert!(controller(&harness).route(owner).unwrap().links.is_empty());
    assert_eq!(instrument_values(&harness, track)[s2::COMP_ON], 1.0);
    assert_eq!(controller(&harness).undo_label(), Some("A/B compare: A"));
    click_exact(&mut harness, "B");
    assert_eq!(controller(&harness).route(owner).unwrap().links.len(), 9);
    assert_eq!(instrument_values(&harness, track)[s2::COMP_ON], 0.0);
    // A drag of the reverb chip onto the first chip puts the reverb first.
    let reverb = in_row(&harness, "Reverb");
    let first = in_row(&harness, "Hyper");
    drag(&mut harness, reverb.center(), first.center());
    frames(&mut harness, 2);
    assert_eq!(order(&harness)[..2], [Fx::Reverb, Fx::Hyper]);
}

/// W-039: a "Drawn" filter shows the editor of its curve. A drag adds a
/// point in one undo step, "Default" removes the points.
#[test]
fn the_drawn_filter_curve_is_drawn_with_the_mouse() {
    use crate::controller::mods::ModOwner;
    use sounder_dsp::synth2 as s2;
    let mut harness = window();
    let track = synth2_page(&mut harness, 2);
    assert!(rects_of(&harness, "Filter 1 curve").is_empty());
    let drawn = s2::FILTER_TYPES.iter().position(|n| *n == "Drawn").unwrap();
    controller_mut(&mut harness)
        .set_instrument_param(track, s2::FILTER1 + s2::FILTER_TYPE, drawn as f32)
        .unwrap();
    frames(&mut harness, 2);
    let editor = rects_of(&harness, "Filter 1 curve editor")[0];
    assert!(editor.bottom() < SIZE.y - 60.0, "{editor:?}");
    // A drag in the empty right part of the editor adds a point.
    let start = egui::pos2(editor.right() - 15.0, editor.bottom() - 20.0);
    drag(&mut harness, start, start - egui::vec2(0.0, 40.0));
    frames(&mut harness, 2);
    let owner = ModOwner::Track(track);
    let points = controller(&harness).route(owner).unwrap().responses[0].clone();
    assert_eq!(
        points.len(),
        sounder_core::route::DEFAULT_RESPONSE.len() + 1
    );
    assert_eq!(controller(&harness).undo_label(), Some("Voice route"));
    click_exact(&mut harness, "Default");
    assert!(controller(&harness).route(owner).unwrap().responses[0].is_empty());
}

/// Add a track with a Sounder Patch whose patch is `patch`, show it in the
/// device panel in `view` and give its owner.
fn patch_window(
    harness: &mut Harness<'static, SounderApp>,
    patch: sounder_patch::Patch,
    view: patch_editor::View,
) -> crate::controller::PatchOwner {
    use crate::controller::{InstrumentChoice, NewTrack, PatchOwner};
    let track = controller_mut(harness)
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Patch))),
            None,
        )
        .unwrap();
    let owner = PatchOwner::Track(track);
    controller_mut(harness)
        .set_patch(owner, patch, "Test patch")
        .unwrap();
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    patch_editor::set_view(&harness.ctx, owner, view);
    frames(harness, 4);
    owner
}

/// A small instrument patch: a voice, an oscillator and the output in a row.
fn small_patch() -> sounder_patch::Patch {
    use sounder_patch::{ModuleKind, Patch, PatchKind};
    let mut patch = Patch::new(PatchKind::Instrument, "Small");
    for (n, kind) in [ModuleKind::VoiceIn, ModuleKind::Osc, ModuleKind::AudioOut]
        .into_iter()
        .enumerate()
    {
        let id = patch.graph.add(kind).unwrap();
        patch.graph.module_mut(id).unwrap().position = (20.0 + 190.0 * n as f32, 30.0);
    }
    patch
}

/// W-040: the patch graph makes a cable with a drag from an output to an
/// input, moves a box, adds a module from the searchable menu, copies and
/// pastes, and removes the selection with Delete. Each change is one undo step.
#[test]
fn the_patch_graph_edits_with_the_mouse_and_undoes() {
    use sounder_patch::{Cable, ModuleId, ModuleKind};
    let mut harness = window();
    let patch = small_patch();
    let owner = patch_window(&mut harness, patch.clone(), patch_editor::View::Graph);
    let graph = rects_of(&harness, patch_editor::GRAPH_LABEL)[0];
    assert!(graph.bottom() < SIZE.y - 40.0, "{graph:?}");
    let now = |h: &Harness<'static, SounderApp>| controller(h).patch(owner).unwrap();
    let undo_label =
        |h: &Harness<'static, SounderApp>| controller(h).undo_label().map(str::to_owned);
    // A drag from the pitch output of the voice to the pitch input of the oscillator.
    let (from, to) = patch_editor::test_ports(&patch, (ModuleId(1), 0), (ModuleId(2), 0));
    drag(&mut harness, graph.min + from, graph.min + to);
    frames(&mut harness, 2);
    let cable = Cable {
        from: ModuleId(1),
        output: 0,
        to: ModuleId(2),
        input: 0,
    };
    assert_eq!(now(&harness).graph.cables, [cable]);
    assert_eq!(undo_label(&harness).as_deref(), Some("Connect"));
    // A drag on the title of the oscillator moves it.
    let title = graph.min + egui::vec2(20.0 + 190.0 + 40.0, 30.0 + 8.0);
    drag(&mut harness, title, title + egui::vec2(30.0, 60.0));
    frames(&mut harness, 2);
    let position = now(&harness).graph.module(ModuleId(2)).unwrap().position;
    assert!(
        (position.0 - 240.0).abs() < 2.0 && (position.1 - 90.0).abs() < 2.0,
        "{position:?}"
    );
    assert_eq!(undo_label(&harness).as_deref(), Some("Move modules"));
    // The menu of the empty graph adds a module by a search.
    let empty = graph.min + egui::vec2(60.0, graph.height() - 30.0);
    play(
        &mut harness,
        ui_driver::click_events(empty, PointerButton::Secondary, Modifiers::NONE, 1),
    );
    frames(&mut harness, 2);
    type_text(&mut harness, "noise");
    frames(&mut harness, 2);
    click_exact(&mut harness, "Noise · Sources");
    frames(&mut harness, 2);
    let modules = now(&harness).graph.modules;
    assert_eq!(modules.last().unwrap().kind, ModuleKind::Noise);
    assert_eq!(undo_label(&harness).as_deref(), Some("Add module"));
    // The new module is selected: Ctrl+C and Ctrl+V give a copy, Delete removes it.
    let selected = patch_editor::selected(&harness.ctx, owner);
    assert_eq!(selected, [modules.last().unwrap().id]);
    harness.hover_at(empty);
    frames(&mut harness, 2);
    press_key(&mut harness, egui::Key::C, Modifiers::COMMAND);
    press_key(&mut harness, egui::Key::V, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(now(&harness).graph.modules.len(), 5);
    assert_eq!(undo_label(&harness).as_deref(), Some("Paste modules"));
    press_key(&mut harness, egui::Key::Delete, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(now(&harness).graph.modules.len(), 4);
    assert_eq!(undo_label(&harness).as_deref(), Some("Remove modules"));
    // The device chain keeps its instrument: the keys went to the graph.
    assert!(controller(&harness).patch(owner).is_ok());
    for _ in 0..4 {
        controller_mut(&mut harness).undo().unwrap();
    }
    assert_eq!(now(&harness).graph.cables, [cable]);
    assert_eq!(now(&harness).graph.modules.len(), 3);
}

/// W-041: the panel editor adds a knob and a scope, the panel view shows
/// them as the face of the device, and a patch saved with tags shows in the
/// Patches category of the browser.
#[test]
fn the_patch_panel_and_the_browser_category_work() {
    use crate::browser::{Category, ScanInput};
    use sounder_patch::panel::Control;
    let mut harness = window();
    let owner = patch_window(
        &mut harness,
        sounder_patch::factory::init_instrument(),
        patch_editor::View::EditPanel,
    );
    let now = |h: &Harness<'static, SounderApp>| controller(h).patch(owner).unwrap();
    // The Init patch has no items: the panel shows a knob for its knob module.
    assert!(now(&harness).panel.is_empty());
    click_exact(&mut harness, "+ Knob");
    frames(&mut harness, 2);
    click_exact(&mut harness, "Knob 2: Knob 2");
    frames(&mut harness, 2);
    let panel = now(&harness).panel;
    assert_eq!(panel.len(), 2);
    assert_eq!((panel[1].control, panel[1].knob), (Control::Knob, 1));
    assert_eq!(controller(&harness).undo_label(), Some("Add panel item"));
    click_exact(&mut harness, "+ Scope");
    frames(&mut harness, 2);
    click_exact(&mut harness, "Saw.Out");
    frames(&mut harness, 2);
    assert_eq!(now(&harness).display_sources().len(), 1);
    // The panel view shows the knobs with their names and the scope.
    patch_editor::set_view(&harness.ctx, owner, patch_editor::View::Panel);
    frames(&mut harness, 3);
    assert_eq!(rects_of(&harness, "Cutoff").len(), 1);
    assert_eq!(rects_of(&harness, "Knob 2").len(), 1);
    assert_eq!(rects_of(&harness, patch_panel::PANEL_LABEL).len(), 1);
    // Save with tags: the name and the tags go into the patch and the preset.
    let crate::controller::PatchOwner::Track(track) = owner else {
        unreachable!()
    };
    let device = sounder_plugin::Owner::Instrument(track);
    let path = controller_mut(&mut harness)
        .save_preset(device, "Test window patch", vec!["bass".into()])
        .unwrap();
    assert_eq!(now(&harness).tags, ["bass"]);
    let catalog = crate::browser::scan(&ScanInput::new(controller(&harness), Vec::new()));
    let entry = catalog
        .category(Category::Patches)
        .find(|e| e.name == "Test window patch")
        .expect("the saved patch is in the Patches category");
    assert!(entry.matches("instrument bass"), "{entry:?}");
    assert_eq!(entry.group, "Instruments · Bass");
    std::fs::remove_file(path).unwrap();
}

/// W-042: the preset browser of the synth header finds a preset by search
/// and by category, loads it, marks a favourite, and "Mutate" moves the
/// knobs in one undo step.
#[test]
fn the_synth_header_browses_marks_and_mutates_presets() {
    let mut harness = window();
    let track = synth2_page(&mut harness, 0);
    let owner = sounder_plugin::Owner::Instrument(track);
    click_label(&mut harness, "Presets ⏷");
    type_text(&mut harness, "table pad");
    frames(&mut harness, 2);
    assert!(!rects_of(&harness, "Choir table pad").is_empty());
    assert!(rects_of(&harness, "Sub bass").is_empty());
    // A category chip shows its presets only.
    let search = rects_of(&harness, "Search names, tags and descriptions");
    if let Some(field) = search.first() {
        click_at(&mut harness, field.center(), Modifiers::NONE);
    }
    press_key(&mut harness, egui::Key::A, Modifiers::COMMAND);
    press_key(&mut harness, egui::Key::Backspace, Modifiers::NONE);
    frames(&mut harness, 2);
    click_label(&mut harness, "Bass ");
    let listed = |h: &Harness<'static, SounderApp>, name: &str| !rects_of(h, name).is_empty();
    assert!(listed(&harness, "Ladder acid bass"));
    assert!(!listed(&harness, "Choir table pad"));
    click_label(&mut harness, "Ladder acid bass");
    frames(&mut harness, 2);
    assert_eq!(
        controller(&harness).preset_name(owner),
        Some("Ladder acid bass")
    );
    // The star marks a favourite in the settings, and the filter shows it.
    let preset = harness
        .state()
        .settings
        .saved()
        .favorites
        .iter()
        .any(|k| k.ends_with("Ladder acid bass.sounderpreset"));
    assert!(!preset);
    // The browser stays open after a load: the next preset is one click away.
    let row = nearest_rect(&harness, "Ladder acid bass", Pos2::ZERO);
    let star = nearest_rect(&harness, "☆", row.left_center());
    click_at(&mut harness, star.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(
        harness
            .state()
            .settings
            .saved()
            .favorites
            .iter()
            .any(|k| k.ends_with("Ladder acid bass.sounderpreset"))
    );
    click_label(&mut harness, "★ Favourites");
    assert!(shows_text(&harness, "1 of "));
    press_key(&mut harness, egui::Key::Escape, Modifiers::NONE);
    // Mutate changes knobs in one undo step, and undo brings them back.
    let before = instrument_values(&harness, track);
    click_exact(&mut harness, "Mutate");
    frames(&mut harness, 2);
    let after = instrument_values(&harness, track);
    assert_ne!(before, after);
    assert_eq!(controller(&harness).undo_label(), Some("Mutate"));
    let volume = sounder_dsp::synth2::VOLUME;
    assert_eq!(before[volume], after[volume]);
    controller_mut(&mut harness).undo().unwrap();
    assert_eq!(instrument_values(&harness, track), before);
}

/// W-043: Supernova shows the shared synth pages: the tabs, the displays
/// and the knobs of one page, the Mod page with the kit, and the synth header.
#[test]
fn supernova_shows_the_shared_synth_pages() {
    use crate::controller::{InstrumentChoice, NewTrack, register_builtin_synths};
    let mut harness = window();
    register_builtin_synths();
    let track = {
        let controller = controller_mut(&mut harness);
        controller.set_plugin_catalog(sounder_plugin::catalog::scan(
            &[],
            &sounder_plugin::Scanner::InProcess,
            None,
            false,
        ));
        controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Plugin(
                    sounder_supernova::ID.to_owned(),
                ))),
                None,
            )
            .unwrap()
    };
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 4);
    for tab in ["Osc", "Filter", "Env", "LFO", "Voice", "Arp", "FX", "Mod"] {
        assert!(!rects_of(&harness, tab).is_empty(), "no tab {tab}");
    }
    assert!(!rects_of(&harness, "Control 1").is_empty());
    // The tab "Filter" is next to the tab "Osc" (the browser lists the Filter effect too).
    let osc = *rects_of(&harness, "Osc").last().unwrap();
    let filter = nearest_rect(&harness, "Filter", osc.center());
    click_at(&mut harness, filter.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!rects_of(&harness, "Cutoff").is_empty());
    assert!(!rects_of(&harness, "Mutate").is_empty());
    assert!(!rects_of(&harness, "B").is_empty());
    // The preset browser lists the Supernova presets with categories.
    click_label(&mut harness, "Presets ⏷");
    type_text(&mut harness, "kit");
    frames(&mut harness, 2);
    assert!(!rects_of(&harness, "Kit Wobble Bass").is_empty());
    let panel = Rect::from_min_max(egui::pos2(0.0, SIZE.y * 0.4), SIZE.to_pos2());
    press_key(&mut harness, egui::Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(overlaps(&texts_in(&harness, panel)), []);
}

/// Give `controller` the plugin catalog with the Sounder synths only.
fn add_synth_plugins(controller: &mut Controller) {
    crate::controller::register_builtin_synths();
    controller.set_plugin_catalog(sounder_plugin::catalog::scan(
        &[],
        &sounder_plugin::Scanner::InProcess,
        None,
        false,
    ));
}

/// Add a MIDI track with the Sounder synth plugin `id` and show its devices.
fn plugin_track(harness: &mut Harness<'static, SounderApp>, id: &str) -> TrackId {
    use crate::controller::{InstrumentChoice, NewTrack};
    let track = {
        let controller = controller_mut(harness);
        add_synth_plugins(controller);
        controller
            .add_track(
                NewTrack::Midi(Some(InstrumentChoice::Plugin(id.to_owned()))),
                None,
            )
            .unwrap()
    };
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(harness, 4);
    track
}

/// W-044: the routing page of FM6 copies the algorithm into the matrix, a
/// drag changes an output level and a right-click clears a cell. The page of
/// operator 8 and the Wave page of Supernova show their knobs and the user
/// table buttons.
#[test]
fn the_fm6_matrix_and_the_supernova_wave_page_work() {
    use sounder_fm6::index;

    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_fm6::ID);
    for tab in ["Routing", "Ops", "Global", "LFO", "Pitch", "Mod"] {
        assert!(!rects_of(&harness, tab).is_empty(), "no tab {tab}");
    }
    click_label(&mut harness, "Edit as matrix");
    frames(&mut harness, 2);
    let values = instrument_values(&harness, track);
    assert_eq!(values[index::ROUTING], 1.0);
    // The init voice: operator 1 is the carrier, algorithm 1 has 2 into 1.
    assert_eq!((values[index::OUT1], values[index::fm(2, 1)]), (1.0, 1.0));
    let panel = Rect::from_min_max(egui::pos2(0.0, SIZE.y * 0.4), SIZE.to_pos2());
    let out = texts_in(&harness, panel)
        .into_iter()
        .find(|(text, _)| text == "Out")
        .map(|(_, rect)| rect.center())
        .expect("the matrix header");
    let cell =
        |from: usize, to: usize| out + egui::vec2((from as f32 - 9.0) * 15.0, to as f32 * 15.0);
    let out8 = cell(9, 8);
    drag(&mut harness, out8, out8 - egui::vec2(0.0, 30.0));
    frames(&mut harness, 2);
    let level = instrument_values(&harness, track)[index::OUT1 + 7];
    assert!(level > 0.1, "{level}");
    play(
        &mut harness,
        ui_driver::click_events(cell(2, 1), PointerButton::Secondary, Modifiers::NONE, 1),
    );
    frames(&mut harness, 2);
    assert_eq!(instrument_values(&harness, track)[index::fm(2, 1)], 0.0);
    let op8 = nearest_rect(&harness, "8", out);
    click_at(&mut harness, op8.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    // The page "Ops" shows the wave of the selected operator.
    let ops = *rects_of(&harness, "Ops").last().unwrap();
    click_at(&mut harness, ops.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(
        texts_in(&harness, panel)
            .iter()
            .any(|(text, _)| text == "Op 8 wave")
    );
    assert!(!rects_of(&harness, "Shape").is_empty());
    assert_eq!(overlaps(&texts_in(&harness, panel)), []);

    let nova = plugin_track(&mut harness, sounder_supernova::ID);
    let osc = *rects_of(&harness, "Osc").last().unwrap();
    let wave = nearest_rect(&harness, "Wave", osc.center());
    click_at(&mut harness, wave.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    for label in ["Import…", "Edit…", "Table mix", "Position", "Blend"] {
        assert!(!rects_of(&harness, label).is_empty(), "no {label}");
    }
    controller_mut(&mut harness)
        .factory_wavetable(crate::controller::mods::ModOwner::Track(nova), 0, "PWM")
        .unwrap();
    frames(&mut harness, 2);
    assert!(
        texts_in(&harness, panel)
            .iter()
            .any(|(text, _)| text.starts_with("PWM · 32 frames")),
        "the view names the user table"
    );
}

/// W-045: the sequencer of Mono (`SEQ ▸` opens it) adds a note lane and
/// switches a slide, the one page shows the second filter, and the home
/// page of Workstation shows the zones of dropped files and moves an edge.
#[test]
fn the_mono_sequencer_and_the_workstation_zones_work() {
    use crate::controller::mods::ModOwner;
    use sounder_modkit::LaneMode;

    let mut harness = window();
    let mono = plugin_track(&mut harness, sounder_mono::ID);
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    assert!(
        texts_in(&harness, all)
            .iter()
            .any(|(text, _)| text == "FILTER 2"),
        "the second filter on the one page"
    );
    click_label(&mut harness, "SEQ ▸");
    frames(&mut harness, 2);
    click_label(&mut harness, "Add a note lane");
    frames(&mut harness, 3);
    let lanes = |harness: &Harness<'static, SounderApp>| {
        controller(harness)
            .mods(ModOwner::Track(mono))
            .unwrap()
            .mods
            .into_owned()
            .lanes
    };
    let lane = &lanes(&harness)[0];
    assert_eq!(lane.settings.mode, LaneMode::Notes);
    assert_eq!(lane.steps.len(), 16);
    assert_eq!(
        instrument_values(&harness, mono)[sounder_mono::index::SEQUENCER],
        1.0
    );
    let painted = |harness: &Harness<'static, SounderApp>, text: &str| -> Vec<Rect> {
        texts_in(harness, all)
            .into_iter()
            .filter(|(t, _)| t == text)
            .map(|(_, rect)| rect)
            .collect()
    };
    // The S switches of the steps sit in one row, 26 points apart.
    let switches = painted(&harness, "S");
    let row = switches.iter().map(|r| r.center().y).fold(0.0, f32::max);
    let mut row: Vec<Rect> = switches
        .into_iter()
        .filter(|r| (r.center().y - row).abs() < 1.0)
        .collect();
    row.sort_by(|a, b| a.left().total_cmp(&b.left()));
    assert_eq!(row.len(), 16, "{row:?}");
    let slide = row[1];
    click_at(&mut harness, slide.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(lanes(&harness)[0].steps[1].glide);

    let ws = plugin_track(&mut harness, sounder_workstation::ID);
    let clap = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("demo/audio/drums/clap.wav");
    controller_mut(&mut harness)
        .add_zone_files(ModOwner::Track(ws), &[clap], 60)
        .unwrap();
    frames(&mut harness, 3);
    let name = *painted(&harness, "clap").last().expect("the zone name");
    click_at(&mut harness, name.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!rects_of(&harness, "Root").is_empty(), "the zone fields");
    // The right edge of the zone (keys 48 to 72).
    let key = super::zones_page::key_width(&harness.ctx).expect("the zone map");
    let edge = egui::pos2(name.left() - 2.0 + 25.0 * key - 1.0, name.center().y + 10.0);
    drag(&mut harness, edge, edge + egui::vec2(20.0, 0.0));
    frames(&mut harness, 3);
    let zones = controller(&harness).zones(ModOwner::Track(ws)).unwrap();
    assert_eq!(zones.zones[0].keys.0, 48);
    assert!(zones.zones[0].keys.1 > 72, "{:?}", zones.zones[0].keys);
}

/// Add a MIDI track with the built-in instrument `kind` and show its devices.
fn builtin_track(harness: &mut Harness<'static, SounderApp>, kind: InstrumentKind) -> TrackId {
    use crate::controller::{InstrumentChoice, NewTrack};
    let track = controller_mut(harness)
        .add_track(NewTrack::Midi(Some(InstrumentChoice::Builtin(kind))), None)
        .unwrap();
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(harness, 4);
    track
}

/// Give the step parameters of the instrument of `track` that have a step
/// menu in the device panel: (parameter index, menu rectangle), in the
/// order of the AccessKit tree. The label of a menu is `<name>: <value>`.
fn step_menus(harness: &Harness<'static, SounderApp>, track: TrackId) -> Vec<(usize, Rect)> {
    let infos = {
        let project = controller(harness).project();
        let instrument = project.track(track).and_then(|t| t.instrument.as_ref());
        sounder_engine::instrument_model_params(instrument.unwrap())
    };
    let panel = harness.state().layout_rects.1;
    harness
        .query_all_by(|node| node.role() == egui::accesskit::Role::ComboBox)
        .filter_map(|node| {
            let label = node.accesskit_node().label()?;
            let index = infos.iter().position(|info| {
                !info.steps.is_empty() && label.starts_with(&format!("{}: ", info.name))
            })?;
            panel
                .contains_rect(node.rect())
                .then(|| (index, node.rect()))
        })
        .collect()
}

/// The synths of the drop-down tests: the built-in synths and the Sounder synth plugins.
fn each_synth(
    harness: &mut Harness<'static, SounderApp>,
    mut check: impl FnMut(&mut Harness<'static, SounderApp>, TrackId, &str),
) {
    for kind in [InstrumentKind::Synth2, InstrumentKind::Synth] {
        let track = builtin_track(harness, kind);
        check(harness, track, &format!("{kind:?}"));
    }
    for id in [
        sounder_supernova::ID,
        sounder_mono::ID,
        sounder_fm6::ID,
        sounder_workstation::ID,
        sounder_sketch::ID,
    ] {
        let track = plugin_track(harness, id);
        check(harness, track, id);
    }
}

/// W-046 (D105): a click opens a step menu of each synth, a click on a step
/// changes the value, and the right click on the menu still shows the
/// control menu.
#[test]
fn a_click_opens_the_step_menus_of_each_synth() {
    let mut harness = window();
    each_synth(&mut harness, |harness, track, synth| {
        if step_menus(harness, track).is_empty() {
            // The home page of Workstation has no knobs: the next page.
            synth_ui::set_plugin_page(&harness.ctx, track, 1);
            frames(harness, 2);
        }
        let (index, rect) = *step_menus(harness, track)
            .first()
            .unwrap_or_else(|| panic!("{synth}: no step menu"));
        let info = {
            let project = controller(harness).project();
            let instrument = project.track(track).and_then(|t| t.instrument.as_ref());
            &sounder_engine::instrument_model_params(instrument.unwrap())[index]
        };
        let before = instrument_values(harness, track)
            .get(index)
            .copied()
            .unwrap_or(info.default);
        // A step name that is not on the window before the click.
        let (step, name) = info
            .steps
            .iter()
            .enumerate()
            .find(|&(n, name)| n != before.round() as usize && rects_of(harness, name).is_empty())
            .unwrap_or_else(|| panic!("{synth}: no free step name of {}", info.name));
        click_at(harness, rect.center(), Modifiers::NONE);
        frames(harness, 2);
        let found = rects_of(harness, name);
        assert_eq!(
            found.len(),
            1,
            "{synth}: the list of {} shows {name}",
            info.name
        );
        click_at(harness, found[0].center(), Modifiers::NONE);
        frames(harness, 2);
        assert_eq!(
            instrument_values(harness, track)[index],
            step as f32,
            "{synth}: {} changes",
            info.name
        );
        assert!(
            rects_of(harness, name).is_empty(),
            "{synth}: the list closes"
        );
        play(
            harness,
            ui_driver::click_events(rect.center(), PointerButton::Secondary, Modifiers::NONE, 1),
        );
        assert!(
            !labels_with(harness, "Default value").is_empty(),
            "{synth}: the right click shows the control menu"
        );
        press_key(harness, egui::Key::Escape, Modifiers::NONE);
        frames(harness, 2);
    });
}

/// The step menus of each synth page show the full step names: no text in
/// a menu has `…`. The Osc page of Synth v2 and Supernova with two effects
/// shows its second knob row inside the device panel at 1400 × 860.
#[test]
fn the_synth_pages_show_full_step_names_and_all_knob_rows() {
    let mut harness = window();
    each_synth(&mut harness, |harness, track, synth| {
        let tabs: Vec<Rect> = harness
            .query_all_by(|node| node.role() == egui::accesskit::Role::Tab)
            .map(|node| node.rect())
            .filter(|rect| harness.state().layout_rects.1.contains_rect(*rect))
            .collect();
        for tab in tabs.into_iter().chain([Rect::NOTHING]) {
            if tab.is_positive() {
                click_at(harness, tab.center(), Modifiers::NONE);
                frames(harness, 2);
            }
            for (index, rect) in step_menus(harness, track) {
                let cut = harness.output().shapes.iter().any(|clipped| {
                    matches!(&clipped.shape, egui::epaint::Shape::Text(text)
                        if text.galley.elided && rect.contains(text.pos))
                });
                assert!(!cut, "{synth}: the menu of parameter {index} shows `…`");
            }
        }
    });
    for page_of in [
        |h: &mut Harness<'static, SounderApp>| synth2_page(h, 0),
        |h: &mut Harness<'static, SounderApp>| plugin_track(h, sounder_supernova::ID),
    ] {
        let track = page_of(&mut harness);
        // Two effects show the chain row above the synth.
        for kind in [
            sounder_model::DeviceKind::Utility,
            sounder_model::DeviceKind::Compressor,
        ] {
            controller_mut(&mut harness)
                .insert_device(
                    sounder_engine::ChannelTarget::Track(track),
                    None,
                    &crate::controller::DeviceChoice::Builtin(kind),
                )
                .unwrap();
        }
        frames(&mut harness, 3);
        let panel = harness.state().layout_rects.1;
        // The knobs of the page: the cells of a knob size below the panel top.
        let knobs: Vec<Rect> = harness
            .query_all_by(|node| node.role() == egui::accesskit::Role::Slider)
            .map(|node| node.rect())
            .filter(|rect| rect.top() > panel.top() && rect.height() >= 60.0)
            .collect();
        assert!(knobs.len() >= 8, "{knobs:?}");
        let bottom = knobs.iter().map(|r| r.bottom()).fold(0.0, f32::max);
        assert!(
            // The solid scroll bar of the chain (10 points) and its margins.
            bottom <= panel.bottom() - 16.0,
            "the last knob row ends at {bottom}, the panel at {}",
            panel.bottom()
        );
    }
}

/// W-047 (D107): the Session header of a track shows its instrument under
/// the name, the pointer on it gives the full name and the preset. The
/// Arrangement header names the instrument after a short track name, and
/// the Mixer strip names it too.
#[test]
fn the_track_headers_show_the_instrument() {
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_supernova::ID);
    controller_mut(&mut harness)
        .rename_track(track, "Lead")
        .unwrap();
    frames(&mut harness, 4);
    let name = format!("{track} Lead");
    let in_view = |h: &Harness<'static, SounderApp>, text: &str| -> Vec<Rect> {
        texts_in(h, h.state().layout_rects.0)
            .into_iter()
            .filter(|(t, _)| t == text)
            .map(|(_, rect)| rect)
            .collect()
    };
    let header = *in_view(&harness, &name)
        .first()
        .expect("the Session header");
    let label = in_view(&harness, "Supernova")
        .into_iter()
        .find(|rect| {
            rect.top() >= header.bottom() - 1.0 && (rect.left() - header.left()).abs() < 2.0
        })
        .expect("the instrument under the name");
    play(
        &mut harness,
        VecDeque::from([vec![Event::PointerMoved(label.center())]]),
    );
    frames(&mut harness, 2);
    assert!(
        shows_text(&harness, "Instrument: Supernova"),
        "the hover text"
    );
    // The Arrangement header of the first track names its instrument after the name.
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 4);
    let (first, label) = {
        let model = &controller(&harness).project().tracks()[0];
        let label = super::menus::instrument_label(model).to_owned();
        (format!("{} {}", model.id, model.name), label)
    };
    let header = *in_view(&harness, &first)
        .first()
        .expect("the Arrangement header");
    assert!(
        in_view(&harness, &label).iter().any(|rect| {
            (rect.bottom() - header.bottom()).abs() < 3.0 && rect.left() > header.right()
        }),
        "{label} after {first}"
    );
    harness.set_size(Vec2::new(2600.0, 1080.0));
    harness.state_mut().view = View::Mixer;
    frames(&mut harness, 4);
    let label = controller(&harness)
        .project()
        .tracks()
        .iter()
        .find(|t| t.instrument.is_some())
        .map(|t| super::menus::instrument_label(t).to_owned())
        .unwrap();
    assert!(
        !in_view(&harness, &label).is_empty(),
        "the mixer strip names {label}"
    );
}

/// Give the rectangle of the cell of source `name` in the source rail of the Mod kit.
fn rail_cell(harness: &Harness<'static, SounderApp>, name: &str) -> Option<Rect> {
    harness
        .query_all_by(|node| {
            node.role() == egui::Role::Button && node.label().as_deref() == Some(name)
        })
        .map(|node| node.rect())
        .find(|rect| rect.width() > 10.0 && rect.height() < 20.0)
}

/// Give the kit routes of the instrument of `track` as (source, parameter) pairs.
fn kit_routes(harness: &Harness<'static, SounderApp>, track: TrackId) -> Vec<(Source, usize)> {
    use crate::controller::mods::ModOwner;
    use sounder_modkit::Target;
    let place = controller(harness).mods(ModOwner::Track(track)).unwrap();
    place
        .mods
        .routes
        .iter()
        .filter_map(|route| match route.target {
            Target::Param(param) => Some((route.source, usize::from(param))),
            Target::Route(_) => None,
        })
        .collect()
}

/// W-048 (D106): the source rail of Supernova lists LFO 1 and the amp
/// envelope. A click arms LFO 1, a click on `Cutoff` makes the route and
/// disarms. Esc disarms. The fold keeps the knobs and their width.
#[test]
fn the_source_rail_arms_a_source_and_a_click_on_a_knob_makes_the_route() {
    use crate::controller::mods::ModOwner;
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_supernova::ID);
    let owner = ModOwner::Track(track);
    let lfo = rail_cell(&harness, "LFO 1").expect("the rail lists LFO 1");
    assert!(
        rail_cell(&harness, "Amp env").is_some(),
        "the rail lists Amp env"
    );
    let osc = *rects_of(&harness, "Osc").last().unwrap();
    let filter = nearest_rect(&harness, "Filter", osc.center());
    assert!(
        lfo.right() < osc.left(),
        "the rail is at the left of the tabs"
    );
    click_at(&mut harness, filter.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    click_at(&mut harness, lfo.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(
        source_rail::armed(&harness.ctx, owner),
        Some(Source::Lfo(0))
    );
    let cutoff = rects_of(&harness, "Cutoff")[0];
    click_at(&mut harness, cutoff.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let index = sounder_supernova::PARAMS
        .iter()
        .position(|p| p.name == "Cutoff")
        .unwrap();
    assert_eq!(kit_routes(&harness, track), [(Source::Lfo(0), index)]);
    assert_eq!(
        source_rail::armed(&harness.ctx, owner),
        None,
        "one route disarms"
    );
    // Esc disarms.
    click_at(&mut harness, lfo.center(), Modifiers::NONE);
    frames(&mut harness, 1);
    assert!(source_rail::armed(&harness.ctx, owner).is_some());
    press_key(&mut harness, egui::Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(source_rail::armed(&harness.ctx, owner), None);
    // The fold: the rail is a strip, the knobs keep their width.
    let width = rects_of(&harness, "Cutoff")[0].width();
    click_label(&mut harness, "◂");
    frames(&mut harness, 3);
    let folded = rail_cell(&harness, "LFO 1").expect("the folded rail keeps the dots");
    assert!(folded.width() <= 20.0, "{folded:?}");
    let cutoff = rects_of(&harness, "Cutoff")[0];
    assert_eq!(cutoff.width(), width);
    assert!(cutoff.left() > folded.right());
    click_label(&mut harness, "▸");
    frames(&mut harness, 3);
    assert!(rail_cell(&harness, "LFO 1").unwrap().width() > 60.0);
}

/// A drag of a source from the rail of Synth v2 onto a knob makes a route,
/// and `Remove all routes` of the right-click menu of the source removes it.
#[test]
fn a_drag_from_the_source_rail_makes_a_route() {
    let mut harness = window();
    let track = synth2_page(&mut harness, 0);
    let lfo = rail_cell(&harness, "LFO 3").expect("the rail lists LFO 3");
    let shape = rects_of(&harness, "Shape")[0];
    drag(&mut harness, lfo.center(), shape.center());
    frames(&mut harness, 2);
    let routes = kit_routes(&harness, track);
    assert_eq!(routes.len(), 1, "{routes:?}");
    assert_eq!(routes[0].0, Source::Lfo(2));
    play(
        &mut harness,
        ui_driver::click_events(lfo.center(), PointerButton::Secondary, Modifiers::NONE, 1),
    );
    frames(&mut harness, 2);
    click_label(&mut harness, "Remove all routes");
    frames(&mut harness, 2);
    assert!(kit_routes(&harness, track).is_empty());
}

/// Each synth with the Mod kit shows the rail at the left of each page
/// inside the device panel at 1400 × 860 with no text over another text,
/// and a click on a source and then on a knob makes a route.
#[test]
fn each_kit_synth_shows_the_rail_and_makes_a_route_with_clicks() {
    use crate::controller::mods::ModOwner;
    let mut harness = window();
    each_synth(&mut harness, |harness, track, synth| {
        let Ok(place) = controller(harness).mods(ModOwner::Track(track)) else {
            assert!(
                rail_cell(harness, "Velocity").is_none(),
                "{synth}: no kit, no rail"
            );
            return;
        };
        let (infos, kit) = (place.infos, place.kit);
        let panel = harness.state().layout_rects.1;
        let tabs: Vec<Rect> = harness
            .query_all_by(|node| node.role() == egui::accesskit::Role::Tab)
            .map(|node| node.rect())
            .filter(|rect| panel.contains_rect(*rect))
            .collect();
        for tab in tabs {
            click_at(harness, tab.center(), Modifiers::NONE);
            frames(harness, 2);
            let Some(rail) = rail_cell(harness, "Velocity") else {
                continue; // The matrix page of Synth v2 has no rail.
            };
            assert!(
                panel.contains_rect(rail),
                "{synth}: the rail {rail:?} in {panel:?}"
            );
            assert!(
                rail.right() < tab.left(),
                "{synth}: the rail is left of the tabs"
            );
            let page = Rect::from_min_max(egui::pos2(panel.left(), tab.top()), panel.max);
            assert_eq!(overlaps(&texts_in(harness, page)), [], "{synth}");
        }
        // The first page with a knob that takes a route.
        let mut target = None;
        for tab in 0..4 {
            synth_ui::set_plugin_page(&harness.ctx, track, tab);
            synth_panel::set_page(&harness.ctx, track, tab);
            frames(harness, 2);
            target = harness
                .query_all_by(|node| node.role() == egui::Role::Slider)
                .filter_map(|node| {
                    let label = node.accesskit_node().label()?.to_lowercase();
                    (0..infos.len()).find(|&i| {
                        kit.is_target(i) && infos[i].name.to_lowercase().ends_with(&label)
                    })?;
                    Some((label, node.rect()))
                })
                .find(|(_, rect)| panel.contains_rect(*rect));
            if target.is_some() {
                break;
            }
        }
        let (label, knob) = target.unwrap_or_else(|| panic!("{synth}: no target knob"));
        let velocity = rail_cell(harness, "Velocity").unwrap();
        click_at(harness, velocity.center(), Modifiers::NONE);
        frames(harness, 1);
        click_at(harness, knob.center(), Modifiers::NONE);
        frames(harness, 2);
        let routes = kit_routes(harness, track);
        assert!(
            matches!(routes[..], [(Source::Velocity, param)]
                if infos[param].name.to_lowercase().ends_with(label.as_str())),
            "{synth}: {label} {routes:?}"
        );
    });
}

/// Give the rectangles of the knobs in the device panel.
fn panel_knobs(harness: &Harness<'static, SounderApp>) -> Vec<Rect> {
    let panel = harness.state().layout_rects.1;
    harness
        .query_all_by(|node| node.role() == egui::accesskit::Role::Slider)
        .map(|node| node.rect())
        // The knobs, not the slider of "Mutate".
        .filter(|rect| panel.contains_rect(*rect) && rect.height() > 30.0)
        .collect()
}

/// W-049: each synth panel has the fill of its skin and knob cells of its
/// density in the three themes. A drag turns a `Cap` knob (Synth classic) like
/// a `Ring` knob: the style changes only the paint.
#[test]
fn each_synth_has_its_skin_and_a_cap_knob_turns() {
    use super::synth_skin::{self, SkinColors};
    for theme in [
        crate::settings::Theme::Dark,
        crate::settings::Theme::Light,
        crate::settings::Theme::HighContrast,
    ] {
        let mut harness = window_with(|settings| settings.theme = theme);
        assert_eq!(theme::Palette::of_ctx(&harness.ctx).theme, theme);
        each_synth(&mut harness, |harness, track, synth| {
            let skin = {
                let project = controller(harness).project();
                let instrument = project.track(track).and_then(|t| t.instrument.as_ref());
                synth_skin::instrument_skin(instrument.unwrap()).expect("a skin")
            };
            let colors = SkinColors::of(skin, &harness.ctx.global_style().visuals);
            let filled = harness.output().shapes.iter().any(|clipped| {
                matches!(&clipped.shape, egui::epaint::Shape::Rect(rect) if rect.fill == colors.panel)
            });
            assert!(filled, "{synth} ({theme:?}): the panel fill of the skin");
            let cell = sounder_ui::knob::KNOB_CELL * skin.density;
            // The hero knobs of Supernova are larger, the level strip of FM6 smaller.
            let sizes = [
                skin.density,
                synth_skin::HERO_DENSITY,
                synth_skin::LEVEL_DENSITY,
            ]
            .map(|density| sounder_ui::knob::KNOB_CELL * density);
            for rect in &panel_knobs(harness) {
                assert!(
                    sizes
                        .iter()
                        .any(|size| (rect.size() - *size).length() < 0.5),
                    "{synth}: a knob of {:?}, not {cell:?}",
                    rect.size()
                );
            }
        });
        // Synth (classic) has `Cap` knobs: a drag up turns one.
        let track = builtin_track(&mut harness, InstrumentKind::Synth);
        let before = instrument_values(&harness, track);
        let knob = panel_knobs(&harness)[0];
        drag(
            &mut harness,
            knob.center(),
            knob.center() - Vec2::new(0.0, 40.0),
        );
        frames(&mut harness, 2);
        assert_ne!(
            instrument_values(&harness, track),
            before,
            "a drag turns the Cap knob"
        );
    }
}

/// W-049: the one page of Sketch fits 700 × 160 points: no tabs, all
/// blocks in one row of two knob rows.
#[test]
fn the_sketch_panel_fits_700_by_160() {
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_sketch::ID);
    assert!(
        harness
            .query_all_by(|node| node.role() == egui::accesskit::Role::Tab)
            .all(|node| !harness.state().layout_rects.1.contains_rect(node.rect())),
        "Sketch has no tabs"
    );
    let controls: Vec<Rect> = panel_knobs(&harness)
        .into_iter()
        .chain(
            step_menus(&harness, track)
                .into_iter()
                .map(|(_, rect)| rect),
        )
        .collect();
    let infos = sounder_sketch::PARAMS.len();
    assert_eq!(controls.len(), infos, "all parameters on one page");
    let all = controls
        .iter()
        .fold(Rect::NOTHING, |all, rect| all.union(*rect));
    // The block titles take one line above the knobs.
    assert!(
        all.width() <= 700.0 && all.height() + 20.0 <= 160.0,
        "Sketch takes {:?}",
        all.size()
    );
}

/// W-050 (D107): the Session, Arrangement and Mixer headers show the badge
/// of the instrument of each track: its code in the accent of its synth.
#[test]
fn the_track_headers_show_the_instrument_badge() {
    // The Session view shows a new track.
    let mut harness = window();
    plugin_track(&mut harness, sounder_supernova::ID);
    let painted = |harness: &Harness<'static, SounderApp>, code: &str| {
        let all = Rect::from_min_size(Pos2::ZERO, Vec2::new(2600.0, 1080.0));
        texts_in(harness, all).iter().any(|(text, _)| text == code)
    };
    frames(&mut harness, 2);
    assert!(painted(&harness, "SN"), "Session: the Supernova badge");
    // The first track is in view in the Arrangement, the first MIDI track
    // in the Mixer (its instrument line has the badge).
    let (first, midi) = {
        let tracks = controller(&harness).project().tracks();
        let midi = tracks.iter().find(|t| t.is_midi()).unwrap();
        let badge = super::synth_skin::badge;
        (badge(&tracks[0]).0, badge(midi).0)
    };
    for (view, code) in [(View::Arrangement, first), (View::Mixer, midi)] {
        harness.state_mut().view = view;
        // The return tracks and the master keep their place in the Mixer: a
        // wide window shows the first MIDI track next to them.
        harness.set_size(Vec2::new(2600.0, 1080.0));
        frames(&mut harness, 4);
        assert!(painted(&harness, code), "{view:?}: the badge {code}");
    }
    let project = controller(&harness).project();
    let model = project
        .tracks()
        .iter()
        .find(|t| {
            t.instrument
                .as_ref()
                .is_some_and(|i| i.name() == "Supernova")
        })
        .expect("the demo has Supernova");
    let (code, skin) = super::synth_skin::badge(model);
    assert_eq!((code, skin.map(|s| s.name)), ("SN", Some("Supernova")));
}

/// Give the index of the parameter `name` of the instrument of `track`.
fn param_index(harness: &Harness<'static, SounderApp>, track: TrackId, name: &str) -> usize {
    let project = controller(harness).project();
    let instrument = project.track(track).and_then(|t| t.instrument.as_ref());
    sounder_engine::instrument_model_params(instrument.unwrap())
        .iter()
        .position(|info| info.name == name)
        .unwrap_or_else(|| panic!("no parameter {name}"))
}

/// Give the rectangle of the node with the label `label` and `role` in the device panel.
fn panel_node(
    harness: &Harness<'static, SounderApp>,
    label: &str,
    role: egui::accesskit::Role,
) -> Option<Rect> {
    let panel = harness.state().layout_rects.1;
    harness
        .query_all_by(|node| node.role() == role && node.label().as_deref() == Some(label))
        .map(|node| node.rect())
        .find(|rect| panel.contains_rect(*rect))
}

/// Check that the preset header of the synth of `track` still shows
/// (`Init` resets a changed value) and that the tab `Mod` (or the button
/// `Mod ▸`) opens the Mod page.
fn check_header_and_mod(harness: &mut Harness<'static, SounderApp>, track: TrackId, synth: &str) {
    let init = panel_node(harness, "Init", egui::accesskit::Role::Button)
        .unwrap_or_else(|| panic!("{synth}: the preset header has Init"));
    let mod_tab = panel_node(harness, "Mod", egui::accesskit::Role::Tab)
        .unwrap_or_else(|| panic!("{synth}: the Mod page has a tab or a button"));
    click_at(harness, mod_tab.center(), Modifiers::NONE);
    frames(harness, 2);
    assert!(
        panel_node(harness, "+ Route", egui::accesskit::Role::Button).is_some(),
        "{synth}: the Mod page shows"
    );
    let changed = instrument_values(harness, track);
    click_at(harness, init.center(), Modifiers::NONE);
    frames(harness, 2);
    let project = controller(harness).project();
    let instrument = project.track(track).and_then(|t| t.instrument.as_ref());
    let defaults =
        sounder_dsp::param::defaults(sounder_engine::instrument_model_params(instrument.unwrap()));
    let values = instrument_values(harness, track);
    assert!(
        values == defaults || values != changed,
        "{synth}: Init sets the default values"
    );
    synth_ui::set_plugin_page(&harness.ctx, track, 0);
    frames(harness, 2);
}

/// W-051: Supernova opens on its unison spread with the hero knobs and
/// the tabs in capitals (the names for the tools stay). A click in the
/// spread sets the detune and the mix of the side saws.
#[test]
fn supernova_opens_on_the_unison_spread() {
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_supernova::ID);
    let spread = panel_node(&harness, "Unison spread", egui::accesskit::Role::Image)
        .expect("the unison spread on the first page");
    assert!(panel_node(&harness, "Osc", egui::accesskit::Role::Tab).is_some());
    let panel = harness.state().layout_rects.1;
    assert!(
        texts_in(&harness, panel)
            .iter()
            .any(|(text, _)| text == "INSERT")
    );
    // The hero knobs are larger than the other knobs.
    let hero = sounder_ui::knob::KNOB_CELL * super::synth_skin::HERO_DENSITY;
    let large = panel_knobs(&harness)
        .iter()
        .filter(|rect| (rect.size() - hero).length() < 0.5)
        .count();
    assert_eq!(large, 3, "the three continuous hero knobs");
    let (detune, mix) = (
        param_index(&harness, track, "Osc 1 control 1"),
        param_index(&harness, track, "Osc 1 control 2"),
    );
    click_at(
        &mut harness,
        spread.right_top() + egui::vec2(-20.0, 30.0),
        Modifiers::NONE,
    );
    frames(&mut harness, 2);
    let values = instrument_values(&harness, track);
    assert!(
        values[detune] > 0.9,
        "the detune follows the click: {}",
        values[detune]
    );
    assert!(
        values[mix] > 0.6,
        "the mix follows the click: {}",
        values[mix]
    );
    check_header_and_mod(&mut harness, track, "Supernova");
}

/// W-052: Mono opens on one page without tabs: the module frames, the
/// switches of the short step parameters and the note sequencer in one
/// row. A switch and a step box change values.
#[test]
fn mono_opens_on_one_page_with_switches_and_the_sequencer() {
    use crate::controller::mods::ModOwner;
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_mono::ID);
    let panel = harness.state().layout_rects.1;
    let tabs = harness
        .query_all_by(|node| node.role() == egui::accesskit::Role::Tab)
        .filter(|node| panel.contains_rect(node.rect()))
        .count();
    assert_eq!(tabs, 1, "Mono has the button Mod ▸ only");
    // The switch "Sine" of "Sub wave" (Square, Sine).
    let wave = param_index(&harness, track, "Sub wave");
    let sine = harness
        .query_all_by(|node| node.label().as_deref() == Some("Sine"))
        .map(|node| node.rect())
        .find(|rect| panel.contains_rect(*rect))
        .expect("a switch Sine");
    assert_eq!(instrument_values(&harness, track)[wave], 0.0);
    click_at(&mut harness, sine.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(
        instrument_values(&harness, track)[wave],
        1.0,
        "the switch selects Sine"
    );
    // The step boxes of the sequencer (the demo lane of Mono or a new one).
    let lanes = |h: &Harness<'static, SounderApp>| {
        controller(h)
            .mods(ModOwner::Track(track))
            .unwrap()
            .mods
            .into_owned()
            .lanes
    };
    if let Some(step) = panel_node(&harness, "Step 1", egui::accesskit::Role::Button) {
        let before = lanes(&harness);
        click_at(&mut harness, step.center(), Modifiers::NONE);
        frames(&mut harness, 2);
        assert_ne!(
            lanes(&harness),
            before,
            "a click on a step box changes the lane"
        );
    } else {
        assert!(
            shows_text(&harness, "No note lane"),
            "the sequencer row shows"
        );
    }
    assert!(
        panel_node(&harness, "SEQ ▸", egui::accesskit::Role::Button).is_some()
            || shows_text(&harness, "SEQ"),
        "the sequencer button"
    );
    check_header_and_mod(&mut harness, track, "Mono");
}

/// W-053: FM6 opens on the routing with the knobs of the selected
/// operator. A click on an operator number selects it, and the knobs of
/// the page change that operator. The output levels are `Bar` knobs.
#[test]
fn fm6_opens_on_the_routing_with_the_selected_operator() {
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_fm6::ID);
    let three =
        panel_node(&harness, "3", egui::accesskit::Role::Button).expect("the operator buttons");
    click_at(&mut harness, three.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(super::synth_hero::operator(&harness.ctx, track), 3);
    let panel = harness.state().layout_rects.1;
    assert!(
        texts_in(&harness, panel)
            .iter()
            .any(|(text, _)| text.starts_with("OP 3")),
        "the readout of operator 3"
    );
    // The knob "Coarse" of the page is the knob of operator 3.
    let coarse =
        panel_node(&harness, "Coarse", egui::accesskit::Role::Slider).expect("the knob Coarse");
    let index = param_index(&harness, track, "Op 3 coarse");
    let before = instrument_values(&harness, track)[index];
    drag(
        &mut harness,
        coarse.center(),
        coarse.center() - egui::vec2(0.0, 40.0),
    );
    frames(&mut harness, 2);
    assert_ne!(
        instrument_values(&harness, track)[index],
        before,
        "Op 3 coarse turns"
    );
    // The level bar of operator 5.
    let bar = panel_node(&harness, "Op 5", egui::accesskit::Role::Slider).expect("the level bars");
    let index = param_index(&harness, track, "Op 5 output level");
    let before = instrument_values(&harness, track)[index];
    drag(
        &mut harness,
        bar.center(),
        bar.center() - egui::vec2(0.0, 30.0),
    );
    frames(&mut harness, 2);
    assert_ne!(
        instrument_values(&harness, track)[index],
        before,
        "Op 5 level moves"
    );
    check_header_and_mod(&mut harness, track, "FM6");
}

/// W-054: Workstation opens on the rompler: the LCD strip, the program
/// list, the zone map and the part strips. A click on a part strip sets
/// its level.
#[test]
fn workstation_opens_on_the_rompler() {
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_workstation::ID);
    let panel = harness.state().layout_rects.1;
    let texts = texts_in(&harness, panel);
    assert!(
        texts
            .iter()
            .any(|(text, _)| text.contains("ZONES") && text.contains("VOICES")),
        "the LCD strip"
    );
    assert!(
        harness
            .query_all_by(|node| node.label().is_some_and(|l| l.starts_with("A01 ")))
            .count()
            >= 1,
        "the program list"
    );
    assert!(
        panel_node(&harness, "Import…", egui::accesskit::Role::Button).is_some(),
        "the zone map"
    );
    let t2 = texts
        .iter()
        .find(|(text, _)| text == "T2")
        .map(|(_, rect)| *rect)
        .expect("the part strips");
    let index = param_index(&harness, track, "T2 level");
    let before = instrument_values(&harness, track)[index];
    click_at(
        &mut harness,
        t2.center_bottom() + egui::vec2(0.0, 12.0),
        Modifiers::NONE,
    );
    frames(&mut harness, 2);
    assert_ne!(
        instrument_values(&harness, track)[index],
        before,
        "T2 level follows the click"
    );
    check_header_and_mod(&mut harness, track, "Workstation");
}

/// W-055: the Session header shows the full track name on its own line:
/// the instrument, its badge and the arm button are on the line under it.
#[test]
fn the_session_header_shows_the_full_track_name() {
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_supernova::ID);
    controller_mut(&mut harness)
        .rename_track(track, "Supernova")
        .unwrap();
    frames(&mut harness, 4);
    let name = format!("{track} Supernova");
    let texts = texts_in(&harness, harness.state().layout_rects.0);
    let header = texts
        .iter()
        .find(|(text, _)| *text == name)
        .map(|(_, rect)| *rect)
        .unwrap_or_else(|| panic!("the full name {name}"));
    let badge = texts
        .iter()
        .find(|(text, rect)| text == "SN" && rect.top() >= header.bottom() - 1.0)
        .expect("the badge under the name");
    assert!(badge.1.left() > header.left());
}

/// U-1: the interface size 150 % makes the Session header 1.5 times higher on
/// the screen, and the tab bar still fits a window of 1400 screen points.
#[test]
fn interface_size_150_makes_the_session_header_larger_and_the_tabs_fit() {
    let normal = window();
    let height = normal.state().session.header_height();
    assert!(height > 0.0);
    drop(normal);
    let mut harness = window_with(|s| s.zoom = 1.5);
    // The window keeps its size on the screen: it has fewer points.
    harness.set_size(SIZE / 1.5);
    frames(&mut harness, 3);
    let zoom = harness.ctx.zoom_factor();
    assert!((zoom - 1.5).abs() < 1e-6, "zoom {zoom}");
    let zoomed = harness.state().session.header_height() * harness.ctx.pixels_per_point();
    assert!(
        (zoomed / height - 1.5).abs() < 0.05,
        "header {height} → {zoomed} screen points"
    );
    assert!(rects_of(&harness, "»").is_empty(), "no overflow menu");
    let all = Rect::from_min_size(Pos2::ZERO, SIZE / 1.5);
    let tabs: Vec<Rect> = harness
        .query_all_by(|node| node.role() == egui::accesskit::Role::Tab)
        .map(|node| node.rect())
        .collect();
    assert_eq!(tabs.len(), 3);
    assert!(tabs.iter().all(|tab| all.contains_rect(*tab)), "{tabs:?}");
}

/// U-1: Ctrl+Alt+= and Ctrl+Alt+- change the interface size in steps of
/// 10 %, Ctrl+Alt+0 sets 100 %. Ctrl+= stays the timeline zoom.
#[test]
fn interface_size_keys_change_the_zoom_and_keep_the_timeline_keys() {
    let mut harness = window();
    let ctrl_alt = Modifiers::COMMAND | Modifiers::ALT;
    press_key(&mut harness, Key::Equals, ctrl_alt);
    press_key(&mut harness, Key::Equals, ctrl_alt);
    let zoom = harness.state().settings.saved().zoom;
    assert!((zoom - 1.2).abs() < 1e-6, "zoom {zoom}");
    assert!((harness.ctx.zoom_factor() - 1.2).abs() < 1e-6);
    press_key(&mut harness, Key::Minus, ctrl_alt);
    assert!((harness.state().settings.saved().zoom - 1.1).abs() < 1e-6);
    press_key(&mut harness, Key::Num0, ctrl_alt);
    assert_eq!(harness.state().settings.saved().zoom, 1.0);
    press_key(&mut harness, Key::Equals, Modifiers::COMMAND);
    assert_eq!(harness.state().settings.saved().zoom, 1.0);
    assert_eq!(harness.ctx.zoom_factor(), 1.0);
}

/// U-2: F11 sends the full screen command, and the View menu has the item.
#[test]
fn f11_sends_the_full_screen_command() {
    let mut harness = window();
    // Play the events frame by frame: tell if a frame asked for full screen.
    let asks_fullscreen = |harness: &mut Harness<'static, SounderApp>,
                           events: VecDeque<Vec<Event>>| {
        let mut asked = false;
        for list in events {
            harness.input_mut().events.extend(list);
            frames(harness, 1);
            asked |= harness.output().viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&egui::ViewportCommand::Fullscreen(true));
        }
        asked
    };
    let keys = ui_driver::key_events(Key::F11, Modifiers::NONE);
    assert!(asks_fullscreen(&mut harness, keys), "F11");
    click_exact(&mut harness, "View");
    let item = *rects_of(&harness, "Full screen F11")
        .first()
        .expect("the menu item");
    let click = ui_driver::click_events(item.center(), PointerButton::Primary, Modifiers::NONE, 1);
    assert!(asks_fullscreen(&mut harness, click), "View → Full screen");
}

/// U-6: an empty project shows the recent projects as buttons, and a click
/// opens the project.
#[test]
fn a_recent_project_button_opens_the_project() {
    let dir = sounder_test_dir::TestDir::new("recent");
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
    assert!(controller(&harness).project().tracks().is_empty());
    click_exact(&mut harness, "Recent song");
    // The new project of the test has changes: the window asks first.
    if harness.state().file.pending.is_some() {
        click_exact(&mut harness, "Do not save");
    }
    assert_eq!(controller(&harness).project_path(), Some(path.as_path()));
    assert_eq!(controller(&harness).project().tracks().len(), 1);
}

/// Give the first two tracks of the Session grid.
fn first_two_tracks(harness: &Harness<'static, SounderApp>) -> [TrackId; 2] {
    let project = controller(harness).project();
    let shown: Vec<TrackId> = project
        .tracks()
        .iter()
        .filter(|t| !project.is_hidden(t.id))
        .map(|t| t.id)
        .collect();
    [shown[0], shown[1]]
}

/// Give the button `label` in the Session header of `track`: in the column
/// of the track, above the first slot.
fn session_header_button(
    harness: &Harness<'static, SounderApp>,
    label: &str,
    track: TrackId,
) -> Rect {
    let slot = harness
        .state()
        .session
        .slot_rect((track, 0))
        .expect("the first slot shows");
    rects_of(harness, label)
        .into_iter()
        .find(|r| slot.x_range().contains(r.center().x) && r.bottom() <= slot.top())
        .unwrap_or_else(|| panic!("the Session header of {track} has {label}"))
}

/// U-3: S in a Session header solos the track, Ctrl+click on a second S
/// leaves one solo, M mutes the track.
#[test]
fn session_header_solo_ctrl_click_and_mute() {
    let mut harness = window();
    let tracks = first_two_tracks(&harness);
    let channel = |h: &Harness<'static, SounderApp>, track: TrackId| {
        controller(h).project().track(track).unwrap().channel
    };
    let solo = session_header_button(&harness, "S", tracks[0]);
    click_at(&mut harness, solo.center(), Modifiers::NONE);
    assert!(channel(&harness, tracks[0]).solo);
    let solo = session_header_button(&harness, "S", tracks[1]);
    click_at(&mut harness, solo.center(), Modifiers::COMMAND);
    assert!(!channel(&harness, tracks[0]).solo && channel(&harness, tracks[1]).solo);
    let mute = session_header_button(&harness, "M", tracks[0]);
    click_at(&mut harness, mute.center(), Modifiers::NONE);
    assert!(channel(&harness, tracks[0]).mute);
}

/// U-3: the M buttons of the Session, Arrangement and Mixer views give one hint.
#[test]
fn the_three_views_give_the_same_mute_hint() {
    let mut harness = window();
    for view in [View::Session, View::Arrangement, View::Mixer] {
        harness.state_mut().view = view;
        frames(&mut harness, 3);
        let area = harness.state().layout_rects.0;
        let mute = rects_of(&harness, "M")
            .into_iter()
            .find(|r| area.contains(r.center()))
            .unwrap_or_else(|| panic!("{view:?} has an M button"));
        play(
            &mut harness,
            VecDeque::from([vec![Event::PointerMoved(mute.center())]]),
        );
        frames(&mut harness, 2);
        assert_eq!(
            harness.state().info_text.as_deref(),
            Some(super::track_controls::MUTE_HINT),
            "{view:?}"
        );
    }
}

/// U-3: the mixer row shows a volume slider under each column and keeps the
/// column widths. A drag of the slider changes the volume of the track.
#[test]
fn the_mixer_row_keeps_the_columns_and_sets_the_volume() {
    let mut harness = short_panel_window();
    let tracks = first_two_tracks(&harness);
    let before = harness.state().session.slot_rect((tracks[1], 0)).unwrap();
    click_exact(&mut harness, "Mixer row");
    frames(&mut harness, 2);
    assert!(harness.state().session.mixer_row);
    assert_eq!(
        harness.state().session.slot_rect((tracks[1], 0)),
        Some(before)
    );
    let column = harness.state().session.slot_rect((tracks[0], 0)).unwrap();
    let area = harness.state().layout_rects.0;
    let volume = |h: &Harness<'static, SounderApp>| {
        controller(h)
            .project()
            .track(tracks[0])
            .unwrap()
            .channel
            .volume
    };
    let old = volume(&harness);
    let slider = harness
        .query_all_by(|node| node.role() == egui::accesskit::Role::Slider)
        .map(|node| node.rect())
        .filter(|r| area.contains(r.center()) && r.top() > column.bottom())
        .find(|r| column.x_range().contains(r.center().x))
        .expect("a volume slider under the first column");
    let from = slider.center();
    play(
        &mut harness,
        ui_driver::drag_events(from, from - Vec2::new(30.0, 0.0), Modifiers::NONE),
    );
    frames(&mut harness, 2);
    assert!(volume(&harness) < old, "{old} → {}", volume(&harness));
}

/// U-4: Right moves the selected slot to the next track and Enter launches
/// it. Down moves the row and the selected scene follows. Left of the first
/// track is the scene column: Enter launches the scene.
#[test]
fn arrow_keys_move_the_slot_and_enter_launches_it() {
    let mut harness = window();
    let tracks = first_two_tracks(&harness);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    assert_eq!(
        harness.state().session.selection(),
        (Some((tracks[0], 0)), None)
    );
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    assert_eq!(
        harness.state().session.selection(),
        (Some((tracks[1], 0)), None)
    );
    controller_mut(&mut harness).sent.clear();
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    let press = format!("{:?}", sounder_engine::Command::PressSlot(tracks[1], 0));
    assert!(
        controller(&harness).sent.contains(&press),
        "{:?}",
        controller(&harness).sent
    );

    press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(
        harness.state().session.selection(),
        (Some((tracks[1], 1)), None)
    );
    assert_eq!(controller(&harness).selected_scene(), 1);
    press_key(&mut harness, Key::ArrowLeft, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowLeft, Modifiers::NONE);
    assert_eq!(harness.state().session.selection(), (None, None));
    controller_mut(&mut harness).sent.clear();
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert!(
        controller(&harness)
            .sent
            .iter()
            .any(|c| c.starts_with("LaunchScene(1,")),
        "{:?}",
        controller(&harness).sent
    );
}

/// U-4: Shift and the arrow keys select 2 × 2 slots. Delete empties the
/// four slots as one undo step, Ctrl+C and Ctrl+V copy the block to the
/// free rows under it.
#[test]
fn a_block_of_slots_clears_as_one_undo_step_and_pastes() {
    let (mut harness, tracks) = midi_window();
    {
        let controller = controller_mut(&mut harness);
        controller.add_scenes_until(2);
        for track in tracks {
            for row in 0..2 {
                controller.insert_midi_clip(track, row, Some(1)).unwrap();
            }
        }
    }
    harness.state_mut().view = View::Session;
    frames(&mut harness, 3);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowRight, Modifiers::SHIFT);
    press_key(&mut harness, Key::ArrowDown, Modifiers::SHIFT);
    assert_eq!(
        harness.state().session.selection(),
        (Some((tracks[1], 1)), Some((tracks[0], 0)))
    );
    let full = |h: &Harness<'static, SounderApp>, rows: std::ops::Range<usize>| {
        rows.flat_map(|row| tracks.map(|track| (track, row)))
            .filter(|&(track, row)| controller(h).project().slot(track, row).is_some())
            .count()
    };
    press_key(&mut harness, Key::C, Modifiers::COMMAND);
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    assert_eq!(full(&harness, 0..2), 0);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    assert_eq!(full(&harness, 0..2), 4);

    press_key(&mut harness, Key::ArrowLeft, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(
        harness.state().session.selection(),
        (Some((tracks[0], 2)), None)
    );
    press_key(&mut harness, Key::V, Modifiers::COMMAND);
    assert_eq!(controller(&harness).project().scenes().len(), 4);
    assert_eq!(full(&harness, 2..4), 4);
}

/// Press the primary button at `from`, move to `rest` in steps, hold the
/// button there for `hold` frames, then move to `to` and release.
fn drag_with_rest(
    harness: &mut Harness<'static, SounderApp>,
    (from, rest, to): (Pos2, Pos2, Pos2),
    hold: usize,
) {
    let mut events = ui_driver::drag_events(from, rest, Modifiers::NONE);
    // Keep the press and the moves: the release comes at `to`.
    let tail = events.split_off(events.len() - 2);
    for _ in 0..hold {
        events.push_back(Vec::new());
    }
    for step in 1..=4 {
        events.push_back(vec![Event::PointerMoved(rest.lerp(to, step as f32 / 4.0))]);
    }
    events.extend(tail.into_iter().map(|frame| {
        frame
            .into_iter()
            .map(|event| match event {
                Event::PointerButton {
                    button, modifiers, ..
                } => Event::PointerButton {
                    pos: to,
                    button,
                    pressed: false,
                    modifiers,
                },
                other => other,
            })
            .collect()
    }));
    play(harness, events);
}

/// Phase 121 (U-5): Ctrl+Shift+L sets the loop to the time selection on the
/// grid and turns it on. In the Session view it takes the length of the
/// selected slot clip.
#[test]
fn ctrl_shift_l_loops_the_time_selection_and_the_slot_clip() {
    let (mut harness, tracks) = midi_window();
    controller_mut(&mut harness).set_loop_enabled(false);
    let bar = 3840.0;
    // Bars 3 and 4: from the start of bar 3 to the start of bar 5.
    let row = harness
        .state()
        .arrangement
        .timeline_rect(tracks[0], 2.0 * bar, 4.0 * bar)
        .expect("the row shows");
    drag(&mut harness, row.left_center(), row.right_center());
    press_key(&mut harness, Key::L, Modifiers::COMMAND | Modifiers::SHIFT);
    let settings = controller(&harness).settings();
    assert_eq!(settings.loop_range.start(), 2.0 * bar);
    assert_eq!(
        settings.loop_range.end() - settings.loop_range.start(),
        2.0 * bar
    );
    assert!(settings.loop_enabled);
    // Ctrl+L still turns the loop off.
    press_key(&mut harness, Key::L, Modifiers::COMMAND);
    assert!(!controller(&harness).settings().loop_enabled);

    // A slot clip of two bars in the Session view.
    {
        let controller = controller_mut(&mut harness);
        controller.add_scenes_until(1);
        controller.insert_midi_clip(tracks[1], 0, Some(1)).unwrap();
        controller
            .set_midi_clip_length(crate::controller::ClipRef::Slot(tracks[1], 0), 2.0 * bar)
            .unwrap();
    }
    harness.state_mut().view = View::Session;
    frames(&mut harness, 3);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    assert_eq!(harness.state().session.selection().0, Some((tracks[1], 0)));
    press_key(&mut harness, Key::L, Modifiers::COMMAND | Modifiers::SHIFT);
    let settings = controller(&harness).settings();
    assert_eq!(settings.loop_range.start(), 2.0 * bar);
    assert_eq!(settings.loop_range.end(), 4.0 * bar);
    assert!(settings.loop_enabled);
}

/// Phase 121 (U-7): a drag on the bottom edge of a track header changes the
/// height of the track, the project keeps it and the next track moves down.
#[test]
fn a_drag_on_the_bottom_edge_of_a_track_header_changes_its_height() {
    let (mut harness, tracks) = midi_window();
    let rect = |h: &Harness<'static, SounderApp>, track| {
        h.state()
            .arrangement
            .row_rect(track)
            .expect("the row shows")
    };
    let (first, second) = (rect(&harness, tracks[0]), rect(&harness, tracks[1]));
    let edge = Pos2::new(first.left() + 60.0, first.bottom() - 2.0);
    drag(&mut harness, edge, edge + Vec2::new(0.0, 30.0));
    frames(&mut harness, 1);
    let height = first.height() + 30.0;
    assert_eq!(rect(&harness, tracks[0]).height(), height);
    assert_eq!(rect(&harness, tracks[1]).top(), second.top() + 30.0);
    let project = controller(&harness).project();
    assert_eq!(project.track(tracks[0]).unwrap().height, Some(height));
    assert_eq!(project.track(tracks[1]).unwrap().height, None);
}

/// Phase 121 (U-7): "Fit tracks" with 12 tracks fills the timeline height,
/// and a low track shows only its name.
#[test]
fn fit_tracks_with_12_tracks_fills_the_timeline_height() {
    let (mut harness, mut tracks) = {
        let (harness, tracks) = midi_window();
        (harness, tracks.to_vec())
    };
    for _ in 0..10 {
        let controller = controller_mut(&mut harness);
        let track = controller
            .add_track(crate::controller::NewTrack::Midi(None), None)
            .unwrap();
        tracks.push(track);
    }
    // A low detail area: the 12 tracks need 288 points at the smallest height.
    let ctx = harness.ctx.clone();
    harness.state_mut().set_panel_height(&ctx, 120.0);
    frames(&mut harness, 2);
    click_exact(&mut harness, "↕ Fit");
    frames(&mut harness, 1);
    let arrangement = &harness.state().arrangement;
    let rows: Vec<Rect> = tracks
        .iter()
        .map(|t| arrangement.row_rect(*t).expect("the row shows"))
        .collect();
    let total: f32 = rows.iter().map(Rect::height).sum();
    let timeline = arrangement.timeline;
    assert!(
        (total - timeline.height()).abs() < 1.0,
        "{total} {timeline:?}"
    );
    assert!((rows[0].top() - timeline.top()).abs() < 1.0);
    // Each track is lower than the 48 points of the buttons: no "A" button shows.
    assert!(rows[0].height() < 48.0, "{rows:?}");
    assert!(rects_of(&harness, "A").is_empty());
}

/// Phase 121 (U-9): a browser drag that rests on the Mixer tab makes it active.
#[test]
fn a_drag_that_rests_on_a_tab_activates_it() {
    let mut harness = window();
    find_in_browser(&mut harness, "EQ");
    let from = rects_of(&harness, "EQ")[0].center();
    let mixer = rects_of(&harness, "Mixer")[0].center();
    let away = rects_of(&harness, "EQ")[0].center();
    drag_with_rest(&mut harness, (from, mixer, away), 30);
    assert_eq!(harness.state().view, View::Mixer);
}

/// Phase 121 (U-9): a clip drag from the Arrangement into a Session slot
/// makes a copy, and a slot drag onto an Arrangement track row puts the
/// clip there. The drags rest on the view tabs.
#[test]
fn clips_go_between_the_arrangement_and_the_session_by_a_drag() {
    let (mut harness, tracks) = midi_window();
    controller_mut(&mut harness).add_scenes_until(2);
    frames(&mut harness, 2);
    let clip = controller(&harness).project().tracks()[0].clips[0].id;
    let from = timeline_clip(&harness, clip).center();
    let session = rects_of(&harness, "Session")[0].center();
    // The slot of track 2 in scene 2: its place in the Session view.
    harness.state_mut().view = View::Session;
    frames(&mut harness, 2);
    let slot = harness
        .state()
        .session
        .slot_rect((tracks[1], 1))
        .expect("the slot shows")
        .center();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    drag_with_rest(&mut harness, (from, session, slot), 30);
    assert_eq!(harness.state().view, View::Session);
    let project = controller(&harness).project();
    let copy = project.slot(tracks[1], 1).expect("the slot has the copy");
    assert_eq!(copy.clip.midi().unwrap().length(), 3840.0);
    // The arrangement clip stays.
    assert_eq!(project.tracks()[0].clips.len(), 1);
    assert_eq!(project.tracks()[0].clips[0].start(), 0.0);

    // The slot back to bar 3 of track 1.
    let arrangement = rects_of(&harness, "Arrangement")[0].center();
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let target = harness
        .state()
        .arrangement
        .timeline_rect(tracks[0], 2.0 * 3840.0, 3.0 * 3840.0)
        .expect("the row shows")
        .left_center();
    harness.state_mut().view = View::Session;
    frames(&mut harness, 2);
    let slot = harness
        .state()
        .session
        .slot_rect((tracks[1], 1))
        .expect("the slot shows")
        .center();
    drag_with_rest(&mut harness, (slot, arrangement, target), 30);
    assert_eq!(harness.state().view, View::Arrangement);
    let starts: Vec<f64> = controller(&harness).project().tracks()[0]
        .clips
        .iter()
        .map(|c| c.start())
        .collect();
    assert_eq!(starts, [0.0, 2.0 * 3840.0]);
}

/// The frames of each row of [`frame_budget`].
const BUDGET_FRAMES: usize = 200;

/// Run [`BUDGET_FRAMES`] frames after a short warm-up and give the mean `ui`
/// time of the app (the Sounder code of one frame) in ms.
fn mean_ui_ms(harness: &mut Harness<'static, SounderApp>) -> f64 {
    frames(harness, 10);
    let total: f64 = (0..BUDGET_FRAMES)
        .map(|_| {
            frames(harness, 1);
            harness.state().last_ui.as_secs_f64() * 1000.0
        })
        .sum();
    total / BUDGET_FRAMES as f64
}

/// The tracks of [`many_tracks_window`].
const MANY_TRACKS: usize = 64;

/// Make a window of the Arrangement view with [`MANY_TRACKS`] tracks, so high
/// that each track header shows. Each track is heavy: the headers show their load.
fn many_tracks_window() -> Harness<'static, SounderApp> {
    let mut harness = window();
    let live = controller_mut(&mut harness);
    while live.project().tracks().len() < MANY_TRACKS {
        live.add_track(crate::controller::NewTrack::Midi(None), None)
            .expect("the track comes");
    }
    let ids: Vec<TrackId> = live.project().tracks().iter().map(|t| t.id).collect();
    let later = std::time::Instant::now() + Duration::from_secs(60);
    for id in ids {
        live.cpu_load_mut().add_track(id, 0.2, later);
    }
    harness.state_mut().view = View::Arrangement;
    harness.set_size(Vec2::new(1920.0, 5000.0));
    frames(&mut harness, 5);
    assert_eq!(rects_of(&harness, "CPU 20 %").len(), MANY_TRACKS);
    harness
}

/// P-4: the mean `ui` time of the demo in each view (budget 1.5 ms) and with
/// each synth window in the device area (budget 2.5 ms). Prints a table.
/// A timing test: run it with `cargo test --release -- --ignored frame_budget`.
#[test]
#[ignore = "a timing test: cargo test --release -- --ignored frame_budget"]
fn frame_budget() {
    const VIEW_BUDGET: f64 = 1.5;
    const SYNTH_BUDGET: f64 = 2.5;
    /// All headers show, in a window that no screen has: the worst case.
    const MANY_TRACKS_BUDGET: f64 = 2.5;
    let mut harness = window();
    let mut rows = Vec::new();
    for view in [View::Session, View::Arrangement, View::Mixer] {
        harness.state_mut().view = view;
        rows.push((
            format!("View {view:?}"),
            mean_ui_ms(&mut harness),
            VIEW_BUDGET,
        ));
    }
    harness.state_mut().view = View::Session;
    each_synth(&mut harness, |harness, _, synth| {
        rows.push((format!("Synth {synth}"), mean_ui_ms(harness), SYNTH_BUDGET));
    });
    let mut harness = many_tracks_window();
    rows.push((
        format!("View Arrangement, {MANY_TRACKS} tracks"),
        mean_ui_ms(&mut harness),
        MANY_TRACKS_BUDGET,
    ));
    let (mut harness, ..) = space::step_window();
    rows.push((
        "Step view, 8 bars".to_owned(),
        mean_ui_ms(&mut harness),
        VIEW_BUDGET,
    ));
    let mut harness = space::jcore_mixer(Vec2::new(1900.0, 1000.0));
    rows.push((
        "Mixer, 22 channels".to_owned(),
        mean_ui_ms(&mut harness),
        VIEW_BUDGET,
    ));
    click_exact(&mut harness, "Fit all");
    rows.push((
        "Mixer, 22 channels, Fit all".to_owned(),
        mean_ui_ms(&mut harness),
        VIEW_BUDGET,
    ));
    let modes = [
        LightMode::Off,
        LightMode::Pulse,
        LightMode::Breathing,
        LightMode::Strobe,
    ];
    let source = sounder_engine::Source::Arrangement;
    controller_mut(&mut harness).report_source_for_tests(source, true, 0.0);
    for mode in modes {
        (harness.state_mut()).update_settings(|saved| saved.line_light.set_mode(mode));
        rows.push((
            format!("Mixer that plays, lines {mode:?}"),
            mean_ui_ms(&mut harness),
            VIEW_BUDGET,
        ));
    }
    println!("| Window | Mean ui (ms) | Budget (ms) |\n|---|---|---|");
    for (name, mean, budget) in &rows {
        let mark = if mean > budget { " OVER" } else { "" };
        println!("| {name} | {mean:.2}{mark} | {budget} |");
    }
    let over: Vec<&String> = (rows.iter())
        .filter(|(_, mean, budget)| mean > budget)
        .map(|(name, ..)| name)
        .collect();
    assert!(over.is_empty(), "over the budget: {over:?}");
}

/// Phase 129 (S-10): a synth panel draws at the rate of the voice dots only
/// while its synth sounds. A note and its release ask for frames, a silent
/// synth waits for the idle frame of the window.
#[test]
fn a_synth_panel_draws_frames_only_while_its_synth_sounds() {
    use sounder_engine::InstrumentStatus;
    let delay = |harness: &Harness<'static, SounderApp>| {
        harness.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay
    };
    let idle = Duration::from_secs(1);
    let quiet = InstrumentStatus {
        peak: 0.0,
        voices: 0,
        notes: false,
        load: 0.0,
        display: 0.0,
        held: 0,
        started: 0,
    };
    let note = InstrumentStatus {
        voices: 1,
        notes: true,
        held: 1 << 60,
        started: 1 << 60,
        ..quiet
    };
    let release = InstrumentStatus { peak: 0.2, ..quiet };
    let mut harness = window();
    each_synth(&mut harness, |harness, track, synth| {
        // Synth (classic) has no voice dots.
        if synth == "Synth" {
            return;
        }
        wait_for(harness, &format!("{synth}: an idle panel"), |h| {
            delay(h) > idle
        });
        controller_mut(harness).report_instrument(track, note);
        frames(harness, 2);
        assert!(
            delay(harness) < Duration::from_millis(40),
            "{synth}: a note"
        );
        // The release sounds: the dots of the ended note still move.
        controller_mut(harness).report_instrument(track, release);
        frames(harness, 2);
        assert!(
            delay(harness) < Duration::from_millis(40),
            "{synth}: a release"
        );
        controller_mut(harness).report_instrument(track, quiet);
        // A background thread can ask for one more frame: a few frames, but
        // far fewer than the 12 s that an ended note keeps at most.
        let rests = (0..10).any(|_| {
            frames(harness, 1);
            delay(harness) > idle
        });
        assert!(rests, "{synth}: silent after the note");
    });
}

/// Give the controls inside `area` as (role and label, rectangle), in the
/// order of the AccessKit tree. Texts are left out: their width follows
/// their text, but no control may move with it. The handles on the pictures of
/// a drum pad are left out too: their place is their value.
fn control_rects(harness: &Harness<'static, SounderApp>, area: Rect) -> Vec<(String, Rect)> {
    use egui::accesskit::Role;
    harness
        .query_all_by(|node| !matches!(node.role(), Role::Label | Role::TextRun | Role::Window))
        .filter(|node| node.accesskit_node().bounding_box().is_some())
        .filter(|node| node.rect().is_positive() && area.contains_rect(node.rect()))
        .map(|node| {
            let label = node.accesskit_node().label().unwrap_or_default();
            (
                format!("{:?} '{label}'", node.accesskit_node().role()),
                node.rect(),
            )
        })
        .filter(|(name, _)| !name.ends_with(" handle'"))
        .collect()
}

/// Check that the controls in `area` have the rectangles of `before`
/// within 0.5 points.
fn assert_same_rects(
    harness: &Harness<'static, SounderApp>,
    area: Rect,
    before: &[(String, Rect)],
    what: &str,
) {
    let after = control_rects(harness, area);
    assert_eq!(before.len(), after.len(), "{what}: the number of controls");
    let moved: Vec<String> = before
        .iter()
        .zip(&after)
        .filter(|((_, a), (_, b))| (a.min - b.min).length() > 0.5 || (a.max - b.max).length() > 0.5)
        .map(|((name, a), (_, b))| format!("{name}: {a:?} -> {b:?}"))
        .collect();
    assert!(moved.is_empty(), "{what}: {moved:#?}");
}

/// Give the horizontal sliders inside `area`, from the top.
fn plain_sliders(harness: &Harness<'static, SounderApp>, area: Rect) -> Vec<Rect> {
    let mut sliders: Vec<Rect> = controls(harness)
        .into_iter()
        .filter(|(_, role, rect)| {
            *role == egui::Role::Slider
                && rect.width() > rect.height() * 1.3
                && area.contains_rect(*rect)
        })
        .map(|(_, _, rect)| rect)
        .collect();
    sliders.sort_by(|a, b| a.top().total_cmp(&b.top()));
    sliders
}

/// Phase 125 (L-0 to L-7): the controls of the device panel and of the
/// mixer keep their rectangles while values change: a note on and off with
/// the keys (voices, CPU load and peak change), a knob drag, a drag of a
/// route amount, of a pan slider and of a send to `-inf`.
#[test]
fn controls_keep_their_rects_while_values_change() {
    use crate::controller::mods::ModOwner;
    use sounder_engine::InstrumentStatus;
    use sounder_modkit::Route;

    let quiet = InstrumentStatus {
        peak: 0.0,
        voices: 0,
        notes: false,
        load: 0.0,
        display: 0.0,
        held: 0,
        started: 0,
    };
    let busy = InstrumentStatus {
        peak: 0.9,
        voices: 12,
        notes: true,
        load: 0.234,
        held: 1 << 60,
        started: 1 << 60,
        ..quiet
    };
    let key = |pressed| Event::Key {
        key: Key::A,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let mut harness = window();
    harness.state_mut().view = View::Mixer;
    harness.state_mut().set_detail_hidden(false);
    frames(&mut harness, 4);
    let view = harness.state().layout_rects.0;
    let before = control_rects(&harness, view);
    let left = |list: Vec<Rect>| {
        let first = list
            .into_iter()
            .min_by(|a, b| a.left().total_cmp(&b.left()));
        first.expect("the first strip")
    };
    let ret = controller(&harness).project().returns()[0].name.clone();
    let send = left(rects_of(&harness, &format!("Send to {ret}")));
    let pan = left(rects_of(&harness, "Pan"));
    let full = egui::vec2(view.width() * 0.2, 0.0);
    drag(&mut harness, pan.center(), pan.center() - full);
    frames(&mut harness, 3);
    assert_same_rects(&harness, view, &before, "pan drag");
    // The first track has no send: up to the top first, then down to `-inf`.
    drag(&mut harness, send.center(), send.center() + full);
    frames(&mut harness, 3);
    assert_same_rects(&harness, view, &before, "send drag up");
    let level = |h: &Harness<'static, SounderApp>| {
        let first = &controller(h).project().tracks()[0];
        first.sends.first().map(|send| send.level)
    };
    assert!(level(&harness).is_some_and(|level| level > 1.0));
    drag(&mut harness, send.center(), send.center() - full);
    frames(&mut harness, 3);
    assert_same_rects(&harness, view, &before, "send drag to -inf");
    assert_eq!(level(&harness), Some(0.0));
    assert_eq!(controller(&harness).project().tracks()[0].channel.pan, -1.0);
    // The volume, the meters and the held peak of a loud channel.
    let first = ChannelTarget::Track(controller(&harness).project().tracks()[0].id);
    for db in [-59.9, 12.0] {
        let volume = sounder_engine::ChannelParam::Volume(sounder_ui::level::fader_to_gain(db));
        let live = controller_mut(&mut harness);
        live.set_channel(first, volume).unwrap();
        live.report_peak(first, [2.5, 0.1]);
        frames(&mut harness, 3);
        assert_same_rects(&harness, view, &before, "volume and peak");
    }
    harness.state_mut().view = View::Session;
    let mut tracks = Vec::new();
    for (id, cutoff) in [
        (sounder_supernova::ID, sounder_supernova::index::CUTOFF),
        (sounder_mono::ID, sounder_mono::index::CUTOFF),
    ] {
        let track = plugin_track(&mut harness, id);
        tracks.push(track);
        controller_mut(&mut harness)
            .add_mod_route(
                ModOwner::Track(track),
                Route::new(Source::Lfo(0), cutoff as u16, 0.05),
            )
            .unwrap();
        frames(&mut harness, 3);
        let panel = harness.state().layout_rects.1;
        let before = control_rects(&harness, panel);
        assert!(before.len() > 20, "{id}: {before:?}");

        harness.input_mut().events.push(key(true));
        controller_mut(&mut harness).report_instrument(track, busy);
        frames(&mut harness, 3);
        assert_same_rects(&harness, panel, &before, &format!("{id}: note on"));
        harness.input_mut().events.push(key(false));
        controller_mut(&mut harness).report_instrument(track, quiet);
        frames(&mut harness, 3);
        assert_same_rects(&harness, panel, &before, &format!("{id}: note off"));

        let knob = controls(&harness)
            .into_iter()
            .find(|(_, role, rect)| {
                *role == egui::Role::Slider && rect.height() > 50.0 && panel.contains_rect(*rect)
            })
            .map(|(_, _, rect)| rect)
            .expect("a knob");
        drag(
            &mut harness,
            knob.center(),
            knob.center() - egui::vec2(0.0, 40.0),
        );
        frames(&mut harness, 3);
        assert_same_rects(&harness, panel, &before, &format!("{id}: knob drag"));
    }

    // The route list of the Mod page of Supernova.
    harness
        .state_mut()
        .devices
        .show_channel(sounder_engine::ChannelTarget::Track(tracks[0]));
    frames(&mut harness, 3);
    let mod_tab = *rects_of(&harness, "Mod").last().expect("the Mod tab");
    click_at(&mut harness, mod_tab.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    let panel = harness.state().layout_rects.1;
    let before = control_rects(&harness, panel);
    let amount = *plain_sliders(&harness, panel)
        .last()
        .expect("the route amount");
    drag(
        &mut harness,
        amount.center(),
        amount.right_center() + egui::vec2(40.0, 0.0),
    );
    frames(&mut harness, 3);
    assert_same_rects(&harness, panel, &before, "route amount drag");
    let nova = ModOwner::Track(tracks[0]);
    let routes = controller(&harness)
        .mods(nova)
        .unwrap()
        .mods
        .into_owned()
        .routes;
    assert_eq!(routes[0].amount, 1.0);
}

/// Add a Supernova track, show its Filter page and give the track, the
/// rectangle of the Cutoff knob and of LFO 1 in the source rail.
fn supernova_filter_page(harness: &mut Harness<'static, SounderApp>) -> (TrackId, Rect, Rect) {
    let track = plugin_track(harness, sounder_supernova::ID);
    synth_ui::set_plugin_page(&harness.ctx, track, 2);
    frames(harness, 3);
    let cutoff = rects_of(harness, "Cutoff")[0];
    let lfo = rail_cell(harness, "LFO 1").expect("the rail lists LFO 1");
    (track, cutoff, lfo)
}

/// Give the amounts of the kit routes of the instrument of `track`.
fn kit_amounts(harness: &Harness<'static, SounderApp>, track: TrackId) -> Vec<f32> {
    let place = controller(harness)
        .mods(crate::controller::mods::ModOwner::Track(track))
        .unwrap();
    place.mods.routes.iter().map(|route| route.amount).collect()
}

/// Give the value of the Cutoff parameter of the Supernova of `track`.
fn cutoff_value(harness: &Harness<'static, SounderApp>, track: TrackId) -> Option<f32> {
    instrument_values(harness, track)
        .get(sounder_supernova::index::CUTOFF)
        .copied()
}

/// Drag from `from` by `up` points with `modifiers`.
fn drag_up(harness: &mut Harness<'static, SounderApp>, from: Pos2, up: f32, modifiers: Modifiers) {
    let to = from - egui::vec2(0.0, up);
    play(harness, ui_driver::drag_events(from, to, modifiers));
    frames(harness, 2);
}

/// Give the label of the rows of the card that name its route.
fn card_title(harness: &Harness<'static, SounderApp>, title: &str) -> bool {
    mod_card::card_rect(&harness.ctx).is_some_and(|card| {
        rects_of(harness, title)
            .iter()
            .any(|rect| card.contains_rect(*rect))
    })
}

/// M-1, M-2, M-8: a drop of LFO 1 on Cutoff opens the depth mode and the card.
/// A drag of 40 points up changes the depth from 50 % to 75 % and not the
/// value. Undo takes back the depth drag first and then the route, and the
/// card closes with its route. No control of the panel moves.
#[test]
fn a_drop_of_a_source_opens_the_depth_mode_and_undo_goes_back_in_two_steps() {
    let mut harness = window();
    let (track, cutoff, lfo) = supernova_filter_page(&mut harness);
    let value = cutoff_value(&harness, track);
    let panel = harness.state().layout_rects.1;
    let knobs = panel_knobs(&harness);
    let steps = controller(&harness).history_labels().0.len();
    drag(&mut harness, lfo.center(), cutoff.center());
    frames(&mut harness, 2);
    assert_eq!(kit_amounts(&harness, track), [0.5]);
    assert!(mod_card::depth_mode(&harness.ctx));
    assert!(card_title(&harness, "LFO 1 → Cutoff"));
    let card = mod_card::card_rect(&harness.ctx).unwrap();
    assert!(!card.intersects(cutoff), "{card:?} covers {cutoff:?}");
    assert!(harness.ctx.content_rect().contains_rect(card));

    drag_up(&mut harness, cutoff.center(), 40.0, Modifiers::NONE);
    let amount = kit_amounts(&harness, track)[0];
    assert!((amount - 0.75).abs() < 0.01, "{amount}");
    // Shift: a tenth of the speed.
    drag_up(&mut harness, cutoff.center(), 40.0, Modifiers::SHIFT);
    let fine = kit_amounts(&harness, track)[0];
    assert!((fine - amount - 0.025).abs() < 0.01, "{amount} {fine}");
    assert_eq!(cutoff_value(&harness, track), value, "the value stays");
    assert_eq!(panel_knobs(&harness), knobs, "no knob moves");
    assert_eq!(harness.state().layout_rects.1, panel);
    assert_eq!(
        controller(&harness).history_labels().0.len(),
        steps + 2,
        "the route and the depth"
    );

    controller_mut(&mut harness).undo().unwrap();
    frames(&mut harness, 2);
    assert_eq!(kit_amounts(&harness, track), [0.5]);
    assert!(mod_card::card_rect(&harness.ctx).is_some());
    controller_mut(&mut harness).undo().unwrap();
    frames(&mut harness, 2);
    assert!(kit_amounts(&harness, track).is_empty());
    assert_eq!(mod_card::card_rect(&harness.ctx), None, "no route, no card");
    // The knob turns again.
    drag_up(&mut harness, cutoff.center(), -40.0, Modifiers::NONE);
    assert_ne!(cutoff_value(&harness, track), value);
}

/// M-1: `Esc` and a press outside end the depth mode and close the card, 3
/// seconds without a movement end the depth mode. A drag then turns the knob.
#[test]
fn esc_a_press_outside_and_three_seconds_end_the_depth_mode() {
    let mut harness = window();
    let (track, cutoff, lfo) = supernova_filter_page(&mut harness);
    let connect = |harness: &mut Harness<'static, SounderApp>| {
        // The armed click: the second time it opens the route that exists.
        click_at(harness, lfo.center(), Modifiers::NONE);
        click_at(harness, cutoff.center(), Modifiers::NONE);
        frames(harness, 1);
        assert!(mod_card::depth_mode(&harness.ctx));
        assert_eq!(kit_amounts(harness, track).len(), 1, "one route only");
    };
    connect(&mut harness);
    press_key(&mut harness, egui::Key::Escape, Modifiers::NONE);
    frames(&mut harness, 1);
    assert!(!mod_card::depth_mode(&harness.ctx));
    assert_eq!(mod_card::card_rect(&harness.ctx), None);

    connect(&mut harness);
    let card = mod_card::card_rect(&harness.ctx).unwrap();
    let outside = lfo.center_top() - egui::vec2(0.0, 14.0);
    assert!(!card.contains(outside));
    click_at(&mut harness, outside, Modifiers::NONE);
    frames(&mut harness, 1);
    assert!(!mod_card::depth_mode(&harness.ctx));
    assert_eq!(mod_card::card_rect(&harness.ctx), None);

    connect(&mut harness);
    let start = harness.ctx.input(|i| i.time);
    while harness.ctx.input(|i| i.time) - start < mod_card::DEPTH_IDLE + 0.5 {
        frames(&mut harness, 1);
    }
    assert!(!mod_card::depth_mode(&harness.ctx));
    assert!(
        mod_card::card_rect(&harness.ctx).is_some(),
        "the card stays for the slider"
    );
    let value = cutoff_value(&harness, track);
    drag_up(&mut harness, cutoff.center(), -40.0, Modifiers::NONE);
    assert_eq!(kit_amounts(&harness, track), [0.5]);
    assert_ne!(cutoff_value(&harness, track), value);
}

/// M-2, M-3: a click on the ring opens the card, a click on the dial does not.
/// The switch, the slider and `Remove` change the route, and `Edit LFO 1`
/// shows the LFO page.
#[test]
fn a_click_on_a_ring_opens_the_card_that_edits_the_route() {
    use crate::controller::mods::ModOwner;
    use sounder_modkit::Route;
    let mut harness = window();
    let (track, cutoff, _) = supernova_filter_page(&mut harness);
    let owner = ModOwner::Track(track);
    let index = sounder_supernova::index::CUTOFF as u16;
    for source in [Source::Velocity, Source::Lfo(0)] {
        controller_mut(&mut harness)
            .add_mod_route(owner, Route::new(source, index, 0.5))
            .unwrap();
    }
    frames(&mut harness, 2);
    let ring = |ring: usize| {
        let right = (0..60)
            .map(|x| cutoff.center() + egui::vec2(x as f32 * 0.5 + 1.0, -3.0))
            .find(|pos| sounder_ui::knob::ring_at(cutoff, *pos, 2) == Some(ring));
        right.expect("the band of the ring")
    };
    click_at(&mut harness, ring(0), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(card_title(&harness, "Velocity → Cutoff"));
    assert!(!mod_card::depth_mode(&harness.ctx));
    // The button of the other source shows its route.
    let card = mod_card::card_rect(&harness.ctx).unwrap();
    let both = in_card(&harness, "± Both directions");
    click_at(&mut harness, both.center(), Modifiers::NONE);
    let on = in_card(&harness, "On");
    click_at(&mut harness, on.center(), Modifiers::NONE);
    frames(&mut harness, 1);
    let route = controller(&harness).mods(owner).unwrap().mods.routes[0];
    assert!(route.bipolar && !route.on, "{route:?}");
    let other = in_card(&harness, "LFO 1");
    click_at(&mut harness, other.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(card_title(&harness, "LFO 1 → Cutoff"));
    let slider = plain_sliders(&harness, card)[0];
    drag(
        &mut harness,
        slider.center(),
        slider.right_center() + egui::vec2(30.0, 0.0),
    );
    frames(&mut harness, 1);
    assert_eq!(kit_amounts(&harness, track), [0.5, 1.0]);
    let remove = in_card(&harness, "Remove");
    click_at(&mut harness, remove.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(kit_amounts(&harness, track), [0.5]);
    assert_eq!(mod_card::card_rect(&harness.ctx), None);

    // The dial takes the click for its text field.
    click_at(&mut harness, cutoff.center(), Modifiers::NONE);
    frames(&mut harness, 1);
    assert_eq!(mod_card::card_rect(&harness.ctx), None);
    press_key(&mut harness, egui::Key::Escape, Modifiers::NONE);
    frames(&mut harness, 3);

    controller_mut(&mut harness)
        .add_mod_route(owner, Route::new(Source::Lfo(0), index, 0.5))
        .unwrap();
    frames(&mut harness, 2);
    click_at(&mut harness, ring(1), Modifiers::NONE);
    frames(&mut harness, 2);
    let edit = rects_of(&harness, "Edit LFO 1")[0];
    click_at(&mut harness, edit.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(mod_card::card_rect(&harness.ctx), None);
    assert!(rects_of(&harness, "Cutoff").is_empty(), "another page");
    let panel = harness.state().layout_rects.1;
    assert!(
        texts_in(&harness, panel).iter().any(|(t, _)| t == "LFO 2"),
        "the LFO page"
    );
}

/// M-3: Alt+drag on a knob changes the depth of its newest route and keeps
/// the value and the other routes. On a knob without a route it turns the knob.
#[test]
fn alt_drag_changes_the_depth_of_the_newest_route() {
    use crate::controller::mods::ModOwner;
    use sounder_modkit::Route;
    let mut harness = window();
    let (track, cutoff, _) = supernova_filter_page(&mut harness);
    let value = cutoff_value(&harness, track);
    drag_up(&mut harness, cutoff.center(), -16.0, Modifiers::ALT);
    let turned = cutoff_value(&harness, track);
    assert_ne!(turned, value, "no route: the knob turns");
    for source in [Source::Velocity, Source::Lfo(0)] {
        controller_mut(&mut harness)
            .add_mod_route(
                ModOwner::Track(track),
                Route::new(source, sounder_supernova::index::CUTOFF as u16, 0.5),
            )
            .unwrap();
    }
    frames(&mut harness, 2);
    drag_up(&mut harness, cutoff.center(), -40.0, Modifiers::ALT);
    let amounts = kit_amounts(&harness, track);
    assert_eq!(amounts[0], 0.5);
    assert!((amounts[1] - 0.25).abs() < 0.01, "{amounts:?}");
    assert_eq!(cutoff_value(&harness, track), turned);
    assert_eq!(mod_card::card_rect(&harness.ctx), None);
    // The next drag without Alt turns the knob again.
    drag_up(&mut harness, cutoff.center(), -16.0, Modifiers::NONE);
    assert_eq!(kit_amounts(&harness, track), amounts);
    assert_ne!(cutoff_value(&harness, track), turned);
}

/// M-3: the kit routes give a live value for the dot while a note sounds: the
/// LFO of Supernova itself moves the dot between the ends of its ring.
#[test]
fn a_kit_route_has_a_live_value_while_a_note_sounds() {
    let mut harness = window();
    let (track, cutoff, lfo) = supernova_filter_page(&mut harness);
    drag(&mut harness, lfo.center(), cutoff.center());
    frames(&mut harness, 2);
    let quiet = sounder_engine::InstrumentStatus {
        peak: 0.0,
        voices: 0,
        notes: false,
        load: 0.0,
        display: 0.0,
        held: 0,
        started: 0,
    };
    let live = |harness: &Harness<'static, SounderApp>| {
        let mut value = None;
        let _ = harness.ctx.run_ui(egui::RawInput::default(), |ui| {
            let c = controller(harness);
            let place = c
                .mods(crate::controller::mods::ModOwner::Track(track))
                .unwrap();
            let voices = synth_ui::Voices::of(ui, c, track);
            let values = instrument_values(harness, track);
            let layout = synth_layouts::plugin_layout(sounder_supernova::ID).unwrap();
            let view = mod_kit::KitView {
                owner: crate::controller::mods::ModOwner::Track(track),
                own_lfos: synth_ui::own_lfos(layout, place.infos, &values, &voices),
                place,
                voices: Some(voices),
            };
            let index = sounder_supernova::index::CUTOFF;
            value = mod_card::routes(ui, c, Some(&view), index, None)[0].now;
        });
        value
    };
    assert_eq!(live(&harness), None, "no note, no dot");
    controller_mut(&mut harness).report_instrument(
        track,
        sounder_engine::InstrumentStatus {
            voices: 1,
            notes: true,
            held: 1 << 60,
            started: 1 << 60,
            ..quiet
        },
    );
    frames(&mut harness, 1);
    let now = live(&harness).expect("a value while the note sounds");
    assert!(now.abs() <= 0.5, "{now}");
}

/// M-2: a modulator of the chain uses the same card. A map click opens the
/// depth mode on the knob, the button of the target row opens the card, and
/// `Edit LFO` selects the modulator.
#[test]
fn a_chain_modulator_uses_the_same_card() {
    use crate::controller::{DeviceChoice, NewTrack};
    let mut harness = window();
    let (track, filter, lfo) = {
        let c = controller_mut(&mut harness);
        let track = c.add_track(NewTrack::Audio, None).unwrap();
        let mut add = |kind| {
            c.insert_device(
                ChannelTarget::Track(track),
                None,
                &DeviceChoice::Builtin(kind),
            )
            .unwrap()
        };
        let filter = add(sounder_model::DeviceKind::Filter);
        (track, filter, add(sounder_model::DeviceKind::Lfo))
    };
    harness
        .state_mut()
        .devices
        .show_channel(ChannelTarget::Track(track));
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 3);
    let map = rects_of(&harness, "Map")[0];
    click_at(&mut harness, map.center(), Modifiers::NONE);
    let cutoff = rects_of(&harness, "Cutoff")[0];
    click_at(&mut harness, cutoff.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let amount = |harness: &Harness<'static, SounderApp>| {
        let device = controller(harness).project().device(lfo).unwrap();
        device.modulation.first().map(|m| m.amount)
    };
    assert_eq!(amount(&harness), Some(0.5));
    assert!(mod_card::depth_mode(&harness.ctx));
    assert!(card_title(&harness, "LFO 1 → Cutoff"));
    let value = controller(&harness)
        .project()
        .device(filter)
        .unwrap()
        .params[0];
    drag_up(&mut harness, cutoff.center(), -80.0, Modifiers::NONE);
    let depth = amount(&harness).unwrap();
    assert!(depth.abs() < 0.01, "{depth}");
    let device = controller(&harness).project().device(filter).unwrap();
    assert_eq!(device.params[0], value);
    assert!(
        card_title(&harness, "LFO 1 → Cutoff"),
        "depth 0 keeps the card"
    );
    let edit = rects_of(&harness, "Edit LFO 1")[0];
    click_at(&mut harness, edit.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(
        harness.state().devices.selected_device(),
        Some((ChannelTarget::Track(track), lfo))
    );
    assert_eq!(mod_card::card_rect(&harness.ctx), None);
    let row = labels_with(&harness, "Depth ");
    click_exact(&mut harness, &row[0]);
    frames(&mut harness, 2);
    assert!(mod_card::card_rect(&harness.ctx).is_some());
    let remove = rects_of(&harness, "Remove")[0];
    click_at(&mut harness, remove.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(amount(&harness), None);
    assert_eq!(mod_card::card_rect(&harness.ctx), None);
}

/// M-8: the rail of a kit without a route shows the first-use hint inside its
/// place. The first route removes it, and no knob and no source moves.
#[test]
fn the_rail_shows_a_hint_until_the_first_route() {
    let mut harness = window();
    let (_, cutoff, lfo) = supernova_filter_page(&mut harness);
    let hint = "Drag a source onto a knob";
    assert!(shows_text(&harness, hint));
    let panel = harness.state().layout_rects.1;
    let shown = texts_in(&harness, panel);
    let (_, rect) = shown.iter().find(|(t, _)| t.starts_with(hint)).unwrap();
    assert!(panel.contains_rect(*rect));
    assert!(rect.height() > 15.0, "the panel cuts the hint: {rect:?}");
    assert_eq!(overlaps(&shown), []);
    let knobs = panel_knobs(&harness);
    drag(&mut harness, lfo.center(), cutoff.center());
    frames(&mut harness, 2);
    assert!(!shows_text(&harness, hint));
    assert_eq!(panel_knobs(&harness), knobs);
    assert_eq!(rail_cell(&harness, "LFO 1"), Some(lfo));
}

/// Add an audio track with a filter and `lfos` LFOs and show its devices. Give
/// the track, the filter and the LFOs.
fn filter_with_lfos(
    harness: &mut Harness<'static, SounderApp>,
    lfos: usize,
) -> (
    ChannelTarget,
    sounder_model::DeviceId,
    Vec<sounder_model::DeviceId>,
) {
    use crate::controller::{DeviceChoice, NewTrack};
    use sounder_model::DeviceKind;
    let c = controller_mut(harness);
    let track = ChannelTarget::Track(c.add_track(NewTrack::Audio, None).unwrap());
    let mut add = |kind| {
        c.insert_device(track, None, &DeviceChoice::Builtin(kind))
            .unwrap()
    };
    let filter = add(DeviceKind::Filter);
    let lfos = (0..lfos).map(|_| add(DeviceKind::Lfo)).collect();
    harness.state_mut().devices.show_channel(track);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(harness, 3);
    (track, filter, lfos)
}

/// Right-click at `pos`.
fn right_click(harness: &mut Harness<'static, SounderApp>, pos: Pos2) {
    play(
        harness,
        ui_driver::click_events(pos, PointerButton::Secondary, Modifiers::NONE, 1),
    );
    frames(harness, 2);
}

/// Give the targets of the modulator `device` with their amounts.
fn targets_of(
    harness: &Harness<'static, SounderApp>,
    device: sounder_model::DeviceId,
) -> Vec<(sounder_model::AutomationTarget, f32)> {
    let model = controller(harness).project().device(device).unwrap();
    let targets = model.modulation.iter();
    targets.map(|m| (m.target, m.amount)).collect()
}

/// M-4: "New LFO on this knob" adds an LFO with the route in one undo step and
/// opens the card and the depth mode. The knob keeps its place. "Modulate with"
/// lists the modulators of the track by their names.
#[test]
fn the_knob_menu_makes_an_lfo_and_uses_the_modulators_of_the_track() {
    use sounder_model::AutomationTarget;
    let mut harness = window();
    let (track, filter, _) = filter_with_lfos(&mut harness, 0);
    let cutoff = rects_of(&harness, "Cutoff")[0];
    let chain = |harness: &Harness<'static, SounderApp>| -> Vec<sounder_model::DeviceId> {
        let devices = controller(harness).project().devices(track).unwrap();
        devices.iter().map(|d| d.id).collect()
    };
    let steps = controller(&harness).history_labels().0.len();
    right_click(&mut harness, cutoff.center());
    assert!(
        rects_of(&harness, "Modulate with").is_empty(),
        "the track has no modulator"
    );
    click_exact(&mut harness, "New LFO on this knob");
    frames(&mut harness, 3);
    let lfo = *chain(&harness).last().unwrap();
    assert_eq!(chain(&harness), [filter, lfo]);
    let target = AutomationTarget::Device(filter, sounder_dsp::effects::filter::CUTOFF);
    assert_eq!(targets_of(&harness, lfo), [(target, 0.5)]);
    assert!(mod_card::depth_mode(&harness.ctx));
    assert!(card_title(&harness, "LFO 1 → Cutoff"));
    // The map of the chain shows above the second device: only then the knob moves down.
    let moved = rects_of(&harness, "Cutoff")[0];
    assert_eq!(
        moved.x_range(),
        cutoff.x_range(),
        "the knob stays in its column"
    );
    let cutoff = moved;
    drag_up(&mut harness, cutoff.center(), 40.0, Modifiers::NONE);
    let depth = targets_of(&harness, lfo)[0].1;
    assert!((depth - 0.75).abs() < 0.01, "{depth}");
    assert_eq!(controller(&harness).history_labels().0.len(), steps + 2);
    controller_mut(&mut harness).undo().unwrap();
    controller_mut(&mut harness).undo().unwrap();
    frames(&mut harness, 2);
    assert_eq!(
        chain(&harness),
        [filter],
        "one step for the LFO and its route"
    );
    assert_eq!(mod_card::card_rect(&harness.ctx), None);
    controller_mut(&mut harness).redo().unwrap();
    frames(&mut harness, 3);

    // The modulator that exists moves a second knob.
    let resonance = rects_of(&harness, "Resonance")[0];
    right_click(&mut harness, resonance.center());
    click_exact(&mut harness, "Modulate with");
    frames(&mut harness, 3);
    let panel = harness.state().layout_rects.1;
    let item = labels_and_rects(&harness, "LFO 1")
        .into_iter()
        .find(|rect| !panel.contains_rect(*rect) || rect.left() > resonance.left() + 60.0)
        .expect("the submenu lists the LFO");
    click_at(&mut harness, item.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(targets_of(&harness, lfo).len(), 2);
    assert!(mod_card::depth_mode(&harness.ctx));
    assert!(card_title(&harness, "LFO 1 → Resonance"));
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);

    // A second LFO has its own name.
    right_click(&mut harness, resonance.center());
    click_exact(&mut harness, "New LFO on this knob");
    frames(&mut harness, 3);
    assert_eq!(chain(&harness).len(), 3);
    let new = chain(&harness)[2];
    assert_ne!(new, lfo);
    assert_eq!(targets_of(&harness, new).len(), 1);
    assert!(card_title(&harness, "LFO 2 → Resonance"));
}

/// RP-9, RP-10: three LFOs on one knob have their names and colors in the
/// tooltip, the card, the boxes, the map strip and the lanes. They stay when
/// the first LFO goes away, in all themes and with a larger interface.
#[test]
fn modulators_keep_their_names_and_colors_in_the_window() {
    use sounder_model::{AutomationOwner, AutomationTarget};
    let mut harness = window();
    let (track, filter, lfos) = filter_with_lfos(&mut harness, 3);
    let index = sounder_dsp::effects::filter::CUTOFF;
    let cutoff = AutomationTarget::Device(filter, index);
    for (n, lfo) in lfos.iter().enumerate() {
        let c = controller_mut(&mut harness);
        c.set_modulation(*lfo, cutoff, Some(0.3 + 0.1 * n as f32))
            .unwrap();
    }
    frames(&mut harness, 3);
    let colors = |harness: &Harness<'static, SounderApp>| -> Vec<Color32> {
        let style = harness.ctx.global_style();
        lfos.iter()
            .map(|id| mod_colors::chain(&style.visuals, controller(harness), *id))
            .collect()
    };
    for theme in [Theme::Light, Theme::HighContrast, Theme::Dark] {
        settings::apply_theme(&harness.ctx, theme);
        frames(&mut harness, 2);
        let colors = colors(&harness);
        assert!(colors[0] != colors[1] && colors[1] != colors[2] && colors[0] != colors[2]);
    }
    let before = colors(&harness);

    // Click the outer ring: the card has a button for each source.
    let knob = rects_of(&harness, "Cutoff")[0];
    harness.hover_at(knob.center());
    frames(&mut harness, 90);
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    let texts = texts_in(&harness, all);
    let tip = "LFO 1 +30 %\nLFO 2 +40 %\nLFO 3 +50 %\n";
    assert!(
        texts.iter().any(|(text, _)| text.contains(tip)),
        "{texts:?}"
    );
    right_click(&mut harness, knob.center());
    click_exact(&mut harness, "Modulate with");
    frames(&mut harness, 3);
    let item = labels_and_rects(&harness, "LFO 2")
        .into_iter()
        .max_by(|a, b| a.left().total_cmp(&b.left()))
        .unwrap();
    click_at(&mut harness, item.center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(card_title(&harness, "LFO 2 → Cutoff"));
    let button = in_card(&harness, "LFO 3");
    click_at(&mut harness, button.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(card_title(&harness, "LFO 3 → Cutoff"));
    press_key(&mut harness, Key::Escape, Modifiers::NONE);

    // The first LFO goes away with its lane: the others keep names, colors and lanes.
    let ChannelTarget::Track(id) = track else {
        unreachable!("filter_with_lfos makes a track")
    };
    let c = controller_mut(&mut harness);
    let rate = AutomationTarget::Device(lfos[1], sounder_dsp::modulator::lfo::RATE);
    c.add_automation_lane(AutomationOwner::Track(id), rate)
        .unwrap();
    c.remove_device(lfos[0]).unwrap();
    c.move_device(lfos[2], 0).unwrap();
    // The first track: its lane is in the view.
    c.move_track(id, 0).unwrap();
    frames(&mut harness, 3);
    assert_eq!(colors(&harness)[1..], before[1..]);
    let panel = harness.state().layout_rects.1;
    let shown = |harness: &Harness<'static, SounderApp>, name: &str| {
        texts_in(harness, panel)
            .iter()
            .any(|(text, _)| text == name)
    };
    assert!(shown(&harness, "LFO 2") && shown(&harness, "LFO 3"));
    assert!(!shown(&harness, "LFO 1"));
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 5);
    let lanes = texts_in(
        &harness,
        all.with_max_y(harness.state().layout_rects.1.top()),
    );
    for text in ["LFO 2", "Rate"] {
        assert!(lanes.iter().any(|(t, _)| t == text), "the lane: {lanes:?}");
    }

    // An interface of 125 %: the names have room.
    harness.ctx.set_zoom_factor(1.25);
    frames(&mut harness, 5);
    let panel = harness.state().layout_rects.1;
    assert_eq!(overlaps(&texts_in(&harness, panel)), []);
}

/// RP-10: LFO 1 of a synth and LFO 1 of the chain on one knob have different
/// names and colors in the card.
#[test]
fn a_synth_source_and_a_chain_modulator_differ_on_one_knob() {
    use crate::controller::DeviceChoice;
    use sounder_model::{AutomationTarget, DeviceKind};
    let mut harness = window();
    let (track, cutoff, source) = supernova_filter_page(&mut harness);
    drag(&mut harness, source.center(), cutoff.center());
    frames(&mut harness, 2);
    let channel = ChannelTarget::Track(track);
    let c = controller_mut(&mut harness);
    let lfo = c
        .insert_device(channel, None, &DeviceChoice::Builtin(DeviceKind::Lfo))
        .unwrap();
    let target = AutomationTarget::Instrument(sounder_supernova::index::CUTOFF);
    c.set_modulation(lfo, target, Some(0.5)).unwrap();
    frames(&mut harness, 3);
    assert!(card_title(&harness, "LFO 1 → Cutoff"));
    let button = in_card(&harness, "LFO 1 (chain)");
    click_at(&mut harness, button.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(card_title(&harness, "LFO 1 (chain) → Cutoff"));
    let visuals = harness.ctx.global_style().visuals.clone();
    assert_ne!(
        mod_colors::kit(&visuals, Source::Lfo(0)),
        mod_colors::chain(&visuals, controller(&harness), lfo)
    );
}

/// Give the rectangle of the text `label` in the open modulation card.
fn in_card(harness: &Harness<'static, SounderApp>, label: &str) -> Rect {
    let card = mod_card::card_rect(&harness.ctx).expect("a card is open");
    rects_of(harness, label)
        .into_iter()
        .find(|rect| card.expand(4.0).contains_rect(*rect))
        .unwrap_or_else(|| panic!("no {label} in the card"))
}

/// Give the rectangles of the buttons with the label `label`.
fn labels_and_rects(harness: &Harness<'static, SounderApp>, label: &str) -> Vec<Rect> {
    harness
        .query_all_by(|node| {
            node.role() == egui::accesskit::Role::Button && node.label().is_some_and(|l| l == label)
        })
        .map(|node| node.rect())
        .collect()
}

/// M-5: the map mode shows a banner with the name of the modulator and what to
/// do. No control moves. Esc and a click on the banner stop it, and a knob of
/// another track does not take the click.
#[test]
fn the_map_mode_shows_a_banner_and_moves_nothing() {
    let mut harness = window();
    let (track, filter, lfos) = filter_with_lfos(&mut harness, 2);
    // The Session view scrolls to the new track first.
    frames(&mut harness, 40);
    let panel = harness.state().layout_rects.1;
    let before = control_rects(&harness, panel);
    let banner = "Mapping LFO 2: click a knob · Esc stops";
    let map = |harness: &mut Harness<'static, SounderApp>| {
        controller_mut(harness).set_modulation_mapping(Some(lfos[1]));
        frames(harness, 3);
        assert!(shows_text(harness, banner));
    };
    map(&mut harness);
    let shown = control_rects(&harness, panel);
    let without: Vec<(String, Rect)> = shown
        .into_iter()
        .filter(|(name, _)| !name.contains("Mapping"))
        .collect();
    assert_eq!(without, before, "the banner moves no control");
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).modulation_mapping(), None);
    assert!(!shows_text(&harness, "Mapping LFO"));
    assert_same_rects(&harness, panel, &before, "after the map mode");

    map(&mut harness);
    click_exact(&mut harness, banner);
    frames(&mut harness, 1);
    assert_eq!(controller(&harness).modulation_mapping(), None);

    // Another track: the banner names the track of the modulator.
    let (other, ..) = filter_with_lfos(&mut harness, 0);
    controller_mut(&mut harness).set_modulation_mapping(Some(lfos[1]));
    frames(&mut harness, 3);
    let name = controller(&harness).project().channel_label(track);
    assert!(shows_text(
        &harness,
        &format!("Mapping LFO 2: show {name} and")
    ));
    let cutoff = rects_of(&harness, "Cutoff")[0];
    click_at(&mut harness, cutoff.center(), Modifiers::NONE);
    frames(&mut harness, 1);
    assert_eq!(controller(&harness).modulation_mapping(), Some(lfos[1]));
    assert_eq!(harness.state().devices.channel(), Some(other));
    harness.state_mut().devices.show_channel(track);
    frames(&mut harness, 3);
    let cutoff = rects_of(&harness, "Cutoff")[0];
    click_at(&mut harness, cutoff.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let index = sounder_dsp::effects::filter::CUTOFF;
    let target = sounder_model::AutomationTarget::Device(filter, index);
    assert_eq!(targets_of(&harness, lfos[1]), [(target, 0.5)]);
    assert!(card_title(&harness, "LFO 2 → Cutoff"));
}

/// M-5: the pointer on a target row lights its knob. A click on the name opens
/// the synth page with the knob, unfolds a device box, and shows the mixer for
/// the volume.
#[test]
fn a_target_row_points_at_its_knob_and_goes_to_it() {
    use crate::controller::{DeviceChoice, LearnTarget};
    use sounder_model::{AutomationTarget, CollapsedBox, DeviceKind};
    let mut harness = window();
    let track = plugin_track(&mut harness, sounder_supernova::ID);
    let channel = ChannelTarget::Track(track);
    let cutoff = AutomationTarget::Instrument(sounder_supernova::index::CUTOFF);
    let c = controller_mut(&mut harness);
    let mut add = |kind| {
        c.insert_device(channel, None, &DeviceChoice::Builtin(kind))
            .unwrap()
    };
    let (lfo, filter) = (add(DeviceKind::Lfo), add(DeviceKind::Filter));
    let resonance = sounder_dsp::effects::filter::RESONANCE;
    for target in [
        cutoff,
        AutomationTarget::Device(filter, resonance),
        AutomationTarget::Volume,
    ] {
        c.set_modulation(lfo, target, Some(0.5)).unwrap();
    }
    c.set_collapsed(CollapsedBox::Device(filter), true);
    synth_ui::set_plugin_page(&harness.ctx, track, 1);
    harness.state_mut().devices.select_device(channel, lfo);
    frames(&mut harness, 40);
    let knob = LearnTarget::Instrument(track, sounder_supernova::index::CUTOFF);
    let row = |harness: &Harness<'static, SounderApp>, name: &str| rects_of(harness, name)[0];
    let name = "Supernova: Cutoff";
    let at = row(&harness, name).center();
    harness.input_mut().events.push(Event::PointerMoved(at));
    frames(&mut harness, 3);
    assert!(knob_link::lit(&harness.ctx, knob));
    let away = harness.state().layout_rects.0.center();
    harness.input_mut().events.push(Event::PointerMoved(away));
    frames(&mut harness, 3);
    assert!(!knob_link::lit(&harness.ctx, knob));

    assert!(!rects_of(&harness, "Table mix").is_empty(), "the Wave page");
    click_at(&mut harness, at, Modifiers::NONE);
    // A frame of the test takes a quarter of a second.
    frames(&mut harness, 5);
    assert!(knob_link::lit(&harness.ctx, knob), "the knob flashes");
    let panel = harness.state().layout_rects.1;
    assert!(rects_of(&harness, "Table mix").is_empty(), "another page");
    // The synth is left of the filter, which has a Cutoff too.
    let knobs = rects_of(&harness, "Cutoff").into_iter();
    let shown = knobs.min_by(|a, b| a.left().total_cmp(&b.left())).unwrap();
    assert!(panel.contains_rect(shown), "{shown:?} in {panel:?}");

    harness.state_mut().devices.select_device(channel, lfo);
    frames(&mut harness, 40);
    let at = row(&harness, "Filter: Resonance").center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 5);
    assert!(!controller(&harness).is_collapsed(CollapsedBox::Device(filter)));
    let learn = LearnTarget::Device(filter, resonance);
    assert!(knob_link::lit(&harness.ctx, learn));

    harness.state_mut().devices.select_device(channel, lfo);
    frames(&mut harness, 40);
    let at = row(&harness, "Volume").center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 4);
    assert_eq!(harness.state().view, View::Mixer);
    assert!(knob_link::lit(&harness.ctx, LearnTarget::Volume(channel)));
}

/// M-6: the "+ Target" menu has a group for each device. The search finds the
/// parameters by the device and the name, and Enter adds the first one.
#[test]
fn the_target_menu_has_groups_and_a_search() {
    use sounder_model::AutomationTarget;
    let mut harness = window();
    let (_, filter, lfos) = filter_with_lfos(&mut harness, 1);
    click_exact(&mut harness, "+ Target");
    frames(&mut harness, 3);
    for group in ["Mixer", "Filter", "LFO 1"] {
        assert!(shows_text(&harness, group), "no group {group}");
    }
    click_exact(&mut harness, "Pan");
    frames(&mut harness, 3);
    assert_eq!(
        targets_of(&harness, lfos[0]),
        [(AutomationTarget::Pan, 0.5)]
    );
    click_exact(&mut harness, "+ Target");
    frames(&mut harness, 3);
    type_text(&mut harness, "filt reso");
    frames(&mut harness, 2);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 3);
    let resonance = sounder_dsp::effects::filter::RESONANCE;
    assert_eq!(
        targets_of(&harness, lfos[0])[1].0,
        AutomationTarget::Device(filter, resonance)
    );
}

/// M-4: a knob that no modulator can reach (an instrument in a rack chain)
/// shows "New LFO on this knob" disabled. A click adds nothing.
#[test]
fn a_knob_of_a_rack_chain_instrument_takes_no_new_lfo() {
    use crate::controller::{InstrumentChoice, NewTrack};
    use sounder_engine::InstrumentKind;
    let mut harness = window();
    let c = controller_mut(&mut harness);
    let rack = InstrumentChoice::Builtin(InstrumentKind::Rack);
    let track = c.add_track(NewTrack::Midi(Some(rack)), None).unwrap();
    c.set_chain_instrument(track, 0, Some(InstrumentKind::Synth))
        .unwrap();
    let channel = ChannelTarget::Track(track);
    harness.state_mut().devices.show_channel(channel);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 40);
    // The knobs are below the visible part of the panel: scroll down.
    let panel = harness.state().layout_rects.1;
    let input = harness.input_mut();
    input.events.push(Event::PointerMoved(panel.center()));
    input.events.push(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -400.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    frames(&mut harness, 20);
    let knob = rects_of(&harness, "Resonance")[0];
    assert!(panel.contains(knob.center()), "{knob:?} in {panel:?}");
    right_click(&mut harness, knob.center());
    let steps = controller(&harness).history_labels().0.len();
    let item = harness.get_by_label("New LFO on this knob");
    assert!(item.accesskit_node().is_disabled());
    click_exact(&mut harness, "New LFO on this knob");
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).history_labels().0.len(), steps);
    let devices = controller(&harness).project().devices(channel).unwrap();
    assert!(devices.is_empty());
}

/// Give the engine of the window blocks of `load` for the next 2 s.
fn load_engine(harness: &mut Harness<'static, SounderApp>, load: f32) {
    let now = std::time::Instant::now();
    let meter = controller_mut(harness).cpu_load_mut();
    for ms in [0, 500, 1_000, 1_500, 2_000] {
        meter.add_block(load, 0.0, true, now + Duration::from_millis(ms));
    }
}

/// The controls outside the load warning: the transport row, the views and
/// the status bar.
fn below_the_menu(harness: &Harness<'static, SounderApp>) -> (Rect, Vec<(String, Rect)>) {
    let top = rects_of(harness, "■ Stop")[0].top();
    let area = Rect::from_min_max(egui::pos2(0.0, top), SIZE.to_pos2());
    (area, control_rects(harness, area))
}

/// A1: a high load and an overload show in the reserved cell, in the three
/// themes, and no control moves. The warning stays for its hold time.
#[test]
fn the_overload_warning_shows_and_moves_nothing() {
    use crate::settings::Theme;
    for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
        let mut harness = window();
        // The test window starts with the theme of the harness.
        settings::apply_theme(&harness.ctx, theme);
        frames(&mut harness, 3);
        assert_eq!(theme::Palette::of_ctx(&harness.ctx).theme, theme);
        assert!(labels_with(&harness, "Overloaded").is_empty());
        let (area, before) = below_the_menu(&harness);
        load_engine(&mut harness, 0.85);
        frames(&mut harness, 2);
        let high = rects_of(&harness, "CPU 85 %");
        assert!(!high.is_empty(), "{:?}", labels_with(&harness, "CPU"));
        assert_same_rects(&harness, area, &before, "a high load");
        *controller_mut(&mut harness).cpu_load_mut() = Default::default();
        load_engine(&mut harness, 1.26);
        // One light block: the warning does not blink.
        controller_mut(&mut harness).cpu_load_mut().add_block(
            0.2,
            0.0,
            true,
            std::time::Instant::now(),
        );
        frames(&mut harness, 2);
        let over = rects_of(&harness, "Overloaded 126 % · Fix…")[0];
        assert!(over.right() <= SIZE.x && over.width() >= high[0].width());
        assert_same_rects(&harness, area, &before, "an overload");
        let all = Rect::from_min_size(Pos2::ZERO, SIZE);
        assert_eq!(overlaps(&texts_in(&harness, all)), []);
    }
}

/// A1: "Fix…" opens the popup, and its worker threads, block size and "Stop
/// all sound" work.
#[test]
fn the_fix_popup_changes_the_engine() {
    let suggested = crate::settings::suggested_threads().max(1);
    let mut harness = window_with(|s| s.threads = 0);
    assert_eq!(controller(&harness).threads(), 0);
    let open = |harness: &mut Harness<'static, SounderApp>| {
        load_engine(harness, 1.26);
        frames(harness, 2);
        click_label(harness, "Overloaded 126 %");
        frames(harness, 3);
    };
    if crate::settings::suggested_threads() > 0 {
        open(&mut harness);
        click_exact(&mut harness, &format!("Use {suggested} worker threads"));
        frames(&mut harness, 2);
        assert_eq!(controller(&harness).threads(), suggested);
        assert_eq!(harness.state().settings.saved().threads, suggested);
        assert!(!harness.state().engine_load.open, "a fix closes the popup");
    }
    open(&mut harness);
    click_exact(&mut harness, "Larger block size: 1024 frames");
    frames(&mut harness, 2);
    assert_eq!(harness.state().settings.saved().block_size, Some(1_024));
    assert_eq!(controller(&harness).block_size(), Some(1_024));
    open(&mut harness);
    controller_mut(&mut harness).wait_for_output();
    controller_mut(&mut harness).play();
    click_exact(&mut harness, "■ Stop all sound");
    frames(&mut harness, 2);
    assert!(!controller(&harness).wants_play());
    // A click outside closes the popup.
    open(&mut harness);
    assert!(harness.state().engine_load.open);
    click_at(&mut harness, Pos2::new(300.0, 500.0), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!harness.state().engine_load.open);
}

/// A1: the popup names the heaviest tracks, keeps their order while it is
/// open, and "Freeze" renders a MIDI track.
#[test]
fn the_fix_popup_freezes_a_heavy_track() {
    let mut harness = window();
    let project = controller(&harness).project();
    let midi = (project.tracks().iter())
        .find(|t| t.is_midi() && (!t.clips.is_empty() || t.slots.iter().flatten().count() > 0))
        .expect("the demo has a MIDI track with clips");
    let audio = (project.tracks().iter())
        .find(|t| !t.is_midi())
        .expect("the demo has an audio track");
    let ((midi, midi_name), (audio, audio_name)) = (
        (midi.id, format!("{} {}", midi.id, midi.name)),
        (audio.id, format!("{} {}", audio.id, audio.name)),
    );
    let now = std::time::Instant::now();
    let load = controller_mut(&mut harness).cpu_load_mut();
    load.add_track(midi, 0.6, now);
    load.add_track(audio, 0.3, now);
    load_engine(&mut harness, 1.26);
    frames(&mut harness, 2);
    click_label(&mut harness, "Overloaded 126 %");
    frames(&mut harness, 3);
    let popup = |h: &Harness<'static, SounderApp>, name: &str| {
        let area = Rect::from_min_max(Pos2::new(SIZE.x - 720.0, 30.0), Pos2::new(SIZE.x, 300.0));
        let texts = texts_in(h, area);
        texts
            .into_iter()
            .find(|(text, _)| text == name)
            .unwrap_or_else(|| panic!("no row {name}"))
            .1
            .center()
            .y
    };
    let first = popup(&harness, &midi_name);
    let second = popup(&harness, &audio_name);
    assert!(first < second, "the heaviest track is the first");
    let load = controller_mut(&mut harness).cpu_load_mut();
    for ms in [600, 1_200] {
        load.add_track(audio, 0.9, now + Duration::from_millis(ms));
    }
    frames(&mut harness, 2);
    assert_eq!(
        popup(&harness, &midi_name),
        first,
        "the rows keep their order"
    );
    let freeze = |h: &Harness<'static, SounderApp>, y: f32| {
        *(rects_of(h, "Freeze").iter())
            .find(|rect| rect.y_range().contains(y))
            .expect("each row has Freeze")
    };
    // An audio track has no instrument to freeze: its button is off.
    let button = freeze(&harness, second);
    click_at(&mut harness, button.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!controller(&harness).is_rendering());
    let button = freeze(&harness, first);
    click_at(&mut harness, button.center(), Modifiers::NONE);
    wait_for(&mut harness, "the frozen track", |h| {
        let project = controller(h).project();
        (project.tracks().iter()).any(|t| controller(h).is_frozen(t.id))
    });
}

/// A1: an underrun lights the counter up, and a click on it opens the popup.
#[test]
fn a_click_on_the_underruns_opens_the_popup() {
    let mut harness = window();
    frames(&mut harness, 2);
    let color = |h: &Harness<'static, SounderApp>, text: &str| {
        h.output()
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::epaint::Shape::Text(shape) if shape.galley.text() == text => {
                    Some(shape.galley.job.sections[0].format.color)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("no text {text}"))
    };
    let palette = theme::Palette::of_ctx(&harness.ctx);
    assert_eq!(color(&harness, "Underruns: 0"), palette.text);
    controller_mut(&mut harness).add_test_underrun();
    frames(&mut harness, 2);
    assert_eq!(color(&harness, "Underruns: 1"), palette.error);
    click_exact(&mut harness, "Underruns: 1");
    frames(&mut harness, 3);
    assert!(shows_text(&harness, "Make the song lighter"));
}

/// A1: a Play that the engine does not confirm shows "Wait" in the button of
/// the same size. A second Space cancels it.
#[test]
fn the_play_button_shows_that_it_waits_for_the_engine() {
    let mut harness = window();
    frames(&mut harness, 2);
    let button = rects_of(&harness, "▶ Play")[0];
    let (area, before) = below_the_menu(&harness);
    controller_mut(&mut harness).wait_for_output();
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    assert!(controller(&harness).wants_play());
    wait_for(&mut harness, "the wait of Play", |h| {
        !rects_of(h, "▶ Wait").is_empty()
    });
    assert_eq!(rects_of(&harness, "▶ Wait")[0], button);
    let names = |list: &[(String, Rect)]| list.iter().map(|(_, r)| *r).collect::<Vec<_>>();
    let after = control_rects(&harness, area);
    assert_eq!(names(&after), names(&before), "no control moves");
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!controller(&harness).wants_play());
    assert_eq!(rects_of(&harness, "▶ Play")[0], button);
}

/// A7: the transport controls stay on one row at 1400 points, also with the
/// automation mode, a long scale name and a long song.
#[test]
fn the_transport_is_one_row_at_1400_points() {
    let mut harness = window();
    let scale = sounder_model::ProjectScale {
        root: 1,
        scale: sounder_core::midi::Scale::Minor,
    };
    let live = controller_mut(&mut harness);
    live.set_project_scale(Some(scale));
    live.set_automation_write(true);
    frames(&mut harness, 3);
    let row = rects_of(&harness, "■ Stop")[0].center().y;
    for label in [
        "−3 %",
        "+3 %",
        "Key C#m",
        "Capture MIDI",
        "● Automation",
        "Touch",
    ] {
        let rect = *rects_of(&harness, label)
            .first()
            .unwrap_or_else(|| panic!("no {label}"));
        assert!(rect.y_range().contains(row), "{label}: {rect:?}");
        assert!(rect.right() < SIZE.x, "{label}: {rect:?}");
    }
    // The last clip of the demo ends at bar 20, at 120 BPM.
    let end = controller(&harness).project().arrangement_end(120.0) / 1_920.0;
    let text = format!("Time 0:00 of 0:{:02}", end as u32);
    assert!(!rects_of(&harness, &text).is_empty(), "no {text}");
}

/// A7: the frame rate of the info view shows only with its setting.
#[test]
fn the_frame_rate_shows_only_with_the_setting() {
    let mut harness = window();
    frames(&mut harness, 2);
    assert!(!shows_text(&harness, "Window: "));
    let mut harness = window_with(|s| s.show_frame_times = true);
    frames(&mut harness, 2);
    assert!(shows_text(&harness, "Window: "));
}

/// A9: the header of a heavy track shows its CPU load in the reserved cell
/// and freezes the track from the menu of the cell.
#[test]
fn a_heavy_track_shows_its_load_in_the_arrangement_header() {
    let mut harness = window();
    harness.state_mut().view = View::Arrangement;
    let track = plugin_track(&mut harness, sounder_mono::ID);
    controller_mut(&mut harness)
        .insert_timeline_midi_clip(track, 0.0, 3_840.0)
        .expect("the clip comes");
    // The new track is the last one: give it the first place.
    controller_mut(&mut harness)
        .move_track(track, 0)
        .expect("the track moves");
    frames(&mut harness, 3);
    let (view, _) = harness.state().layout_rects;
    let before = control_rects(&harness, view);
    let load = controller_mut(&mut harness).cpu_load_mut();
    load.add_track(track, 0.08, std::time::Instant::now());
    frames(&mut harness, 2);
    assert!(rects_of(&harness, "CPU 8 %").is_empty(), "under 10 %");
    let load = controller_mut(&mut harness).cpu_load_mut();
    let later = std::time::Instant::now() + Duration::from_secs(1);
    load.add_track(track, 0.16, later);
    frames(&mut harness, 2);
    let cell = rects_of(&harness, "CPU 12 %")[0];
    let after = control_rects(&harness, view);
    let kept: Vec<_> = after.into_iter().filter(|(_, r)| *r != cell).collect();
    assert_eq!(kept, before, "only the cell is new");
    assert_eq!(overlaps(&texts_in(&harness, view)), []);
    click_at(&mut harness, cell.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    click_exact(&mut harness, "Freeze to audio");
    frames(&mut harness, 2);
    assert!(controller(&harness).is_rendering());
}

/// One bar of 4/4 in ticks.
const BAR: f64 = 3840.0;

/// Give the starts of the timeline clips of a track.
fn clip_starts(harness: &Harness<'static, SounderApp>, track: TrackId) -> Vec<f64> {
    let track = controller(harness).project().track(track).unwrap();
    track.clips.iter().map(|c| c.start()).collect()
}

/// Tell if the ghost of a clip drag shows the copy mark.
fn shows_copy_mark(harness: &Harness<'static, SounderApp>) -> bool {
    let timeline = harness.state().arrangement.timeline;
    texts_in(harness, timeline)
        .iter()
        .any(|(text, _)| text == "+")
}

/// A2: Ctrl+drag copies all selected clips in one undo step, also to another
/// track. Ctrl+click adds to the selection as before.
#[test]
fn ctrl_drag_copies_the_selected_clips_in_one_undo_step() {
    for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
        let (mut harness, [a, b]) = midi_window();
        settings::apply_theme(&harness.ctx, theme);
        controller_mut(&mut harness)
            .insert_timeline_midi_clip(a, 4.0 * BAR, BAR)
            .unwrap();
        frames(&mut harness, 2);
        let clips: Vec<_> = {
            let track = controller(&harness).project().track(a).unwrap();
            track.clips.iter().map(|c| c.id).collect()
        };
        let first = timeline_clip(&harness, clips[0]);
        let second = timeline_clip(&harness, clips[1]);
        click_at(&mut harness, first.center(), Modifiers::NONE);
        click_at(&mut harness, second.center(), Modifiers::COMMAND);
        assert_eq!(harness.state().arrangement.selected_clips().len(), 2);

        // One bar later and one track down.
        let down = harness.state().arrangement.row_rect(b).unwrap().center().y;
        let to = Pos2::new(first.center().x + first.width(), down);
        play(
            &mut harness,
            ui_driver::drag_events(first.center(), to, Modifiers::COMMAND),
        );
        assert_eq!(clip_starts(&harness, a), [0.0, 4.0 * BAR]);
        assert_eq!(clip_starts(&harness, b), [0.0, BAR, 5.0 * BAR]);
        // The copies are the selection, and the song starts with them.
        let selected = harness.state().arrangement.selected_clips();
        assert_eq!(selected.len(), 2);
        assert!(selected.iter().all(|id| !clips.contains(id)));
        assert_eq!(harness.state().arrangement.start_marker(), BAR);
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        assert_eq!(clip_starts(&harness, b), [0.0]);
    }
}

/// A2: Ctrl during a clip drag changes between move and copy, and the ghost
/// shows "+" while the drop copies.
#[test]
fn ctrl_during_a_clip_drag_changes_between_move_and_copy() {
    for copy in [true, false] {
        let (mut harness, [a, _]) = midi_window();
        let clip = controller(&harness).project().track(a).unwrap().clips[0].id;
        let rect = timeline_clip(&harness, clip);
        let to = rect.center() + Vec2::new(rect.width(), 0.0);
        let (at_press, at_drop) = if copy {
            (Modifiers::NONE, Modifiers::COMMAND)
        } else {
            (Modifiers::COMMAND, Modifiers::NONE)
        };
        let mut events = ui_driver::drag_events(rect.center(), to, at_press);
        let release = events.split_off(events.len() - 2);
        for list in events {
            harness.input_mut().events.extend(list);
            frames(&mut harness, 1);
        }
        assert_eq!(shows_copy_mark(&harness), !copy);
        let change = vec![Event::ModifiersChanged(at_drop)];
        play(&mut harness, VecDeque::from([change]));
        assert_eq!(shows_copy_mark(&harness), copy);
        drop(release);
        let button = Event::PointerButton {
            pos: to,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: at_drop,
        };
        play(&mut harness, VecDeque::from([vec![button]]));
        let starts = clip_starts(&harness, a);
        if copy {
            assert_eq!(starts, [0.0, BAR]);
        } else {
            assert_eq!(starts, [BAR]);
        }
    }
}

/// Put the play position at `tick` as a stop there does: the start marker stays.
fn stop_at(harness: &mut Harness<'static, SounderApp>, tick: f64) {
    let controller = controller_mut(harness);
    controller.locate(tick);
    controller.take_located();
    frames(harness, 1);
}

/// Give the start marker and the play position.
fn marker_and_position(harness: &Harness<'static, SounderApp>) -> (f64, f64) {
    (
        harness.state().arrangement.start_marker(),
        controller(harness).settings().position,
    )
}

/// The screen place of `tick` in the clip row of `track`.
fn row_point(harness: &Harness<'static, SounderApp>, track: TrackId, tick: f64) -> Pos2 {
    let rect = harness
        .state()
        .arrangement
        .timeline_rect(track, tick, tick + 1.0);
    rect.expect("the track has a row").left_center()
}

/// A3: Space starts at the marker of the last click or of the time selection,
/// Shift+Space goes on from the stop position. The setting gives the old way.
#[test]
fn space_starts_at_the_marker_and_shift_space_continues() {
    let (mut harness, [a, _]) = midi_window();
    let point = row_point(&harness, a, 2.0 * BAR);
    click_at(&mut harness, point, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (2.0 * BAR, 0.0));
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (2.0 * BAR, 2.0 * BAR));

    stop_at(&mut harness, 5.0 * BAR);
    press_key(&mut harness, Key::Space, Modifiers::SHIFT);
    assert_eq!(marker_and_position(&harness), (2.0 * BAR, 5.0 * BAR));
    click_exact(&mut harness, "▶ Play");
    assert_eq!(marker_and_position(&harness), (2.0 * BAR, 2.0 * BAR));

    // The time selection, also after a drag to the left.
    let (from, to) = (
        row_point(&harness, a, 4.0 * BAR),
        row_point(&harness, a, 3.0 * BAR),
    );
    drag(&mut harness, from, to);
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (3.0 * BAR, 3.0 * BAR));

    // A clip: the paste goes after it, the song starts with it. "Follow"
    // scrolled the view to the jumps.
    let (zoom, _, tracks) = harness.state().arrangement.view_place();
    harness
        .state_mut()
        .arrangement
        .set_view_place((zoom, 0.0, tracks));
    frames(&mut harness, 1);
    let clip = controller(&harness).project().track(a).unwrap().clips[0].id;
    let rect = timeline_clip(&harness, clip);
    click_at(&mut harness, rect.center(), Modifiers::NONE);
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (0.0, 0.0));

    // The Session view does not show the marker: no jump.
    stop_at(&mut harness, 5.0 * BAR);
    harness.state_mut().view = View::Session;
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (0.0, 5.0 * BAR));
    harness.state_mut().view = View::Mixer;
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (0.0, 0.0));

    harness.state_mut().view = View::Arrangement;
    stop_at(&mut harness, 5.0 * BAR);
    let old_way = crate::settings::SpaceStart::PlayPosition;
    harness
        .state_mut()
        .update_settings(move |s| s.space_start = old_way);
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (0.0, 5.0 * BAR));
}

/// A3: each jump of the song moves the marker: the ruler, "Go to bar 1", a
/// locator, a second stop and an agent. A recording from stop starts there.
#[test]
fn jumps_move_the_start_marker_and_a_recording_starts_there() {
    let (mut harness, [a, _]) = midi_window();
    let ruler = |h: &Harness<'static, SounderApp>, tick: f64| {
        let x = row_point(h, a, tick).x;
        Pos2::new(x, h.state().arrangement.timeline.top() - 4.0)
    };
    let at = ruler(&harness, 3.0 * BAR);
    click_at(&mut harness, at, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (3.0 * BAR, 3.0 * BAR));
    press_key(&mut harness, Key::Home, Modifiers::NONE);
    assert_eq!(marker_and_position(&harness), (0.0, 0.0));
    controller_mut(&mut harness).add_locator(2.0 * BAR, "Drop");
    press_key(&mut harness, Key::ArrowRight, Modifiers::COMMAND);
    assert_eq!(marker_and_position(&harness), (2.0 * BAR, 2.0 * BAR));
    click_exact(&mut harness, "■ Stop");
    assert_eq!(marker_and_position(&harness).0, 0.0);
    controller_mut(&mut harness).locate_bar(5);
    frames(&mut harness, 1);
    assert_eq!(marker_and_position(&harness), (4.0 * BAR, 4.0 * BAR));

    stop_at(&mut harness, 6.0 * BAR);
    press_key(&mut harness, Key::R, Modifiers::COMMAND);
    assert_eq!(marker_and_position(&harness), (4.0 * BAR, 4.0 * BAR));
}

/// A6: Z zooms to the time selection when the piano is off.
#[test]
fn z_zooms_to_the_time_selection() {
    let (mut harness, [a, _]) = midi_window();
    let (from, to) = (
        row_point(&harness, a, 2.0 * BAR),
        row_point(&harness, a, 4.0 * BAR),
    );
    drag(&mut harness, from, to);
    let before = harness.state().arrangement.view_place();
    harness.state_mut().keyboard.enabled = true;
    press_key(&mut harness, Key::Z, Modifiers::NONE);
    assert_eq!(harness.state().arrangement.view_place(), before);
    harness.state_mut().keyboard.enabled = false;
    press_key(&mut harness, Key::Z, Modifiers::NONE);
    let (zoom, scroll, _) = harness.state().arrangement.view_place();
    assert_eq!(scroll, 2.0 * BAR);
    let shown = f64::from(harness.state().arrangement.timeline.width() / zoom) * 960.0;
    assert!((2.0 * BAR..2.2 * BAR).contains(&shown), "{shown} ticks");
}

/// A6: the view of each project comes back. A project with no saved view shows
/// the full song, and a view with wrong values or lost tracks is harmless.
#[test]
fn the_view_of_each_project_comes_back() {
    use crate::project_views::{ProjectView, ProjectViews};
    let dir = sounder_test_dir::TestDir::new("view");
    let mut source = offline_controller();
    source.stop_autosave();
    let mut tracks = Vec::new();
    for _ in 0..3 {
        tracks.push(source.add_track(NewTrack::Midi(None), None).unwrap());
    }
    source
        .insert_timeline_midi_clip(tracks[0], 60.0 * BAR, BAR)
        .unwrap();
    let paths = ["one.sounder", "two.sounder"].map(|name| dir.join(name));
    for path in &paths {
        source.save_project(Some(path.clone())).unwrap();
    }
    drop(source);

    let mut harness = window();
    let views = || ProjectViews::at(dir.join("views.ron"));
    harness.state_mut().views = views();
    let open = |harness: &mut Harness<'static, SounderApp>, path: &std::path::Path| {
        controller_mut(harness).open_project(path).unwrap();
        frames(harness, 3);
    };
    open(&mut harness, &paths[0]);
    assert_eq!(harness.state().selected_track, None);
    harness.state_mut().view = View::Arrangement;
    frames(&mut harness, 2);
    let full = harness.state().arrangement.view_place();
    let shown = f64::from(harness.state().arrangement.timeline.width() / full.0) * 960.0;
    assert!(
        (61.0 * BAR..70.0 * BAR).contains(&shown),
        "Fit: {shown} ticks"
    );
    assert!(harness.state().arrangement.follow(), "Follow stays on");

    let place = (80.0, 12.0 * BAR, 0.0);
    harness.state_mut().arrangement.set_view_place(place);
    let header = harness.state().arrangement.row_rect(tracks[1]).unwrap();
    click_at(
        &mut harness,
        header.left_top() + Vec2::new(60.0, 8.0),
        Modifiers::NONE,
    );
    harness.state_mut().show_detail(DetailTab::Clip);
    let ctx = harness.ctx.clone();
    harness.state_mut().set_panel_height(&ctx, 240.0);
    frames(&mut harness, 2);

    open(&mut harness, &paths[1]);
    assert_eq!(harness.state().selected_track, None);
    harness.state_mut().view = View::Mixer;
    harness.state_mut().show_detail(DetailTab::Devices);
    harness.state_mut().set_panel_height(&ctx, 520.0);
    frames(&mut harness, 2);

    open(&mut harness, &paths[0]);
    let state = harness.state();
    assert_eq!(state.view, View::Arrangement);
    assert_eq!(state.arrangement.view_place(), place);
    assert_eq!(state.selected_track, Some(tracks[1]));
    assert_eq!(state.settings.saved().detail_tab, DetailTab::Clip);
    assert_eq!(state.detail_state().height, 240.0);
    assert!((state.layout_rects.1.height() - 240.0).abs() < 2.0);

    // The end of the window saves the view too.
    harness
        .state_mut()
        .arrangement
        .set_view_place((40.0, BAR, 0.0));
    eframe::App::on_exit(harness.state_mut());
    assert_eq!(views().get(&paths[0]).unwrap().zoom, 40.0);

    let mut harness = window();
    harness.state_mut().views = views();
    let broken = ProjectView {
        zoom: f32::NAN,
        scroll: f64::INFINITY,
        track_scroll: f32::NAN,
        tab: Some(ViewTab::TimelineClip(ClipId(999))),
        track: Some(TrackId(999)),
        detail_height: f32::NAN,
        ..ProjectView::default()
    };
    views().set(&paths[1], broken);
    open(&mut harness, &paths[1]);
    let state = harness.state();
    assert_eq!((state.view, state.selected_track), (View::Session, None));
    assert_eq!(state.active_tab(), ViewTab::Session);
    let (zoom, scroll, tracks) = state.arrangement.view_place();
    assert!(zoom.is_finite() && scroll.is_finite() && tracks.is_finite());
}

/// Make the Session window with two MIDI tracks and three scenes. The first two
/// rows have clips.
fn slot_window() -> (Harness<'static, SounderApp>, [TrackId; 2]) {
    let (mut harness, tracks) = midi_window();
    let c = controller_mut(&mut harness);
    c.add_scenes_until(3);
    for track in tracks {
        for row in 0..2 {
            c.insert_midi_clip(track, row, Some(1)).unwrap();
        }
    }
    harness.state_mut().view = View::Session;
    frames(&mut harness, 3);
    (harness, tracks)
}

/// The rectangle of a slot in the Session grid.
fn slot(harness: &Harness<'static, SounderApp>, track: TrackId, row: usize) -> Rect {
    let rect = harness.state().session.slot_rect((track, row));
    rect.expect("the slot shows")
}

/// Give the rows of the full slots of `tracks`.
fn full_rows(harness: &Harness<'static, SounderApp>, tracks: [TrackId; 2]) -> [Vec<usize>; 2] {
    let project = controller(harness).project();
    tracks.map(|track| {
        (0..project.scenes().len())
            .filter(|&row| project.slot(track, row).is_some())
            .collect()
    })
}

/// A10: a drag from "+ 4 bars" and a Shift+drag from a clip select a rectangle.
/// They make no clip, move no clip and launch nothing.
#[test]
fn a_drag_selects_a_rectangle_of_slots() {
    let (mut harness, tracks) = slot_window();
    let steps = controller(&harness).history_labels().0.len();
    // The right part of an empty MIDI slot is "+ 4 bars".
    let from = slot(&harness, tracks[1], 3).right_center() - Vec2::new(8.0, 0.0);
    let to = slot(&harness, tracks[0], 1).center();
    drag(&mut harness, from, to);
    let selection = harness.state().session.selection();
    assert_eq!(selection, (Some((tracks[0], 1)), Some((tracks[1], 3))));

    for start in [
        slot(&harness, tracks[0], 0).center(),
        slot(&harness, tracks[0], 0).left_center() + Vec2::new(6.0, 0.0),
    ] {
        // Outside of the grid the nearest slot counts.
        let to = slot(&harness, tracks[1], 1).center() + Vec2::new(200.0, 0.0);
        play(
            &mut harness,
            ui_driver::drag_events(start, to, Modifiers::SHIFT),
        );
        let selection = harness.state().session.selection();
        assert_eq!(selection, (Some((tracks[1], 1)), Some((tracks[0], 0))));
    }
    assert_eq!(full_rows(&harness, tracks), [vec![0, 1], vec![0, 1]]);
    assert_eq!(controller(&harness).history_labels().0.len(), steps);
    for track in tracks {
        for row in 0..3 {
            let state = controller(&harness).slot_state(track, row);
            assert!(
                matches!(
                    state,
                    sounder_model::SlotState::Stopped | sounder_model::SlotState::Empty
                ),
                "{track}:{row} {state:?}"
            );
        }
    }
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    assert_eq!(
        full_rows(&harness, tracks),
        [Vec::<usize>::new(), Vec::new()]
    );
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    assert_eq!(full_rows(&harness, tracks), [vec![0, 1], vec![0, 1]]);
}

/// A10: Shift+click selects from the selected slot to the clicked one. A click
/// on "+ 4 bars" still makes a clip.
#[test]
fn shift_click_extends_the_slot_selection() {
    let (mut harness, tracks) = slot_window();
    let first = slot(&harness, tracks[0], 0).center();
    click_at(&mut harness, first, Modifiers::NONE);
    for (track, row) in [(tracks[1], 1), (tracks[1], 2), (tracks[0], 1)] {
        let at = slot(&harness, track, row).left_center() + Vec2::new(40.0, 0.0);
        click_at(&mut harness, at, Modifiers::SHIFT);
        let selection = harness.state().session.selection();
        assert_eq!(selection, (Some((track, row)), Some((tracks[0], 0))));
    }
    assert_eq!(full_rows(&harness, tracks), [vec![0, 1], vec![0, 1]]);
    let add = slot(&harness, tracks[1], 2).right_center() - Vec2::new(8.0, 0.0);
    click_at(&mut harness, add, Modifiers::NONE);
    assert_eq!(full_rows(&harness, tracks), [vec![0, 1], vec![0, 1, 2]]);
}

/// A10: a drag of a selected slot moves the block, Ctrl+drag copies it. One
/// undo step each, and the selection goes with the block.
#[test]
fn a_drag_of_a_selected_slot_moves_the_block() {
    let (mut harness, tracks) = slot_window();
    let select = |harness: &mut Harness<'static, SounderApp>| {
        let first = slot(harness, tracks[0], 0).center();
        click_at(harness, first, Modifiers::NONE);
        let last = slot(harness, tracks[1], 1).center();
        click_at(harness, last, Modifiers::SHIFT);
    };
    select(&mut harness);
    let (from, to) = (
        slot(&harness, tracks[0], 1).center(),
        slot(&harness, tracks[0], 2).center(),
    );
    drag(&mut harness, from, to);
    assert_eq!(full_rows(&harness, tracks), [vec![1, 2], vec![1, 2]]);
    let selection = harness.state().session.selection();
    assert_eq!(selection, (Some((tracks[0], 1)), Some((tracks[1], 2))));
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    assert_eq!(full_rows(&harness, tracks), [vec![0, 1], vec![0, 1]]);

    select(&mut harness);
    let to = slot(&harness, tracks[0], 3).center();
    play(
        &mut harness,
        ui_driver::drag_events(from, to, Modifiers::COMMAND),
    );
    assert_eq!(
        full_rows(&harness, tracks),
        [vec![0, 1, 2, 3], vec![0, 1, 2, 3]]
    );

    // A block that does not fit stays, and a message tells why.
    select(&mut harness);
    let (from, to) = (
        slot(&harness, tracks[0], 0).center(),
        slot(&harness, tracks[1], 0).center(),
    );
    drag(&mut harness, from, to);
    assert_eq!(
        full_rows(&harness, tracks),
        [vec![0, 1, 2, 3], vec![0, 1, 2, 3]]
    );
}

/// F-4: the note counter of the clip editor never covers the toolbar. At 125 %
/// in a window of 1400 points it is short.
#[test]
fn the_note_counter_does_not_cover_the_clip_toolbar() {
    for (theme, zoom, full) in [
        (Theme::Dark, 1.0, true),
        (Theme::Light, 1.25, false),
        (Theme::HighContrast, 1.25, false),
        (Theme::Dark, 1.5, false),
    ] {
        let (mut harness, [a, _]) = midi_window();
        settings::apply_theme(&harness.ctx, theme);
        harness.ctx.set_zoom_factor(zoom);
        frames(&mut harness, 3);
        let id = controller(&harness).project().track(a).unwrap().clips[0].id;
        harness.state_mut().editor.open(ClipRef::Timeline(id));
        harness.state_mut().show_detail(DetailTab::Clip);
        frames(&mut harness, 3);
        let row = rects_of(&harness, "Transform")[0];
        let screen = harness.ctx.content_rect();
        // The last button is in the row, or in a second row of a narrow editor.
        let more = *rects_of(&harness, "…")
            .iter()
            .find(|rect| (-4.0..40.0).contains(&(rect.center().y - row.center().y)))
            .expect("the last button shows");
        assert!(screen.contains_rect(more), "{zoom}: {more:?}");
        let last = (controls(&harness).into_iter())
            .filter(|(_, role, rect)| {
                *role == egui::Role::Button && (rect.center().y - row.center().y).abs() < 4.0
            })
            .map(|(.., rect)| rect.right())
            .fold(row.right(), f32::max);
        let line = Rect::from_x_y_ranges(screen.x_range(), row.y_range());
        let texts = texts_in(&harness, line);
        assert_eq!(overlaps(&texts), [], "{zoom}");
        let counter: Vec<_> = texts
            .iter()
            .filter(|(text, _)| text.ends_with(" selected") || text.contains(" / "))
            .collect();
        if full {
            assert!(counter[0].0.ends_with(" selected"), "{counter:?}");
        }
        for (text, rect) in counter {
            assert!(rect.left() > last, "{zoom}: {text} {rect:?} {last}");
        }
    }
}

/// A10 with the interface size 125 %.
#[test]
fn the_slot_rectangle_works_with_a_larger_interface() {
    let (mut harness, tracks) = slot_window();
    harness.ctx.set_zoom_factor(1.25);
    frames(&mut harness, 3);
    let from = slot(&harness, tracks[0], 0).center();
    let to = slot(&harness, tracks[1], 1).center();
    play(
        &mut harness,
        ui_driver::drag_events(from, to, Modifiers::SHIFT),
    );
    let selection = harness.state().session.selection();
    assert_eq!(selection, (Some((tracks[1], 1)), Some((tracks[0], 0))));
}

/// Set the interface size and hide the detail area: a small window keeps
/// room for the tracks then.
fn scale_interface(harness: &mut Harness<'static, SounderApp>, zoom: f32) {
    harness.ctx.set_zoom_factor(zoom);
    press_key(harness, Key::D, Modifiers::COMMAND | Modifiers::SHIFT);
    frames(harness, 10);
}

/// B1: Shift+drag on an automation lane, then "Shape" in the context menu
/// writes a pump into the range on the grid. The menu scales and stretches
/// the points, and Ctrl+Z takes each edit back.
#[test]
fn the_menu_of_a_lane_writes_a_shape_into_the_selected_range() {
    use sounder_model::{AutomationOwner, AutomationTarget};

    for (theme, zoom) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.25),
        (Theme::HighContrast, 1.0),
    ] {
        let (mut harness, [a, _]) = midi_window();
        settings::apply_theme(&harness.ctx, theme);
        scale_interface(&mut harness, zoom);
        let owner = AutomationOwner::Track(a);
        let volume = AutomationTarget::Volume;
        controller_mut(&mut harness)
            .add_automation_lane(owner, volume)
            .unwrap();
        frames(&mut harness, 3);
        let scale = controller(&harness).target_info(a, volume).unwrap().scale;
        let at = |harness: &Harness<'static, SounderApp>, tick: f64| {
            let arrangement = &harness.state().arrangement;
            arrangement.lane_point(a, 0, (tick, 0.3), scale).unwrap()
        };
        let points = |harness: &Harness<'static, SounderApp>| {
            let lanes = controller(harness).project().lanes(owner).unwrap();
            lanes[0].envelope.points().to_vec()
        };
        let flat = points(&harness);

        // Without a range the menu tells what to do.
        let middle = at(&harness, 1.5 * BAR);
        right_click(&mut harness, middle);
        let shape = *rects_of(&harness, "Shape")
            .first()
            .expect("the menu has Shape");
        click_at(&mut harness, shape.center(), Modifiers::NONE);
        assert!(rects_of(&harness, "Pump").is_empty());
        press_key(&mut harness, Key::Escape, Modifiers::NONE);

        let (from, to) = (at(&harness, 1.02 * BAR), at(&harness, 1.98 * BAR));
        play(
            &mut harness,
            ui_driver::drag_events(from, to, Modifiers::SHIFT),
        );
        right_click(&mut harness, middle);
        click_exact(&mut harness, "Shape");
        frames(&mut harness, 2);
        click_exact(&mut harness, "Pump");
        frames(&mut harness, 2);
        let pump = points(&harness);
        assert!(pump.len() > flat.len() + 2, "{pump:?}");
        let value = |points: &[sounder_model::AutomationPoint], tick: f64| {
            let envelope = sounder_model::Envelope::new(points.to_vec());
            envelope.value_at(tick, false).unwrap()
        };
        assert!(value(&pump, BAR + 1.0) < 0.05);
        for outside in [0.5 * BAR, BAR, 2.0 * BAR, 3.0 * BAR] {
            assert_eq!(value(&pump, outside), flat[0].value, "{outside}");
        }

        // The points inside the range: half as deep from the top.
        right_click(&mut harness, middle);
        click_exact(&mut harness, "Scale the values");
        frames(&mut harness, 2);
        click_exact(&mut harness, "Top");
        click_exact(&mut harness, "50 %");
        frames(&mut harness, 2);
        let scaled = value(&points(&harness), BAR + 1.0);
        assert!(scaled > value(&pump, BAR + 1.0) + 0.01, "{scaled}");
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        assert_eq!(points(&harness), pump);

        right_click(&mut harness, middle);
        click_exact(&mut harness, "Stretch the points");
        frames(&mut harness, 2);
        click_exact(&mut harness, "× 0.5");
        frames(&mut harness, 2);
        assert_ne!(points(&harness), pump);
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        assert_eq!(points(&harness), flat);
    }
}

/// B3: Alt+drag of the right edge stretches a clip with its notes and holds
/// at × 0.5. The same drag without Alt trims it as before.
#[test]
fn alt_drag_of_the_right_edge_stretches_a_clip() {
    for zoom in [1.0, 1.25] {
        for alt in [true, false] {
            let (mut harness, [a, _]) = midi_window();
            scale_interface(&mut harness, zoom);
            frames(&mut harness, 3);
            let id = controller(&harness).project().track(a).unwrap().clips[0].id;
            let rect = timeline_clip(&harness, id);
            let from = Pos2::new(rect.right() - 2.0, rect.center().y);
            // Some points away from the middle: the factor holds the edge.
            let to = from - Vec2::new(rect.width() / 2.0 - 5.0, 0.0);
            let modifiers = if alt { Modifiers::ALT } else { Modifiers::NONE };
            let mut events = ui_driver::drag_events(from, to, modifiers);
            let release = events.split_off(events.len() - 2);
            for list in events {
                harness.input_mut().events.extend(list);
                frames(&mut harness, 1);
            }
            assert_eq!(shows_text(&harness, "× 0.5"), alt);
            play(&mut harness, release);
            let note = |harness: &Harness<'static, SounderApp>| {
                let (_, clip) = controller(harness).project().clip(id).unwrap();
                let sounder_model::TimelineContent::Midi(midi) = &clip.content else {
                    panic!("a MIDI clip");
                };
                (midi.length, midi.clip.notes()[0].length)
            };
            let (length, note_length) = note(&harness);
            if alt {
                assert_eq!((length, note_length), (BAR / 2.0, 960.0));
            } else {
                assert!(length < BAR && note_length == 1_920.0);
            }
            press_key(&mut harness, Key::Z, Modifiers::COMMAND);
            assert_eq!(note(&harness), (BAR, 1_920.0));
        }
    }
}

/// B2: the section bar moves a section with a drag, copies it with Ctrl+drag,
/// loops it with a double-click and deletes it with Delete. A line and a
/// text show the place during the drag, and the bar moves no control.
#[test]
fn the_section_bar_moves_copies_loops_and_deletes_a_section() {
    for (theme, zoom) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.25),
        (Theme::HighContrast, 1.0),
    ] {
        let (mut harness, [a, _]) = midi_window();
        settings::apply_theme(&harness.ctx, theme);
        scale_interface(&mut harness, zoom);
        frames(&mut harness, 3);
        let clip = controller(&harness).project().track(a).unwrap().clips[0].id;
        let place = timeline_clip(&harness, clip);
        assert!(shows_text(&harness, "Sections: right-click the ruler"));
        let c = controller_mut(&mut harness);
        c.insert_timeline_midi_clip(a, 2.0 * BAR, 2.0 * BAR)
            .unwrap();
        c.add_locator(0.0, "Verse");
        c.add_locator(2.0 * BAR, "Drop");
        frames(&mut harness, 2);
        assert_eq!(timeline_clip(&harness, clip), place);
        let before = controller(&harness).project_file_text();
        let names = |harness: &Harness<'static, SounderApp>| -> Vec<String> {
            let sections = controller(harness).sections();
            sections.into_iter().map(|s| s.name).collect()
        };
        let block = |harness: &Harness<'static, SounderApp>, index: usize| {
            let section = &controller(harness).sections()[index];
            harness.state().arrangement.section_rect(section)
        };

        let (verse, drop_block) = (block(&harness, 0), block(&harness, 1));
        let to = Pos2::new(verse.left() + 4.0, verse.center().y);
        let mut events = ui_driver::drag_events(drop_block.center(), to, Modifiers::NONE);
        let release = events.split_off(events.len() - 2);
        for list in events {
            harness.input_mut().events.extend(list);
            frames(&mut harness, 1);
        }
        assert!(shows_text(&harness, "Move Drop before Verse"));
        play(&mut harness, release);
        assert_eq!(names(&harness), ["Drop", "Verse"]);
        assert_eq!(clip_starts(&harness, a), [0.0, 2.0 * BAR]);
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        assert_eq!(controller(&harness).project_file_text(), before);

        // Ctrl+drag to the end of the song.
        let to = Pos2::new(drop_block.right() - 2.0, verse.center().y);
        play(
            &mut harness,
            ui_driver::drag_events(verse.center(), to, Modifiers::COMMAND),
        );
        assert_eq!(names(&harness), ["Verse", "Drop", "Verse"]);
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);

        // One frame takes 0.25 s: both clicks come in one frame.
        let clicks = ui_driver::click_events(
            drop_block.center(),
            PointerButton::Primary,
            Modifiers::NONE,
            2,
        );
        play(
            &mut harness,
            VecDeque::from([clicks.into_iter().flatten().collect()]),
        );
        let settings = controller(&harness).settings();
        assert!(settings.loop_enabled);
        assert_eq!(
            (settings.loop_range.start(), settings.loop_range.end()),
            (2.0 * BAR, 4.0 * BAR)
        );

        // Escape clears the selection: Delete then removes no section.
        click_at(&mut harness, verse.center(), Modifiers::NONE);
        press_key(&mut harness, Key::Escape, Modifiers::NONE);
        press_key(&mut harness, Key::Delete, Modifiers::NONE);
        assert_eq!(names(&harness), ["Verse", "Drop"]);
        click_at(&mut harness, verse.center(), Modifiers::NONE);
        press_key(&mut harness, Key::Delete, Modifiers::NONE);
        assert_eq!(names(&harness), ["Drop"]);
        assert_eq!(clip_starts(&harness, a), [0.0]);

        // The same edits are in the menu.
        let only = block(&harness, 0).center();
        right_click(&mut harness, only);
        click_label(&mut harness, "Duplicate section");
        assert_eq!(names(&harness), ["Drop", "Drop"]);
    }
}

/// Delete with a section, a time range or lane points acts on them. The
/// selected track stays (it went away with them before).
#[test]
fn delete_of_a_selection_in_the_arrangement_keeps_the_selected_track() {
    use sounder_model::{AutomationOwner, AutomationTarget};

    let (mut harness, [a, b]) = midi_window();
    let volume = AutomationTarget::Volume;
    let c = controller_mut(&mut harness);
    c.add_automation_lane(AutomationOwner::Track(a), volume)
        .unwrap();
    c.add_locator(0.0, "Verse");
    c.add_locator(4.0 * BAR, "End");
    frames(&mut harness, 2);
    let tracks = |harness: &Harness<'static, SounderApp>| -> Vec<sounder_model::TrackId> {
        let tracks = controller(harness).project().tracks();
        tracks.iter().map(|t| t.id).collect()
    };
    let scale = controller(&harness).target_info(a, volume).unwrap().scale;
    let lane = |harness: &Harness<'static, SounderApp>, tick: f64| {
        let arrangement = &harness.state().arrangement;
        arrangement.lane_point(a, 0, (tick, 0.3), scale).unwrap()
    };

    // A lane range with a point, and then the range that is left.
    harness.state_mut().select_track(a);
    let (from, to) = (lane(&harness, 200.0), lane(&harness, BAR));
    play(
        &mut harness,
        ui_driver::drag_events(from, to, Modifiers::SHIFT),
    );
    assert!(harness.state().arrangement.takes_delete());
    for _ in 0..2 {
        press_key(&mut harness, Key::Delete, Modifiers::NONE);
        assert_eq!(tracks(&harness), [a, b]);
    }
    let lanes = &controller(&harness).project().track(a).unwrap().automation;
    assert!(lanes[0].envelope.points().is_empty());

    // A time range on a track.
    let row = harness.state().arrangement.row_rect(b).unwrap();
    let from = Pos2::new(row.left() + row.width() * 0.9, row.center().y);
    let clip = controller(&harness).project().track(b).unwrap().clips[0].id;
    let to = timeline_clip(&harness, clip).center();
    drag(&mut harness, from, to);
    harness.state_mut().selected_track = Some(b);
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    assert_eq!(tracks(&harness), [a, b]);

    let section = controller(&harness).sections()[0].clone();
    let at = harness.state().arrangement.section_rect(&section).center();
    harness.state_mut().selected_track = Some(b);
    click_at(&mut harness, at, Modifiers::NONE);
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    assert_eq!(controller(&harness).sections().len(), 1);
    assert_eq!(tracks(&harness), [a, b]);
}
