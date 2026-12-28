//! Window tests of the scroll at the edge of a view during a drag (phases 159 and 183): a held
//! drag scrolls the view, the dragged item stays under the pointer, and the drop
//! lands at the place that shows.

use super::cells::{cell, put_clip};
use super::mixer::Window;
use super::*;
use crate::controller::NewTrack;
use sounder_model::{AutomationOwner, AutomationTarget};

pub(super) const BAR: f64 = 3840.0;

/// The frames of a hold: a frame of the tests scrolls 0.1 s.
pub(super) const HOLD: usize = 12;

/// Make a window with 30 MIDI tracks. Track 1 and track 21 have a timeline clip in
/// bar 5, and track 1 has a slot clip in row 1.
pub(super) fn song(view: View) -> (Window, Vec<TrackId>, [ClipId; 2]) {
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
    harness.state_mut().arrangement.view.zoom = 24.0;
    harness.state_mut().arrangement.set_follow(false);
    frames(&mut harness, 3);
    (harness, tracks, clips)
}

/// Press at `from`, move to `rest` and stay there for `count` frames.
pub(super) fn hold(
    harness: &mut Window,
    from: Pos2,
    rest: Pos2,
    modifiers: Modifiers,
    count: usize,
) {
    let mut events = ui_driver::drag_events(from, rest, modifiers);
    events.truncate(events.len() - 2);
    play(harness, events);
    frames(harness, count);
}

pub(super) fn release(harness: &mut Window, at: Pos2) {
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
    harness.state_mut().arrangement.view.scroll = time;
    harness.state_mut().arrangement.view.track_scroll = tracks;
    frames(harness, 2);
}

pub(super) fn timeline(harness: &Window) -> Rect {
    harness.state().arrangement.view.timeline
}

/// The tick at `x` of the timeline.
fn tick_at(harness: &Window, x: f32) -> f64 {
    let state = &harness.state().arrangement;
    state.view.scroll
        + f64::from(x - state.view.timeline.left()) / f64::from(state.view.zoom) * 960.0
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
    assert!(!scroll_asks(&harness), "no frames at the start of the song");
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
    harness.state_mut().arrangement.view.zoom = 200.0;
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

pub(super) fn depth(harness: &Window) -> usize {
    controller(harness).history_depth()
}

/// The volume lane of `track` with a point at bar 3 and at bar 5. Give its owner.
pub(super) fn volume_lane(harness: &mut Window, track: TrackId) -> AutomationOwner {
    let owner = AutomationOwner::Track(track);
    let live = controller_mut(harness);
    for (bar, value) in [(2.0, 0.5), (4.0, 0.8)] {
        live.add_automation_point(owner, AutomationTarget::Volume, bar * BAR, value)
            .unwrap();
    }
    frames(harness, 3);
    owner
}

/// The tick and the value of each point of the volume lane of `track`.
pub(super) fn points(harness: &Window, owner: AutomationOwner) -> Vec<(f64, f32)> {
    let lanes = controller(harness).project().lanes(owner).unwrap();
    let points = lanes[0].envelope.points().iter();
    points.map(|p| (p.tick, p.value)).collect()
}

fn point_place(harness: &Window, owner: AutomationOwner, point: (f64, f32)) -> Pos2 {
    let info = controller(harness).target_info(owner.channel(), AutomationTarget::Volume);
    let track = owner.track().unwrap();
    let arrangement = &harness.state().arrangement;
    let place = arrangement.lane_point(track, 0, point, info.unwrap().scale);
    place.expect("the lane shows")
}

/// The point comes from the pointer in the view that scrolled, and its value stays. A drag to
/// the left edge brings it to the start of the song.
#[test]
fn an_automation_point_goes_to_a_far_bar_and_back() {
    let (mut harness, tracks, _) = song(View::Arrangement);
    let owner = volume_lane(&mut harness, tracks[0]);
    let old = points(&harness, owner);
    let undo = depth(&harness);
    let from = point_place(&harness, owner, old[1]);
    let area = timeline(&harness);
    let right = Pos2::new(area.right() + 40.0, from.y);
    hold(&mut harness, from, right, Modifiers::NONE, 40);
    let (time, down) = scroll(&harness);
    assert!(time > 30.0 * BAR && down == 0.0, "{time} {down}");
    let expected = tick_at(&harness, area.right());
    release(&mut harness, right);
    assert_eq!(scroll(&harness).0, time, "the drop scrolls nothing");
    let new = points(&harness, owner);
    assert_eq!(new[0], old[0]);
    assert!((new[1].0 - expected).abs() <= 480.0, "{new:?} {expected}");
    assert!((new[1].1 - old[1].1).abs() < 0.01, "{old:?} {new:?}");
    assert_eq!(depth(&harness), undo + 1);

    let from = point_place(&harness, owner, new[1]);
    let left = Pos2::new(area.left() + 1.0, from.y);
    hold(&mut harness, from, left, Modifiers::NONE, 60);
    assert_eq!(scroll(&harness).0, 0.0);
    assert!(!scroll_asks(&harness), "no frames at the start of the song");
    release(&mut harness, left);
    let back = points(&harness, owner);
    assert_eq!((back[0].0, back[1]), (0.0, old[0]));
    assert!((back[0].1 - old[1].1).abs() < 0.01, "{back:?}");
    assert_eq!(depth(&harness), undo + 2);
}

/// Shift+drag on a lane selects a time range, and Alt+drag bends a line: only the first has a
/// time that a scroll can change.
#[test]
fn a_range_of_a_lane_scrolls_and_a_curve_does_not() {
    let (mut harness, tracks, _) = song(View::Arrangement);
    let owner = volume_lane(&mut harness, tracks[0]);
    let area = timeline(&harness);
    let middle = harness.state().arrangement.lane_rect(tracks[0], 0).unwrap();
    let right = Pos2::new(area.right() - 1.0, middle.center().y);
    let bend = point_place(&harness, owner, (3.0 * BAR, 0.65));
    hold(&mut harness, bend, right, Modifiers::ALT, HOLD);
    assert_eq!(scroll(&harness).0, 0.0);
    release(&mut harness, right);
    let from = Pos2::new(area.left() + 20.0, middle.top() + 5.0);
    hold(&mut harness, from, right, Modifiers::SHIFT, HOLD);
    assert!(scroll(&harness).0 > 5.0 * BAR);
    release(&mut harness, right);
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    assert_eq!(points(&harness, owner), [], "the range has both points");
}

/// Escape ends a drag as a release does. The view stops, also with the button down.
#[test]
fn escape_stops_the_scroll() {
    let (mut harness, tracks, _) = song(View::Arrangement);
    let owner = volume_lane(&mut harness, tracks[0]);
    let point = points(&harness, owner)[1];
    let from = point_place(&harness, owner, point);
    let right = Pos2::new(timeline(&harness).right() - 1.0, from.y);
    hold(&mut harness, from, right, Modifiers::NONE, HOLD);
    let (time, _) = scroll(&harness);
    assert!(time > 0.0);
    let undo = depth(&harness);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, HOLD);
    assert_eq!(scroll(&harness).0, time);
    assert!(!scroll_asks(&harness));
    release(&mut harness, right);
    assert!(depth(&harness) <= undo + 1);
    assert_eq!(scroll(&harness).0, time);
}

/// A long press is a drag for egui. It scrolls only after the pointer moved.
#[test]
fn a_long_press_at_an_edge_scrolls_nothing() {
    let (mut harness, tracks, _) = song(View::Arrangement);
    let owner = volume_lane(&mut harness, tracks[0]);
    let area = timeline(&harness);
    let start = 4.0 * BAR - f64::from(area.width() - 10.0) / 24.0 * 960.0;
    controller_mut(&mut harness).undo().unwrap();
    controller_mut(&mut harness)
        .add_automation_point(owner, AutomationTarget::Volume, 24.0 * BAR, 0.8)
        .unwrap();
    set_scroll(&mut harness, start + 20.0 * BAR, 0.0);
    let start = scroll(&harness).0;
    let at = point_place(&harness, owner, (24.0 * BAR, 0.8));
    assert!(area.right() - at.x < 12.0);
    hold(&mut harness, at, at, Modifiers::NONE, 20);
    assert_eq!(scroll(&harness).0, start);
    let near = at + egui::vec2(8.0, 0.0);
    play(
        &mut harness,
        VecDeque::from([vec![Event::PointerMoved(near)]]),
    );
    frames(&mut harness, 6);
    assert!(scroll(&harness).0 > start);
    release(&mut harness, near);
}

/// The tempo lane is above the tracks, and its points keep the tempo.
#[test]
fn a_tempo_point_goes_to_a_far_bar_and_back() {
    let (mut harness, _, _) = song(View::Arrangement);
    let live = controller_mut(&mut harness);
    let tempo = live.settings().tempo;
    live.add_tempo_point(4.0 * BAR, tempo, false).unwrap();
    frames(&mut harness, 3);
    let undo = depth(&harness);
    let area = timeline(&harness);
    // The lane is 54 points high, with one tempo in its middle.
    let y = area.top() - 27.0;
    let place = |h: &Window| {
        let point = controller(h).project().song().tempo[0];
        (point.tick, point.tempo)
    };
    let x_at = |h: &Window, tick: f64| {
        area.left() + ((tick - scroll(h).0) / 960.0) as f32 * h.state().arrangement.view.zoom
    };
    let from = Pos2::new(x_at(&harness, 4.0 * BAR), y);
    let right = Pos2::new(area.right() - 1.0, y);
    hold(&mut harness, from, right, Modifiers::NONE, 20);
    assert!(scroll(&harness).0 > 10.0 * BAR);
    let expected = tick_at(&harness, right.x);
    release(&mut harness, right);
    let (tick, bpm) = place(&harness);
    assert!((tick - expected).abs() <= 480.0, "{tick} {expected}");
    assert!((bpm - tempo).abs() < 0.2, "{bpm}");
    assert_eq!(depth(&harness), undo + 1);

    let from = Pos2::new(x_at(&harness, tick), y);
    let left = Pos2::new(area.left() - 20.0, y);
    hold(&mut harness, from, left, Modifiers::NONE, 40);
    release(&mut harness, left);
    assert_eq!((scroll(&harness).0, place(&harness).0), (0.0, 0.0));
}

#[test]
fn a_locator_goes_to_a_far_bar_and_back() {
    let (mut harness, _, _) = song(View::Arrangement);
    controller_mut(&mut harness).add_locator(4.0 * BAR, "Drop");
    frames(&mut harness, 3);
    let undo = depth(&harness);
    let tick = |h: &Window| controller(h).project().song().locators[0].tick;
    let flag = |h: &Window| {
        let section = &controller(h).sections()[0];
        assert!(section.start == tick(h) && section.name == "Drop");
        h.state().arrangement.section_rect(section).left_bottom() + egui::vec2(6.0, 7.0)
    };
    let from = flag(&harness);
    let area = timeline(&harness);
    let right = Pos2::new(area.right() + 9.0, from.y);
    hold(&mut harness, from, right, Modifiers::NONE, 20);
    assert!(scroll(&harness).0 > 10.0 * BAR);
    let expected = tick_at(&harness, area.right());
    release(&mut harness, right);
    let new = tick(&harness);
    assert!((new - expected).abs() <= 480.0, "{new} {expected}");
    assert_eq!(depth(&harness), undo + 1);

    let from = flag(&harness);
    let left = Pos2::new(area.left(), from.y);
    hold(&mut harness, from, left, Modifiers::NONE, 40);
    release(&mut harness, left);
    assert_eq!((scroll(&harness).0, tick(&harness)), (0.0, 0.0));
}

/// The section bar is above the ruler. Escape cancels the move of a section.
#[test]
fn a_section_goes_to_a_far_place() {
    let (mut harness, _, _) = song(View::Arrangement);
    let live = controller_mut(&mut harness);
    for (bar, name) in [(0.0, "A"), (8.0, "B"), (60.0, "C"), (70.0, "D")] {
        live.add_locator(bar * BAR, name);
    }
    frames(&mut harness, 3);
    let names = |h: &Window| -> String {
        let sections = controller(h).sections();
        sections.iter().map(|s| s.name.as_str()).collect()
    };
    let block = |h: &Window, index: usize| {
        let section = &controller(h).sections()[index];
        let rect = h.state().arrangement.section_rect(section);
        rect.left_center() + egui::vec2(20.0, 0.0)
    };
    let area = timeline(&harness);
    let undo = depth(&harness);
    let from = block(&harness, 0);
    let right = Pos2::new(area.right() - 1.0, from.y);
    let until = |h: &mut Window, right: Pos2| {
        wait_for(h, "bar 60", |h| tick_at(h, right.x) > 58.0 * BAR);
    };
    hold(&mut harness, from, right, Modifiers::NONE, 0);
    until(&mut harness, right);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    let time = scroll(&harness).0;
    frames(&mut harness, HOLD);
    assert_eq!(scroll(&harness).0, time);
    release(&mut harness, right);
    assert_eq!((names(&harness).as_str(), depth(&harness)), ("ABCD", undo));

    set_scroll(&mut harness, 0.0, 0.0);
    hold(&mut harness, from, right, Modifiers::NONE, 0);
    until(&mut harness, right);
    release(&mut harness, right);
    assert_eq!(
        (names(&harness).as_str(), depth(&harness)),
        ("BACD", undo + 1)
    );
}

/// A drag over a take lane keeps its start in the song.
#[test]
fn a_range_of_a_take_goes_past_the_view() {
    let (mut harness, tracks, [clip, _]) = song(View::Arrangement);
    let live = controller_mut(&mut harness);
    live.set_clip_loop(clip, Some(BAR)).unwrap();
    live.trim_clip_end(clip, 40.0 * BAR).unwrap();
    live.add_take_for_tests(tracks[0]);
    live.delete_clip(clip).unwrap();
    frames(&mut harness, 3);
    let undo = depth(&harness);
    let area = timeline(&harness);
    let row = harness.state().arrangement.row_rect(tracks[0]).unwrap();
    // The take lane is under the clip row.
    let y = row.bottom() + 11.0;
    let from = Pos2::new(area.left() + 6.0 * 96.0, y);
    let right = Pos2::new(area.right() + 5.0, y);
    hold(&mut harness, from, right, Modifiers::NONE, 6);
    assert!(scroll(&harness).0 > 6.0 * BAR);
    let expected = tick_at(&harness, area.right());
    release(&mut harness, right);
    let new = &controller(&harness)
        .project()
        .track(tracks[0])
        .unwrap()
        .clips;
    let end = new[0].end(controller(&harness).settings().tempo);
    assert_eq!((new.len(), new[0].start()), (1, 6.0 * BAR));
    assert!((end - expected).abs() <= 480.0, "{end} {expected}");
    assert_eq!(depth(&harness), undo + 1);
}
