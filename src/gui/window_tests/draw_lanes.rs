//! Window tests of the freehand draw in the controller lane and in an automation lane (phase 190).

use sounder_core::midi::{ControlKind, ControlPoint};
use sounder_model::AutomationOwner;

use super::edge_scroll::{BAR, HOLD, depth, points, release, song, timeline, volume_lane};
use super::edge_scroll_notes::{area, at, roll, set_view, tick_at, time};
use super::mixer::Window;
use super::*;

/// The grid step of the piano roll in the tests: a thirty-second note.
const STEP: f64 = 120.0;

/// Move the pointer with the button down over `places`, one frame each. The first place
/// gets the press.
fn draw(harness: &mut Window, places: &[Pos2]) {
    let press = Event::PointerButton {
        pos: places[0],
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    };
    let moves = places[1..].iter().map(|at| vec![Event::PointerMoved(*at)]);
    let start = [vec![Event::PointerMoved(places[0])], vec![press]];
    play(harness, start.into_iter().chain(moves).collect());
}

/// Open a clip whose pitch bend lane has `old` values. Give the window, the clip and the
/// place of a tick in the lane, `down` points under its top.
fn bend_lane(old: &[(f64, u16)]) -> (Window, ClipRef) {
    let (mut harness, _, clip) = roll(&[]);
    let kind = ControlKind::PitchBend;
    let values = old
        .iter()
        .map(|&(tick, value)| ControlPoint { tick, kind, value });
    controller_mut(&mut harness)
        .set_controls(clip, values.collect(), "Bend")
        .unwrap();
    frames(&mut harness, 2);
    click_exact(&mut harness, "Bend");
    // 96 points for a quarter note: a grid step has 12 points.
    harness.state_mut().editor.set_time_view((96.0, 0.0));
    frames(&mut harness, 3);
    (harness, clip)
}

/// The place in the middle of the grid step `step`, `down` points under the notes.
fn lane_place(harness: &Window, step: usize, down: f32) -> Pos2 {
    let x = at(harness, (step as f64 + 0.5) * STEP, 60).x;
    Pos2::new(x, area(harness).bottom() + down)
}

/// The values of the lane as (tick, value).
fn values(harness: &Window, clip: ClipRef) -> Vec<(f64, u16)> {
    let midi = controller(harness).midi_clip(clip).unwrap().1;
    let controls = midi.controls().iter();
    controls.map(|c| (c.tick, c.value)).collect()
}

/// RP-21: each step of a draw stays, a quick move leaves no gap and no old value.
#[test]
fn a_draw_in_the_controller_lane_keeps_each_value() {
    let old = [
        (0.0, 100),
        (3.3 * STEP, 200),
        (6.0 * STEP, 300),
        (40.0 * STEP, 400),
    ];
    let (mut harness, clip) = bend_lane(&old);
    let undo = depth(&harness);
    // Slow steps down, then a jump of five steps up.
    let mut places: Vec<Pos2> = (1..=5)
        .map(|n| lane_place(&harness, n, 15.0 + 5.0 * n as f32))
        .collect();
    places.push(lane_place(&harness, 10, 20.0));
    draw(&mut harness, &places);
    release(&mut harness, places[5]);
    let new = values(&harness, clip);
    let ticks: Vec<f64> = new.iter().map(|p| p.0 / STEP).collect();
    let expected = [0., 1., 2., 3., 4., 5., 6., 7., 8., 9., 10., 40.];
    assert_eq!(ticks, expected, "{new:?}");
    assert_eq!((new[0], new[11]), (old[0], old[3]));
    assert!(new[1..=5].is_sorted_by(|a, b| a.1 > b.1), "{new:?}");
    assert!(new[5..=10].is_sorted_by(|a, b| a.1 < b.1), "{new:?}");
    assert_eq!(depth(&harness), undo + 1);
    controller_mut(&mut harness).undo().unwrap();
    assert_eq!(values(&harness, clip), old);
}

/// RP-21: a draw back over the same place gives new values, also with a quick move.
#[test]
fn a_draw_back_replaces_the_values() {
    let (mut harness, clip) = bend_lane(&[]);
    let places = [(4, 20.0), (6, 20.0), (8, 20.0), (3, 40.0), (2, 40.0)]
        .map(|(step, down)| lane_place(&harness, step, down));
    draw(&mut harness, &places);
    release(&mut harness, places[4]);
    let new = values(&harness, clip);
    let ticks: Vec<f64> = new.iter().map(|p| p.0 / STEP).collect();
    assert_eq!(ticks, [2., 3., 4., 5., 6., 7., 8.]);
    assert_eq!(new[0].1, new[1].1);
    assert!(new[1..].is_sorted_by(|a, b| a.1 < b.1), "{new:?}");
}

/// Escape cancels a draw, and the rest of the press does nothing.
#[test]
fn escape_cancels_a_draw_in_the_controller_lane() {
    let old = [(2.0 * STEP, 100)];
    let (mut harness, clip) = bend_lane(&old);
    let undo = depth(&harness);
    let places = [1, 3, 5].map(|step| lane_place(&harness, step, 30.0));
    draw(&mut harness, &places);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    let last = lane_place(&harness, 9, 30.0);
    play(
        &mut harness,
        VecDeque::from([vec![Event::PointerMoved(last)]]),
    );
    release(&mut harness, last);
    assert_eq!(
        (values(&harness, clip), depth(&harness)),
        (old.to_vec(), undo)
    );
}

/// A draw that scrolls the view has a value on each step to the edge.
#[test]
fn a_draw_past_the_view_has_no_gap() {
    let (mut harness, clip) = bend_lane(&[]);
    set_view(&mut harness, 0.0);
    let from = Pos2::new(
        at(&harness, BAR + 0.5 * STEP, 60).x,
        area(&harness).bottom() + 30.0,
    );
    let right = Pos2::new(area(&harness).right() + 5.0, from.y);
    draw(&mut harness, &[from, right]);
    frames(&mut harness, HOLD);
    assert!(time(&harness) > 2.0 * BAR);
    let end = tick_at(&harness, area(&harness).right());
    release(&mut harness, right);
    let new = values(&harness, clip);
    assert_eq!(new[0].0, BAR);
    // The grid at this zoom has sixteenth notes.
    let step = 2.0 * STEP;
    assert!(new.windows(2).all(|w| w[1].0 - w[0].0 == step), "{new:?}");
    assert!((new.last().unwrap().0 - end).abs() <= step);
    assert!(new.iter().all(|p| p.1 == new[0].1), "a flat line");
}

/// The freehand draw of an automation lane: a quick way back leaves no value of the way there.
#[test]
fn a_draw_in_an_automation_lane_keeps_no_old_value() {
    let (mut harness, tracks, _) = song(View::Arrangement);
    let owner: AutomationOwner = volume_lane(&mut harness, tracks[0]);
    harness.state_mut().arrangement.lanes.draw = true;
    frames(&mut harness, 2);
    let lane = harness.state().arrangement.lane_rect(tracks[0], 0).unwrap();
    let left = timeline(&harness).left();
    let place = |bar: f32, down: f32| Pos2::new(left + bar * 96.0, lane.top() + down);
    let (high, low) = (8.0, lane.height() - 8.0);
    // Bars 3, 4, 5 and 6 high, then one move to bar 2.
    let places = [
        place(2.9, high),
        place(3.0, high),
        place(4.0, high),
        place(5.0, high),
        place(6.0, high),
        place(1.0, low),
    ];
    draw(&mut harness, &places);
    release(&mut harness, places[5]);
    let new = points(&harness, owner);
    let ticks: Vec<f64> = new.iter().map(|p| p.0 / BAR).collect();
    assert_eq!(ticks, [1.0, 6.0], "{new:?}");
    assert!(new[0].1 < new[1].1);
}

/// A quick move after the press loses no part of the draw: it starts at the press.
#[test]
fn a_draw_in_an_automation_lane_starts_at_the_press() {
    let (mut harness, tracks, _) = song(View::Arrangement);
    let owner = volume_lane(&mut harness, tracks[0]);
    harness.state_mut().arrangement.lanes.draw = true;
    frames(&mut harness, 2);
    let lane = harness.state().arrangement.lane_rect(tracks[0], 0).unwrap();
    let left = timeline(&harness).left();
    let place = |bar: f32| Pos2::new(left + bar * 96.0, lane.center().y);
    draw(&mut harness, &[place(1.0), place(6.0)]);
    release(&mut harness, place(6.0));
    let new = points(&harness, owner);
    assert_eq!(new.first().map(|p| p.0 / BAR), Some(1.0), "{new:?}");
    assert_eq!(new.last().map(|p| p.0 / BAR), Some(6.0), "{new:?}");
}
