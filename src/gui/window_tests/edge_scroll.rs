//! Window tests of the scroll at the edge of a view during a drag (phase 159): a held
//! drag scrolls the view, the dragged item stays under the pointer, and the drop
//! lands at the place that shows.

use super::cells::{cell, put_clip};
use super::mixer::Window;
use super::*;
use crate::controller::NewTrack;

const BAR: f64 = 3840.0;

/// The frames of a hold: a frame of the tests scrolls 0.1 s.
const HOLD: usize = 12;

/// Make a window with 30 MIDI tracks. Track 1 and track 21 have a timeline clip in
/// bar 5, and track 1 has a slot clip in row 1.
fn song(view: View) -> (Window, Vec<TrackId>, [ClipId; 2]) {
    let mut live = offline_controller();
    live.stop_autosave();
    let tracks: Vec<TrackId> = (0..30)
        .map(|_| live.add_track(NewTrack::Midi(None), None).unwrap())
        .collect();
    let clips = [0, 20].map(|index| {
        live.insert_timeline_midi_clip(tracks[index], 4.0 * BAR, BAR)
            .unwrap()
    });
    live.add_scenes_until(40);
    put_clip(&mut live, tracks[0], 0);
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut harness = open_window(live, saved, view);
    harness.state_mut().arrangement.zoom = 24.0;
    harness.state_mut().arrangement.set_follow(false);
    frames(&mut harness, 3);
    (harness, tracks, clips)
}

/// Press at `from`, move to `rest` and stay there for `count` frames.
fn hold(harness: &mut Window, from: Pos2, rest: Pos2, modifiers: Modifiers, count: usize) {
    let mut events = ui_driver::drag_events(from, rest, modifiers);
    events.truncate(events.len() - 2);
    play(harness, events);
    frames(harness, count);
}

fn release(harness: &mut Window, at: Pos2) {
    let up = Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    };
    let keys = Event::ModifiersChanged(Modifiers::NONE);
    play(harness, VecDeque::from([vec![up], vec![keys]]));
    frames(harness, 2);
}

fn scroll(harness: &Window) -> (f64, f32) {
    let (_, time, tracks) = harness.state().arrangement.view_place();
    (time, tracks)
}

fn set_scroll(harness: &mut Window, time: f64, tracks: f32) {
    harness.state_mut().arrangement.scroll = time;
    harness.state_mut().arrangement.track_scroll = tracks;
    frames(harness, 2);
}

fn timeline(harness: &Window) -> Rect {
    harness.state().arrangement.timeline
}

/// The tick at `x` of the timeline.
fn tick_at(harness: &Window, x: f32) -> f64 {
    let state = &harness.state().arrangement;
    state.scroll + f64::from(x - state.timeline.left()) / f64::from(state.zoom) * 960.0
}

/// The track under `at` in the Arrangement.
fn track_at(harness: &Window, tracks: &[TrackId], at: Pos2) -> TrackId {
    let row = |id: &TrackId| harness.state().arrangement.row_rect(*id);
    let found = tracks
        .iter()
        .find(|id| row(id).is_some_and(|r| r.y_range().contains(at.y)));
    *found.expect("a row under the pointer")
}

fn place_of(harness: &Window, clip: ClipId) -> (TrackId, f64, f64) {
    let live = controller(harness);
    let (track, clip) = live.project().clip(clip).unwrap();
    (track, clip.start(), clip.end(live.settings().tempo))
}

fn clip_center(harness: &Window, track: TrackId) -> Pos2 {
    let state = &harness.state().arrangement;
    let rect = state.timeline_rect(track, 4.0 * BAR, 5.0 * BAR).unwrap();
    rect.center()
}

/// Tell if the window asks for the next frame at once.
fn runs(harness: &Window) -> bool {
    harness.output().viewport_output[&egui::ViewportId::ROOT]
        .repaint_delay
        .is_zero()
}

/// Tell if the scroll at an edge asked for the frame. The engine also asks for
/// frames, from its own thread and at any time (see `wake_watch`).
fn scroll_asks(harness: &Window) -> bool {
    let causes = harness.ctx.repaint_causes();
    causes.iter().any(|c| c.file.ends_with("edge_scroll.rs"))
}

#[test]
fn a_clip_goes_to_a_far_bar_and_back() {
    let (mut harness, tracks, [clip, _]) = song(View::Arrangement);
    let from = clip_center(&harness, tracks[0]);
    let area = timeline(&harness);
    let right = Pos2::new(area.right() - 2.0, from.y);
    hold(&mut harness, from, right, Modifiers::NONE, 40);
    let (time, _) = scroll(&harness);
    assert!(time > 30.0 * BAR, "{time}");
    // The person held the clip in its middle.
    let expected = tick_at(&harness, right.x) - BAR / 2.0;
    release(&mut harness, right);
    assert_eq!(scroll(&harness).0, time, "the drop scrolls nothing");
    let (track, start, _) = place_of(&harness, clip);
    assert_eq!(track, tracks[0]);
    assert!((start - expected).abs() <= 480.0, "{start} {expected}");

    // To the left edge until the start of the song. The pointer is past the edge.
    let state = &harness.state().arrangement;
    let from = state.timeline_rect(tracks[0], start, start + BAR).unwrap();
    let from = Pos2::new(from.left() + 20.0, from.center().y);
    let left = Pos2::new(area.left() - 30.0, from.y);
    hold(&mut harness, from, left, Modifiers::NONE, 60);
    assert_eq!(scroll(&harness).0, 0.0);
    assert!(!runs(&harness), "no frames at the start of the song");
    release(&mut harness, left);
    assert_eq!(place_of(&harness, clip).1, 0.0);
}

#[test]
fn a_clip_goes_to_a_far_track_and_back() {
    let (mut harness, tracks, [clip, _]) = song(View::Arrangement);
    let from = clip_center(&harness, tracks[0]);
    let area = timeline(&harness);
    let bottom = Pos2::new(from.x, area.bottom() - 4.0);
    hold(&mut harness, from, bottom, Modifiers::NONE, HOLD);
    assert!(scroll(&harness).1 > 200.0, "{:?}", scroll(&harness));
    let expected = track_at(&harness, &tracks, bottom);
    release(&mut harness, bottom);
    assert_eq!(place_of(&harness, clip), (expected, 4.0 * BAR, 5.0 * BAR));

    let from = clip_center(&harness, expected);
    let top = Pos2::new(from.x, area.top() + 3.0);
    hold(&mut harness, from, top, Modifiers::NONE, 40);
    assert_eq!(scroll(&harness).1, 0.0);
    release(&mut harness, top);
    assert_eq!(place_of(&harness, clip).0, tracks[0]);
}

#[test]
fn a_trim_follows_the_edge() {
    let (mut harness, tracks, [clip, _]) = song(View::Arrangement);
    // A clip without a loop ends at its content.
    let live = controller_mut(&mut harness);
    live.set_clip_loop(clip, Some(BAR)).unwrap();
    frames(&mut harness, 2);
    let area = timeline(&harness);
    let state = &harness.state().arrangement;
    let rect = state.timeline_rect(tracks[0], 4.0 * BAR, 5.0 * BAR);
    let from = rect.unwrap().right_center() - egui::vec2(2.0, 0.0);
    let right = Pos2::new(area.right() - 1.0, area.bottom() - 1.0);
    hold(&mut harness, from, right, Modifiers::NONE, 30);
    let (time, tracks_at) = scroll(&harness);
    assert!(time > 10.0 * BAR && tracks_at == 0.0);
    let expected = tick_at(&harness, right.x);
    release(&mut harness, right);
    let (_, start, end) = place_of(&harness, clip);
    assert_eq!(start, 4.0 * BAR);
    assert!((end - expected).abs() <= 600.0, "{end} {expected}");
}

#[test]
fn a_time_selection_and_a_loop_grow_past_the_view() {
    let (mut harness, tracks, _) = song(View::Arrangement);
    let area = timeline(&harness);
    let from = Pos2::new(area.left() + 96.0, clip_center(&harness, tracks[0]).y);
    let corner = area.right_bottom() - egui::vec2(1.0, 1.0);
    hold(&mut harness, from, corner, Modifiers::SHIFT, 20);
    let (time, down) = scroll(&harness);
    assert!(time > 10.0 * BAR && down > 200.0, "{time} {down}");
    let expected = (
        tick_at(&harness, corner.x),
        track_at(&harness, &tracks, corner),
    );
    release(&mut harness, corner);
    let (rows, start, end) = harness.state().arrangement.time_selection().unwrap();
    assert_eq!((rows[0], start), (tracks[0], BAR), "the start stays");
    assert_eq!(rows.last(), Some(&expected.1));
    assert!((end - expected.0).abs() <= 480.0, "{end} {expected:?}");

    set_scroll(&mut harness, 0.0, 0.0);
    let ruler = area.top() - 12.0;
    let from = Pos2::new(area.left() + 100.0, ruler);
    let right = Pos2::new(area.right() + 30.0, ruler);
    hold(&mut harness, from, right, Modifiers::NONE, 20);
    let expected = tick_at(&harness, area.right());
    release(&mut harness, right);
    let range = &controller(&harness).settings().loop_range;
    assert_eq!(range.start(), BAR);
    assert!(range.end() > 20.0 * BAR);
    assert!((range.end() - expected).abs() <= BAR, "{}", range.end());
}

/// Ctrl and a drag select the clips in a box. The box keeps its first corner in the song.
#[test]
fn a_box_selects_the_clips_that_scrolled_out() {
    let (mut harness, tracks, clips) = song(View::Arrangement);
    let area = timeline(&harness);
    let from = clip_center(&harness, tracks[0]) - egui::vec2(80.0, 0.0);
    let bottom = Pos2::new(from.x + 100.0, area.bottom() - 1.0);
    hold(&mut harness, from, bottom, Modifiers::COMMAND, 40);
    assert!(scroll(&harness).1 > 400.0);
    release(&mut harness, bottom);
    assert_eq!(harness.state().arrangement.selection(), clips);
}

#[test]
fn a_track_goes_over_many_rows() {
    let (mut harness, tracks, _) = song(View::Arrangement);
    let index = |h: &Window, id| controller(h).project().track_index(id).unwrap();
    let area = timeline(&harness);
    let grip = |h: &Window, id| {
        let row = h.state().arrangement.row_rect(id).unwrap();
        let mut grips = texts_in(h, row).into_iter().filter(|(text, _)| text == "⠿");
        grips.next().expect("the handle").1.center()
    };
    let from = grip(&harness, tracks[0]);
    let bottom = Pos2::new(from.x, area.bottom() - 6.0);
    hold(&mut harness, from, bottom, Modifiers::NONE, HOLD);
    let (time, down) = scroll(&harness);
    assert!(time == 0.0 && down > 200.0, "{time} {down}");
    let over = index(&harness, track_at(&harness, &tracks, bottom));
    release(&mut harness, bottom);
    let new = index(&harness, tracks[0]);
    assert!(new + 1 == over || new == over, "{new} {over}");

    let from = grip(&harness, tracks[0]);
    let top = Pos2::new(from.x, area.top() + 2.0);
    hold(&mut harness, from, top, Modifiers::NONE, 40);
    assert_eq!(scroll(&harness).1, 0.0);
    release(&mut harness, top);
    assert_eq!(index(&harness, tracks[0]), 0);
}

/// The view of the Session grid: between the first cell and the detail area.
fn grid_view(harness: &Window) -> Rect {
    harness.state().layout_rects.0
}

#[test]
fn a_slot_goes_to_a_far_track_and_a_far_scene() {
    let (mut harness, tracks, _) = song(View::Session);
    let from = cell(&harness, tracks[0], 0);
    let from = from.center() + egui::vec2(10.0, 0.0);
    let view = grid_view(&harness);
    // The scroll bars are at the right and at the bottom.
    let corner = view.right_bottom() - egui::vec2(24.0, 24.0);
    hold(&mut harness, from, corner, Modifiers::NONE, HOLD);
    let target = harness.state().session.slot_at(corner);
    let Some((track, row)) = target else {
        panic!("a slot under the pointer")
    };
    let column = tracks.iter().position(|t| *t == track).unwrap();
    assert!(column > 10 && row > 12, "{column} {row}");
    release(&mut harness, corner);
    let project = controller(&harness).project();
    assert!(project.slot(tracks[0], 0).is_none());
    assert!(
        project.slot(track, row).is_some(),
        "the clip is at the drop"
    );
}

/// A track header of the Session goes to a column that did not show. The rows stay.
#[test]
fn a_column_goes_over_many_columns() {
    let (mut harness, tracks, _) = song(View::Session);
    let head = cell(&harness, tracks[0], 0);
    let view = grid_view(&harness);
    let grips = texts_in(&harness, view);
    let grip = grips.iter().find(|(text, rect)| {
        text == "⠿" && head.x_range().contains(rect.center().x) && rect.bottom() < head.top()
    });
    let grip = grip.expect("the handle").1.center();
    let right = Pos2::new(view.right() - 24.0, grip.y);
    hold(&mut harness, grip, right, Modifiers::NONE, HOLD);
    release(&mut harness, right);
    let index = controller(&harness).project().track_index(tracks[0]);
    assert!(index.unwrap() > 10, "{index:?}");
}

#[test]
fn an_effect_from_the_browser_goes_to_a_far_track_in_two_views() {
    for view in [View::Arrangement, View::Session] {
        let (mut harness, tracks, _) = song(view);
        find_in_browser(&mut harness, "Vocoder");
        let from = rects_of(&harness, "Vocoder")[0].center();
        let area = grid_view(&harness);
        let to = match view {
            View::Arrangement => Pos2::new(area.center().x, timeline(&harness).bottom() - 4.0),
            _ => Pos2::new(area.right() - 24.0, cell(&harness, tracks[0], 1).center().y),
        };
        let under = |h: &Window| match view {
            View::Arrangement => track_at(h, &tracks, to),
            _ => h.state().session.slot_at(to).unwrap().0,
        };
        let before = under(&harness);
        hold(&mut harness, from, to, Modifiers::NONE, HOLD);
        let expected = under(&harness);
        release(&mut harness, to);
        let all = controller(&harness).project().tracks();
        let found: Vec<TrackId> = (all.iter().filter(|t| !t.devices.is_empty()))
            .map(|t| t.id)
            .collect();
        assert_eq!(found, [expected], "{view:?}");
        assert!(expected.0 >= before.0 + 3, "{view:?} {before} {expected}");
        assert_eq!(scroll(&harness).0, 0.0, "the time stays");
    }
}

/// The window asks for frames only while the drag is at an edge and scrolls. A drag that
/// starts near an edge does not jump.
#[test]
fn only_a_drag_at_an_edge_asks_for_frames() {
    let (mut harness, tracks, _) = song(View::Arrangement);
    wait_for(&mut harness, "a quiet window", |h| !runs(h));
    let count = |h: &mut Window| {
        let one = |h: &mut Window| {
            frames(h, 1);
            usize::from(runs(h) && scroll_asks(h))
        };
        (0..8).map(|_| one(h)).sum::<usize>()
    };
    let from = clip_center(&harness, tracks[0]);
    let area = timeline(&harness);
    // The pointer at the edge without a button.
    hover(&mut harness, Pos2::new(area.right() - 2.0, from.y));
    frames(&mut harness, 4);
    assert_eq!(count(&mut harness), 0);
    hold(&mut harness, from, area.center(), Modifiers::NONE, 4);
    assert_eq!(count(&mut harness), 0, "a drag in the middle");
    let right = Pos2::new(area.right() - 2.0, from.y);
    play(
        &mut harness,
        VecDeque::from([vec![Event::PointerMoved(right)]]),
    );
    frames(&mut harness, 3);
    assert_eq!(count(&mut harness), 8, "a drag at the edge");
    release(&mut harness, right);
    frames(&mut harness, 4);
    assert_eq!(count(&mut harness), 0, "after the drop");

    // A press on a clip in the edge zone: the first frames of the drag scroll nothing.
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    harness.state_mut().arrangement.zoom = 200.0;
    let start = 4.5 * BAR - f64::from(area.width() - 12.0) / 200.0 * 960.0;
    set_scroll(&mut harness, start, 0.0);
    let at = clip_center(&harness, tracks[0]);
    let at = Pos2::new(area.right() - 12.0, at.y);
    let mut events = ui_driver::drag_events(at, at - egui::vec2(8.0, 0.0), Modifiers::NONE);
    events.truncate(2);
    events.push_back(vec![Event::PointerMoved(at - egui::vec2(8.0, 0.0))]);
    play(&mut harness, events);
    assert_eq!(scroll(&harness).0, start, "no jump");
    frames(&mut harness, 4);
    assert!(scroll(&harness).0 > start);
}

/// "Follow" does not move the view under a drag, and the place of the drop stays in the
/// view. When the play head is in the view again, "Follow" goes on.
#[test]
fn follow_waits_for_a_drag() {
    let (mut harness, tracks, [clip, _]) = song(View::Arrangement);
    let play_at = |h: &mut Window, position: f64| {
        controller_mut(h).report_position_for_tests(position);
        frames(h, 1);
    };
    harness.state_mut().arrangement.set_follow(true);
    play_at(&mut harness, 0.0);
    let from = clip_center(&harness, tracks[0]);
    let right = Pos2::new(timeline(&harness).right() - 1.0, from.y);
    hold(&mut harness, from, right, Modifiers::NONE, 30);
    let (time, _) = scroll(&harness);
    assert!(time > 10.0 * BAR, "{time}");
    release(&mut harness, right);
    play_at(&mut harness, 100.0);
    assert_eq!(scroll(&harness).0, time, "the drop stays in the view");
    assert!(place_of(&harness, clip).1 > time);
    play_at(&mut harness, time + BAR);
    assert_eq!(scroll(&harness).0, time);
    play_at(&mut harness, 100.0);
    assert_eq!(scroll(&harness).0, 0.0, "Follow goes on");
}
