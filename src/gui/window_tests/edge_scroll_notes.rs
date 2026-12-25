//! Window tests of the scroll at the edge of the piano roll during a drag (phase 183).

use sounder_core::midi::{ControlKind, ControlPoint};
use sounder_model::{AutomationOwner, AutomationTarget, Note};

use super::edge_scroll::{BAR, HOLD, hold, release};
use super::mixer::Window;
use super::*;
use crate::controller::NewTrack;

/// The length of the clip in bars.
const BARS: f64 = 32.0;

/// Open a clip of 32 bars with `notes` (start, length, pitch) in the piano roll.
pub(super) fn roll(notes: &[(f64, f64, u8)]) -> (Window, TrackId, ClipRef) {
    let mut live = offline_controller();
    live.stop_autosave();
    let track = live.add_track(NewTrack::Midi(None), None).unwrap();
    let id = live.insert_timeline_midi_clip(track, 0.0, BARS * BAR);
    let clip = ClipRef::Timeline(id.unwrap());
    let notes = notes.iter().map(|&(s, l, p)| Note::new(s, l, p, 100));
    live.set_notes(clip, notes.collect(), "Notes").unwrap();
    let mut saved = crate::settings::Settings::default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut harness = open_window(live, saved, View::Arrangement);
    harness.state_mut().editor.open(clip);
    harness.state_mut().show_detail(DetailTab::Clip);
    frames(&mut harness, 4);
    set_view(&mut harness, 0.0);
    (harness, track, clip)
}

pub(super) fn set_view(harness: &mut Window, scroll: f64) {
    harness.state_mut().editor.set_time_view((48.0, scroll));
    frames(harness, 2);
}

pub(super) fn time(harness: &Window) -> f64 {
    harness.state().editor.time_view().1
}

fn pitch_scroll(harness: &Window) -> f32 {
    harness.state().editor.pitch_view().0
}

pub(super) fn area(harness: &Window) -> Rect {
    harness.state().editor.notes_rect.unwrap()
}

pub(super) fn at(harness: &Window, tick: f64, pitch: u8) -> Pos2 {
    harness.state().editor.note_point(tick, pitch)
}

/// The tick at `x` of the piano roll.
pub(super) fn tick_at(harness: &Window, x: f32) -> f64 {
    time(harness) + f64::from(x - area(harness).left()) / 48.0 * 960.0
}

fn shapes(harness: &Window, clip: ClipRef) -> Vec<(f64, f64, u8)> {
    let midi = controller(harness).midi_clip(clip).unwrap().1;
    let notes = midi.notes().iter();
    notes.map(|n| (n.start, n.length, n.pitch)).collect()
}

fn velocities(harness: &Window, clip: ClipRef) -> Vec<u8> {
    let midi = controller(harness).midi_clip(clip).unwrap().1;
    midi.notes().iter().map(|n| n.velocity).collect()
}

fn depth(harness: &Window) -> usize {
    controller(harness).history_depth()
}

/// The largest difference between a snapped place and the pointer.
const NEAR: f64 = 480.0;

/// Right, left, up and down. The note stays under the pointer, and the scroll ends at the
/// start and the end of the clip and at the last key.
#[test]
fn a_note_goes_to_a_far_bar_and_a_far_key() {
    let (mut harness, _, clip) = roll(&[(BAR, BAR, 60)]);
    let undo = depth(&harness);
    let rect = area(&harness);
    let from = at(&harness, 1.5 * BAR, 60);
    let right = Pos2::new(rect.right() + 30.0, from.y);
    hold(&mut harness, from, right, Modifiers::NONE, 4);
    let (first, keys) = (time(&harness), pitch_scroll(&harness));
    assert!(first > BAR, "{first}");
    let expected = tick_at(&harness, rect.right()) - BAR / 2.0;
    release(&mut harness, right);
    assert_eq!(time(&harness), first, "the drop scrolls nothing");
    let (start, length, pitch) = shapes(&harness, clip)[0];
    assert!((start - expected).abs() <= NEAR, "{start} {expected}");
    assert_eq!((length, pitch, depth(&harness)), (BAR, 60, undo + 1));
    assert_eq!(pitch_scroll(&harness), keys, "a move along the row");

    // The left edge.
    let from = at(&harness, start + BAR / 4.0, 60);
    let left = Pos2::new(rect.left() - 20.0, from.y);
    hold(&mut harness, from, left, Modifiers::NONE, 40);
    assert_eq!(time(&harness), 0.0);
    release(&mut harness, left);
    assert_eq!(shapes(&harness, clip), [(0.0, BAR, 60)]);

    // The lowest key and the highest key: under and over the notes are other widgets.
    let from = at(&harness, BAR / 2.0, 60);
    let bottom = Pos2::new(from.x, rect.bottom() + 40.0);
    hold(&mut harness, from, bottom, Modifiers::NONE, 80);
    let row = harness.state().editor.pitch_view().1;
    let end = 128.0 * row - rect.height();
    assert!((pitch_scroll(&harness) - end).abs() < 0.5);
    release(&mut harness, bottom);
    assert_eq!(shapes(&harness, clip), [(0.0, BAR, 0)]);
    let from = at(&harness, BAR / 2.0, 0);
    let top = Pos2::new(from.x, rect.top() - 30.0);
    hold(&mut harness, from, top, Modifiers::NONE, 80);
    assert_eq!(pitch_scroll(&harness), 0.0);
    release(&mut harness, top);
    assert_eq!(shapes(&harness, clip), [(0.0, BAR, 127)]);
    assert_eq!((time(&harness), depth(&harness)), (0.0, undo + 4));
}

/// Shift keeps one axis of a move: only this axis scrolls.
#[test]
fn shift_scrolls_one_axis() {
    let (mut harness, _, clip) = roll(&[(BAR, BAR, 60)]);
    let corner = area(&harness).right_bottom() - Vec2::new(1.0, 1.0);
    let keys = pitch_scroll(&harness);
    let from = at(&harness, 1.5 * BAR, 60);
    hold(&mut harness, from, corner, Modifiers::SHIFT, 5);
    assert!(time(&harness) > BAR && pitch_scroll(&harness) == keys);
    release(&mut harness, corner);
    assert_eq!(shapes(&harness, clip)[0].2, 60);
}

#[test]
fn a_note_end_and_a_new_note_go_past_the_view() {
    let (mut harness, _, clip) = roll(&[(BAR, BAR, 60)]);
    let undo = depth(&harness);
    let rect = area(&harness);
    let keys = pitch_scroll(&harness);
    let from = at(&harness, 2.0 * BAR, 60) - Vec2::new(2.0, 0.0);
    let corner = rect.right_bottom() - Vec2::new(1.0, 1.0);
    hold(&mut harness, from, corner, Modifiers::NONE, 5);
    let expected = tick_at(&harness, corner.x);
    assert!(time(&harness) > BAR);
    release(&mut harness, corner);
    let (start, length, pitch) = shapes(&harness, clip)[0];
    assert_eq!((start, pitch), (BAR, 60));
    assert!((start + length - expected).abs() <= NEAR);
    assert_eq!(pitch_scroll(&harness), keys, "the key stays");

    // A drag on a free place draws a note to the end of the clip.
    set_view(&mut harness, 0.0);
    let from = at(&harness, BAR, 62);
    let right = Pos2::new(rect.right() - 1.0, from.y);
    hold(&mut harness, from, right, Modifiers::NONE, 60);
    assert!((tick_at(&harness, rect.right()) - BARS * BAR).abs() < 10.0);
    release(&mut harness, right);
    let new = shapes(&harness, clip);
    assert_eq!(new.len(), 2);
    assert!(new.contains(&(BAR, (BARS - 1.0) * BAR, 62)), "{new:?}");
    assert_eq!(depth(&harness), undo + 2);

    // The Draw mode paints notes on the way.
    set_view(&mut harness, 0.0);
    click_exact(&mut harness, "✏ Draw");
    let from = at(&harness, 2.0 * BAR, 64);
    hold(&mut harness, from, right, Modifiers::NONE, HOLD);
    let end = tick_at(&harness, right.x);
    release(&mut harness, right);
    let last = shapes(&harness, clip).into_iter().filter(|n| n.2 == 64);
    let last = last.map(|n| n.0).fold(0.0, f64::max);
    assert!(
        end > 10.0 * BAR && (end - last).abs() <= BAR,
        "{last} {end}"
    );
}

/// The box keeps its first corner in the clip, in both directions.
#[test]
fn a_box_selects_the_notes_that_scrolled_out() {
    let notes = [(BAR, 960.0, 60), (14.0 * BAR, 960.0, 50), (BAR, 960.0, 70)];
    let (mut harness, _, _) = roll(&notes);
    let rect = area(&harness);
    let from = at(&harness, 0.5 * BAR, 62);
    let corner = rect.right_bottom() + Vec2::new(20.0, 20.0);
    hold(&mut harness, from, corner, Modifiers::COMMAND, 20);
    assert!(at(&harness, 2.0 * BAR, 60).x < rect.left());
    release(&mut harness, corner);
    let found: Vec<u8> = (harness.state().editor.selected().iter())
        .map(|n| n.pitch)
        .collect();
    assert_eq!(found, [60, 50]);
}

/// Escape puts the note back, stops the scroll and makes no undo step. A long press and
/// a pointer without a button scroll nothing.
#[test]
fn escape_and_a_long_press_scroll_nothing() {
    let old = [(BAR, BAR, 60)];
    let (mut harness, _, clip) = roll(&old);
    let undo = depth(&harness);
    let from = at(&harness, 1.5 * BAR, 60);
    let right = Pos2::new(area(&harness).right() - 1.0, from.y);
    hover(&mut harness, right);
    frames(&mut harness, HOLD);
    assert_eq!(time(&harness), 0.0);
    hold(&mut harness, from, right, Modifiers::NONE, 5);
    let place = time(&harness);
    assert!(place > 0.0);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, HOLD);
    assert_eq!(time(&harness), place);
    release(&mut harness, right);
    assert_eq!(
        (shapes(&harness, clip), depth(&harness)),
        (old.to_vec(), undo)
    );

    set_view(&mut harness, 0.0);
    hold(&mut harness, right, right, Modifiers::NONE, HOLD);
    assert_eq!(time(&harness), 0.0);
    release(&mut harness, right);
}

/// The lane under the notes: a line of velocities keeps its start in the clip, and the bar
/// of one note has no time to change.
#[test]
fn a_line_of_velocities_goes_past_the_view() {
    let notes: Vec<_> = (0..32).map(|n| (f64::from(n) * BAR, 960.0, 60)).collect();
    let (mut harness, _, clip) = roll(&notes);
    let undo = depth(&harness);
    let rect = area(&harness);
    let y = rect.bottom() + 40.0;
    let right = Pos2::new(rect.right() + 10.0, y);
    let bar = Pos2::new(at(&harness, BAR, 60).x, y);
    hold(&mut harness, bar, right, Modifiers::NONE, HOLD);
    assert_eq!(time(&harness), 0.0);
    release(&mut harness, right);
    assert_eq!(depth(&harness), undo + 1);
    controller_mut(&mut harness).undo().unwrap();

    let from = Pos2::new(at(&harness, 1.5 * BAR, 60).x, y);
    hold(&mut harness, from, right, Modifiers::NONE, 8);
    let end = tick_at(&harness, rect.right());
    assert!(time(&harness) > 2.0 * BAR);
    release(&mut harness, right);
    let new = velocities(&harness, clip);
    let changed: Vec<usize> = (0..32).filter(|n| new[*n] != 100).collect();
    let last = (end / BAR).floor() as usize;
    assert_eq!(changed, (2..=last).collect::<Vec<_>>());
    assert!(changed.iter().all(|n| new[*n] == new[2]), "a flat line");
}

/// A controller value and a point of the clip envelope take the time from the pointer and
/// keep their value.
#[test]
fn a_controller_value_and_an_envelope_point_go_far_and_back() {
    let (mut harness, track, clip) = roll(&[]);
    let bend = ControlPoint {
        tick: BAR,
        kind: ControlKind::PitchBend,
        value: 8192,
    };
    let live = controller_mut(&mut harness);
    live.set_controls(clip, vec![bend], "Bend").unwrap();
    let ClipRef::Timeline(id) = clip else {
        unreachable!()
    };
    let owner = AutomationOwner::Clip(track, id);
    live.add_automation_point(owner, AutomationTarget::Volume, BAR, 0.5)
        .unwrap();
    click_label(&mut harness, "Envelope");
    frames(&mut harness, 3);
    set_view(&mut harness, 0.0);
    let undo = depth(&harness);
    let rect = area(&harness);
    let point = |h: &Window| {
        let lanes = controller(h).project().lanes(owner).unwrap();
        let point = lanes[0].envelope.points()[0];
        (point.tick, point.value)
    };
    // The lane is under the header "Clip envelope" and ends 2 points over the panel.
    let top = rects_of(&harness, "Clip envelope")[0].center().y - 13.0;
    let scale = controller(&harness).target_info(owner.channel(), AutomationTarget::Volume);
    let lane = Rect::from_x_y_ranges(rect.x_range(), top + 28.0..=top + 108.0);
    let y = crate::gui::envelope::y_of(lane, scale.unwrap().scale, 0.5);
    let from = Pos2::new(at(&harness, BAR, 60).x, y);
    let right = Pos2::new(rect.right() - 1.0, y);
    hold(&mut harness, from, right, Modifiers::NONE, 6);
    let expected = tick_at(&harness, right.x);
    release(&mut harness, right);
    let (tick, value) = point(&harness);
    assert!(
        tick > 8.0 * BAR && (tick - expected).abs() <= NEAR,
        "{tick} {expected}"
    );
    // The first move puts the point on the pointer, some points from its middle.
    assert!((value - 0.5).abs() < 0.1, "{value}");
    assert_eq!(depth(&harness), undo + 1);
    set_view(&mut harness, tick - BAR);
    let from = Pos2::new(at(&harness, tick, 60).x, y);
    let left = Pos2::new(rect.left() - 9.0, y);
    hold(&mut harness, from, left, Modifiers::NONE, 40);
    release(&mut harness, left);
    assert_eq!((time(&harness), point(&harness)), (0.0, (0.0, value)));

    click_exact(&mut harness, "Bend");
    frames(&mut harness, 2);
    // The value is in the middle between the notes and the envelopes.
    let y = (rect.bottom() + 5.0 + top) / 2.0;
    let from = Pos2::new(at(&harness, BAR, 60).x, y);
    let right = Pos2::new(rect.right() + 5.0, from.y);
    hold(&mut harness, from, right, Modifiers::NONE, 6);
    let expected = tick_at(&harness, rect.right());
    release(&mut harness, right);
    let midi = controller(&harness).midi_clip(clip).unwrap().1;
    let new = midi.controls()[0];
    assert_eq!(midi.controls().len(), 1);
    assert!(new.tick > 8.0 * BAR && (new.tick - expected).abs() <= NEAR);
    assert!(new.value.abs_diff(8192) < 200, "{new:?}");
}

/// The handle of the clip end makes the clip longer than the view, and the loop brace moves.
#[test]
fn the_loop_brace_goes_past_the_view() {
    let (mut harness, _, clip) = roll(&[]);
    let length = |h: &Window| {
        let midi = controller(h).midi_clip(clip).unwrap().1;
        (midi.loop_start(), midi.length())
    };
    let rect = area(&harness);
    let start = 28.0 * BAR;
    set_view(&mut harness, start);
    let y = rect.top() - 8.0;
    let from = Pos2::new(at(&harness, BARS * BAR, 60).x, y);
    assert!(from.x < rect.right() - 30.0);
    let right = Pos2::new(rect.right() - 1.0, y);
    hold(&mut harness, from, right, Modifiers::NONE, 5);
    let expected = tick_at(&harness, right.x);
    assert!(time(&harness) > start);
    release(&mut harness, right);
    let (_, new) = length(&harness);
    assert!(
        new > 36.0 * BAR && (new - expected).abs() <= NEAR,
        "{new} {expected}"
    );

    // The middle of the brace.
    let from = Pos2::new(rect.center().x, y);
    let grab = tick_at(&harness, from.x);
    hold(&mut harness, from, right, Modifiers::NONE, 5);
    let expected = tick_at(&harness, right.x) - grab;
    release(&mut harness, right);
    let (moved, end) = length(&harness);
    assert!((moved - expected).abs() <= 2.0 * NEAR, "{moved} {expected}");
    assert!((end - new - moved).abs() < 1.0);
}

/// "Follow" waits for a drag, and the drop stays in the view until the play head is there.
#[test]
fn follow_waits_for_a_drag_of_a_note() {
    let (mut harness, _, _) = roll(&[(BAR, BAR, 60)]);
    let play_at = |h: &mut Window, position: f64| {
        controller_mut(h).report_position_for_tests(position);
        frames(h, 1);
    };
    harness.state_mut().arrangement.set_follow(true);
    play_at(&mut harness, 100.0);
    let from = at(&harness, 1.5 * BAR, 60);
    let right = Pos2::new(area(&harness).right() - 1.0, from.y);
    hold(&mut harness, from, right, Modifiers::NONE, 6);
    let place = time(&harness);
    assert!(place > BAR);
    release(&mut harness, right);
    play_at(&mut harness, 200.0);
    assert_eq!(time(&harness), place, "the drop stays in the view");
    play_at(&mut harness, place + BAR);
    assert_eq!(time(&harness), place);
    play_at(&mut harness, 100.0);
    assert_eq!(time(&harness), 0.0, "Follow goes on");
}
