//! Window tests of the drags whose widget goes away before the release (phase 246): the drag ends
//! with the button, and the next one starts clean.

use sounder_model::{MAX_TRACK_HEIGHT, Note};

use super::cells::sent;
use super::edge_scroll::{BAR, depth, hold, release, song, timeline};
use super::edge_scroll_notes::{area, at, roll};
use super::mixer::Window;
use super::*;

fn show_view(harness: &mut Window, view: View) {
    harness.state_mut().view = view;
    frames(harness, 3);
}

/// Hold a drag from `from` to `to` in the Arrangement, release it in the Session view and come
/// back.
fn release_elsewhere(harness: &mut Window, from: Pos2, to: Pos2, modifiers: Modifiers) {
    hold(harness, from, to, modifiers, 1);
    show_view(harness, View::Session);
    release(harness, to);
    show_view(harness, View::Arrangement);
}

fn row(harness: &Window, track: TrackId) -> Rect {
    harness.state().arrangement.row_rect(track).unwrap()
}

/// The bottom edge of the header of `track`.
fn row_edge(harness: &Window, track: TrackId) -> Pos2 {
    row(harness, track).left_bottom() + Vec2::new(30.0, -2.0)
}

/// The edge of a row that gets higher than the view leaves the view. The release keeps the height.
/// A drag that ends in another view changes nothing.
#[test]
fn a_drag_of_the_row_height_ends_without_its_edge() {
    let (mut harness, tracks, _) = song(View::Arrangement);
    let bottom = timeline(&harness).bottom();
    let in_view = |h: &Window, id: &TrackId| row(h, *id).bottom() < bottom - 4.0;
    let shown = tracks.iter().rfind(|id| in_view(&harness, id));
    let track = *shown.expect("a row shows");
    let (steps, old) = (depth(&harness), row(&harness, track).height());
    let height = |h: &Window| controller(h).project().track(track).unwrap().height;

    let from = row_edge(&harness, track);
    let far = Pos2::new(from.x, SIZE.y - 5.0);
    release_elsewhere(&mut harness, from, far, Modifiers::NONE);
    assert_eq!((height(&harness), depth(&harness)), (None, steps));
    assert_eq!(row(&harness, track).height(), old);

    hold(&mut harness, from, far, Modifiers::NONE, 2);
    assert!(row(&harness, track).bottom() > bottom, "the edge is away");
    release(&mut harness, far);
    let new = height(&harness).expect("the release keeps the height");
    let expected = (old + far.y - from.y).min(MAX_TRACK_HEIGHT);
    assert!((new - expected).abs() < 1.0, "{new} {expected}");

    // The next drag changes only its own row.
    let from = row_edge(&harness, tracks[0]);
    let to = from + Vec2::new(0.0, 20.0);
    drag(&mut harness, from, to);
    frames(&mut harness, 2);
    assert_eq!(height(&harness), Some(new));
    let first = controller(&harness).project().track(tracks[0]).unwrap();
    assert!((first.height.unwrap() - old - 20.0).abs() < 1.0);
    assert_eq!(depth(&harness), steps, "a height is no undo step");
}

/// A drag of the loop after a scrub that ended in another view does not scrub.
#[test]
fn a_scrub_ends_in_another_view() {
    let (mut harness, _, _) = song(View::Arrangement);
    let area = timeline(&harness);
    let place = |bar: f32| Pos2::new(area.left() + bar * 96.0, area.top() - 8.0);
    release_elsewhere(&mut harness, place(1.1), place(2.3), Modifiers::SHIFT);
    sent(&mut harness);
    drag(&mut harness, place(3.0), place(5.0));
    frames(&mut harness, 2);
    let commands = sent(&mut harness);
    assert!(!commands.contains("Scrub"), "{commands}");
    assert!(controller(&harness).settings().loop_enabled);
}

/// A click on the overview after a drag that ended in another view keeps the zoom.
#[test]
fn a_drag_of_the_overview_ends_in_another_view() {
    let (mut harness, _, _) = song(View::Arrangement);
    let (strip, _) = harness.state().arrangement.overview_state();
    let from = strip.left_center() + Vec2::new(1.0, 0.0);
    let to = from + Vec2::new(12.0, 0.0);
    release_elsewhere(&mut harness, from, to, Modifiers::NONE);
    let zoom = harness.state().arrangement.view.zoom;
    let at = strip.left_center() + Vec2::new(strip.width() * 0.6, 0.0);
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(harness.state().arrangement.view.zoom, zoom);
    assert!(harness.state().arrangement.overview_state().1 > 0.0);
}

/// The lane under the notes has its old height after a drag that ended on the "Devices" tab.
#[test]
fn a_drag_of_the_lane_edge_ends_with_the_editor() {
    let (mut harness, _, _) = roll(&[(0.0, BAR, 60)]);
    click_exact(&mut harness, "L");
    frames(&mut harness, 4);
    let saved = |h: &Window| h.state().settings.saved().lane_height;
    let (old, height) = (area(&harness), saved(&harness));
    let from = old.center_bottom() + Vec2::new(0.0, 2.5);
    let to = from - Vec2::new(0.0, 30.0);
    hold(&mut harness, from, to, Modifiers::NONE, 1);
    harness.state_mut().show_detail(DetailTab::Devices);
    frames(&mut harness, 2);
    release(&mut harness, to);
    harness.state_mut().show_detail(DetailTab::Clip);
    frames(&mut harness, 3);
    assert_eq!((area(&harness), saved(&harness)), (old, height));
    drag(&mut harness, from, from - Vec2::new(0.0, 10.0));
    frames(&mut harness, 2);
    assert!((saved(&harness) - height - 10.0).abs() < 0.5);
}

/// Add a second clip of two bars with one note on the track.
fn second_clip(harness: &mut Window, track: TrackId) -> ClipRef {
    let live = controller_mut(harness);
    let id = live.insert_timeline_midi_clip(track, 40.0 * BAR, 2.0 * BAR);
    let clip = ClipRef::Timeline(id.unwrap());
    let note = Note::new(0.0, 960.0, 64, 100);
    live.set_notes(clip, vec![note], "Notes").unwrap();
    clip
}

/// The length, the loop start and the notes (start and pitch) of a clip.
fn content(harness: &Window, clip: ClipRef) -> (f64, f64, Vec<(f64, u8)>) {
    let midi = controller(harness).midi_clip(clip).unwrap().1;
    let notes = midi.notes().iter().map(|n| (n.start, n.pitch));
    (midi.length(), midi.loop_start(), notes.collect())
}

/// Another clip opens during a drag of a brace end, of the full brace and of a note: the drag
/// changes no clip. The next drag works.
#[test]
fn a_drag_in_the_editor_ends_with_its_clip() {
    let (mut harness, track, clip) = roll(&[(0.0, 960.0, 60)]);
    let length = 2.0 * BAR;
    controller_mut(&mut harness)
        .set_midi_clip_length(clip, length)
        .unwrap();
    let other = second_clip(&mut harness, track);
    frames(&mut harness, 3);
    let ruler = |h: &Window, tick: f64| Pos2::new(at(h, tick, 60).x, area(h).top() - 5.0);
    let steps = depth(&harness);
    let old = [content(&harness, clip), content(&harness, other)];
    let end = ruler(&harness, length);
    let middle = ruler(&harness, BAR);
    let note = at(&harness, 480.0, 60);
    let way = Vec2::new(-48.0, 0.0);
    for (from, to) in [(end, end + way), (middle, middle - way), (note, note - way)] {
        harness.state_mut().editor.open(clip);
        frames(&mut harness, 3);
        hold(&mut harness, from, to, Modifiers::NONE, 1);
        harness.state_mut().editor.open(other);
        frames(&mut harness, 2);
        play(
            &mut harness,
            VecDeque::from([vec![Event::PointerMoved(to + Vec2::new(-40.0, 0.0))]]),
        );
        release(&mut harness, to);
        let now = [content(&harness, clip), content(&harness, other)];
        assert_eq!((&now, depth(&harness)), (&old, steps), "{from:?}");
    }
    harness.state_mut().editor.open(clip);
    frames(&mut harness, 3);
    drag(&mut harness, note, note - way);
    frames(&mut harness, 2);
    assert_eq!(content(&harness, clip).2, [(960.0, 60)]);
    drag(&mut harness, end, end + way);
    frames(&mut harness, 2);
    assert_eq!(content(&harness, clip).0, length - 960.0);
    assert_eq!(depth(&harness), steps + 2);
}

/// An agent removes the note that a drag moves: the release makes no undo step, and no other
/// note moves later.
#[test]
fn a_drag_of_a_removed_note_does_nothing() {
    let (mut harness, _, clip) = roll(&[(0.0, 960.0, 60), (BAR, 960.0, 62)]);
    let from = at(&harness, 480.0, 60);
    let to = from + Vec2::new(96.0, 0.0);
    hold(&mut harness, from, to, Modifiers::NONE, 1);
    let left = vec![Note::new(BAR, 960.0, 62, 100)];
    controller_mut(&mut harness)
        .set_notes(clip, left, "Agent")
        .unwrap();
    frames(&mut harness, 2);
    let steps = depth(&harness);
    release(&mut harness, to);
    assert_eq!(content(&harness, clip).2, [(BAR, 62)]);
    assert_eq!(depth(&harness), steps);
    click_at(&mut harness, to, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(content(&harness, clip).2, [(BAR, 62)]);
}
