//! Drags from the browser and between the views.

use super::*;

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
        harness.state().arrangement.view.timeline.contains(to),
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
    let list_bottom = panel.bottom() - super::super::browser::FOLDED_FOOTER_HEIGHT;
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
