//! Window tests of the input of the piano roll: the step input while the mouse works, the
//! edge of the lane, Escape during a press, and who gets a click where two places overlap
//! (phase 209).

use sounder_core::midi::MidiEvent;
use sounder_model::Note;

use super::edge_scroll::{BAR, hold, release};
use super::edge_scroll_notes::{area, at, roll};
use super::mixer::Window;
use super::*;

/// The ticks of a step of the "Auto" grid in the view of [`roll`]: 1/16.
const STEP: f64 = 240.0;

/// The start, the length and the pitch of each note.
fn shapes(harness: &Window, clip: ClipRef) -> Vec<(f64, f64, u8)> {
    let midi = controller(harness).midi_clip(clip).unwrap().1;
    let notes = midi.notes().iter();
    notes.map(|n| (n.start, n.length, n.pitch)).collect()
}

fn depth(harness: &Window) -> usize {
    controller(harness).history_depth()
}

fn selected(harness: &Window) -> Vec<u8> {
    let notes = harness.state().editor.selected().iter();
    notes.map(|n| n.pitch).collect()
}

/// Press the key of `pitch` on the MIDI keyboard (`true`) or release it, and show the frame.
fn midi_key(harness: &mut Window, track: TrackId, pitch: u8, down: bool) {
    let event = if down {
        MidiEvent::NoteOn {
            pitch,
            velocity: 90,
        }
    } else {
        MidiEvent::note_off(pitch)
    };
    controller_mut(harness).play_step_for_tests(track, event);
    frames(harness, 1);
}

/// Play the chord `pitches`: all keys go down, then up.
fn chord(harness: &mut Window, track: TrackId, pitches: &[u8]) {
    for down in [true, false] {
        for &pitch in pitches {
            midi_key(harness, track, pitch, down);
        }
    }
}

/// Click at `pos` and wait: the next click is not the second one of a double-click.
fn single_click(harness: &mut Window, pos: Pos2) {
    click_at(harness, pos, Modifiers::NONE);
    frames(harness, 4);
}

/// Chords go in at the marker while the pen draws a note and while a drag selects a box. The
/// mouse and the keyboard both make their notes. A key that is down keeps its chord open.
#[test]
fn the_step_input_goes_on_while_the_mouse_works() {
    let (mut harness, track, clip) = roll(&[]);
    click_exact(&mut harness, "Step");
    frames(&mut harness, 2);
    let undo = depth(&harness);

    // The pen: the note goes in at the release, the chord before it.
    let from = at(&harness, 8.0 * STEP + 10.0, 60);
    let to = at(&harness, 12.0 * STEP - 10.0, 60);
    hold(&mut harness, from, to, Modifiers::NONE, 1);
    chord(&mut harness, track, &[62, 65]);
    let first = [(0.0, STEP, 62), (0.0, STEP, 65)];
    assert_eq!(shapes(&harness, clip), first);
    midi_key(&mut harness, track, 64, true);
    release(&mut harness, to);
    let drawn = (8.0 * STEP, 4.0 * STEP, 60);
    assert_eq!(shapes(&harness, clip), [first[0], first[1], drawn]);
    assert_eq!(selected(&harness), [60]);

    // The key of the second chord is still down. The new length is the length of the pen.
    midi_key(&mut harness, track, 64, false);
    let second = (STEP, 4.0 * STEP, 64);
    assert_eq!(shapes(&harness, clip), [first[0], first[1], second, drawn]);
    assert_eq!(depth(&harness), undo + 3);

    // A box: the chord goes in under it, the drop selects the notes of the box.
    let (a, b) = (at(&harness, 7.5 * STEP, 60), at(&harness, 9.0 * STEP, 58));
    hold(&mut harness, a, b, Modifiers::SHIFT, 1);
    chord(&mut harness, track, &[67]);
    let up = |modifiers| Event::PointerButton {
        pos: b,
        button: PointerButton::Primary,
        pressed: false,
        modifiers,
    };
    play(&mut harness, VecDeque::from([vec![up(Modifiers::SHIFT)]]));
    // Shift adds the box to the selected chord.
    assert_eq!(selected(&harness), [67, 60]);
    assert_eq!(depth(&harness), undo + 4);
    let free = vec![Event::ModifiersChanged(Modifiers::NONE)];
    play(&mut harness, VecDeque::from([free]));

    // The keys of the step input: a rest, back, and back with a removal. The marker is
    // after the third chord, the step of this chord has the note of the pen too.
    let notes = shapes(&harness, clip);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowLeft, Modifiers::NONE);
    assert_eq!(shapes(&harness, clip), notes);
    press_key(&mut harness, Key::Backspace, Modifiers::NONE);
    let left = shapes(&harness, clip);
    assert_eq!(left, [first[0], first[1], second]);
}

/// The transport plays: the keys make no notes, and a chord that is open goes away.
#[test]
fn the_step_input_waits_while_the_song_plays() {
    let (mut harness, track, clip) = roll(&[]);
    click_exact(&mut harness, "Step");
    frames(&mut harness, 2);
    midi_key(&mut harness, track, 60, true);
    controller_mut(&mut harness).set_playing_for_tests(true);
    frames(&mut harness, 1);
    midi_key(&mut harness, track, 60, false);
    chord(&mut harness, track, &[64]);
    controller_mut(&mut harness).set_playing_for_tests(false);
    frames(&mut harness, 2);
    assert_eq!(shapes(&harness, clip), []);
    chord(&mut harness, track, &[65]);
    assert_eq!(shapes(&harness, clip), [(0.0, STEP, 65)]);
}

/// The edge over the lane: the notes get smaller during the drag, the setting changes at the
/// release, and the height has its limits.
#[test]
fn a_drag_of_the_edge_changes_the_height_of_the_lane() {
    let (mut harness, _, clip) = roll(&[(0.0, BAR, 60)]);
    // The large area: the lane takes at most half of the room.
    click_exact(&mut harness, "L");
    frames(&mut harness, 4);
    let saved = |h: &Window| h.state().settings.saved().lane_height;
    let undo = depth(&harness);
    let edge = |h: &Window| area(h).center_bottom() + Vec2::new(0.0, 2.5);
    let (old, height, from) = (area(&harness), saved(&harness), edge(&harness));
    assert_eq!(height, crate::settings::DEFAULT_LANE_HEIGHT);

    let to = from - Vec2::new(0.0, 30.0);
    hold(&mut harness, from, to, Modifiers::NONE, 1);
    let bottom = area(&harness).bottom();
    assert!((old.bottom() - bottom - 30.0).abs() < 0.5, "{bottom}");
    assert_eq!(saved(&harness), height, "the drag is not at its end");
    release(&mut harness, to);
    assert!((saved(&harness) - height - 30.0).abs() < 0.5);
    assert_eq!(area(&harness).bottom(), bottom);
    assert_eq!(area(&harness).top(), old.top());

    // The keys have the same edge, and the lane stops at its smallest height.
    let keys = Pos2::new(area(&harness).left() - 20.0, edge(&harness).y);
    let down = keys + Vec2::new(0.0, 200.0);
    hold(&mut harness, keys, down, Modifiers::NONE, 1);
    release(&mut harness, down);
    assert_eq!(saved(&harness), 56.0);
    let up = edge(&harness) - Vec2::new(0.0, 400.0);
    let from = edge(&harness);
    hold(&mut harness, from, up, Modifiers::NONE, 1);
    release(&mut harness, up);
    assert_eq!(saved(&harness), 240.0);
    assert_eq!(shapes(&harness, clip), [(0.0, BAR, 60)]);
    assert_eq!(depth(&harness), undo);
}

/// Press Escape during a drag from `from` to `to`, then move on and release the button.
fn cancel(harness: &mut Window, from: Pos2, to: Pos2, modifiers: Modifiers) {
    hold(harness, from, to, modifiers, 1);
    let escape = Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let near = to + Vec2::new(14.0, 14.0);
    let events = [
        vec![Event::ModifiersChanged(Modifiers::NONE), escape],
        vec![Event::PointerMoved(near)],
        vec![Event::PointerMoved(to)],
    ];
    play(harness, VecDeque::from(events));
    release(harness, to);
}

/// Escape between the press and the release ends a box, a copy, and the notes of the Draw
/// mode. The rest of the press does nothing, and the next press works.
#[test]
fn escape_ends_each_work_of_a_press() {
    let old = [(0.0, 960.0, 60), (BAR, 960.0, 62)];
    let (mut harness, _, clip) = roll(&old);
    let undo = depth(&harness);
    let first = at(&harness, 480.0, 60);
    single_click(&mut harness, first);
    assert_eq!(selected(&harness), [60]);

    // A box over the second note, and a copy of the first one. The selection stays.
    let (a, b) = (at(&harness, 0.8 * BAR, 63), at(&harness, 1.1 * BAR, 61));
    cancel(&mut harness, a, b, Modifiers::SHIFT);
    assert_eq!(selected(&harness), [60]);
    let far = at(&harness, 2.0 * BAR, 61);
    cancel(&mut harness, first, far, Modifiers::COMMAND);
    // Notes on the steps, and one long note.
    click_exact(&mut harness, "✏ Draw");
    let (from, to) = (at(&harness, 1.5 * BAR, 59), at(&harness, 2.5 * BAR, 59));
    for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
        cancel(&mut harness, from, to, modifiers);
    }
    assert_eq!(
        (shapes(&harness, clip), depth(&harness)),
        (old.into(), undo)
    );
    assert_eq!(selected(&harness), [60]);

    // The next press works at once, and Escape without a press clears the selection.
    drag(&mut harness, from, to);
    assert_eq!(depth(&harness), undo + 1);
    assert!(selected(&harness).len() > 2);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    assert_eq!(selected(&harness), [0; 0]);
}

/// A later note is over an earlier one. A note is over the grey note of another clip, also
/// at its ends.
#[test]
fn the_note_on_top_gets_the_click() {
    let long = (0.0, 1920.0, 60);
    let short = (960.0, 960.0, 60);
    let (mut harness, _, clip) = roll(&[long, short]);
    let starts = |h: &Window| -> Vec<f64> {
        let notes = h.state().editor.selected().iter();
        notes.map(|n| n.start).collect()
    };
    let shared = at(&harness, 1440.0, 60);
    single_click(&mut harness, shared);
    assert_eq!(starts(&harness), [960.0]);
    let free = at(&harness, 480.0, 60);
    single_click(&mut harness, free);
    assert_eq!(starts(&harness), [0.0]);

    let live = controller_mut(&mut harness);
    let other = live.add_track(NewTrack::Midi(None), None).unwrap();
    let ghost = live.insert_timeline_midi_clip(other, 0.0, 2.0 * BAR);
    let ghost = ClipRef::Timeline(ghost.unwrap());
    let grey = vec![Note::new(0.0, BAR, 60, 100), Note::new(0.0, BAR, 62, 100)];
    live.set_notes(ghost, grey, "Notes").unwrap();
    frames(&mut harness, 2);
    // A new track shows its devices.
    harness.state_mut().show_detail(DetailTab::Clip);
    frames(&mut harness, 3);
    // The clips of the other tracks show: a click on a grey note next to the notes opens its
    // clip, a click where a note is over it selects the note.
    let menu = *rects_of(&harness, "…").last().expect("the menu");
    single_click(&mut harness, menu.center());
    click_exact(&mut harness, "Clips of other tracks");
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 3);
    for tick in [2.0, 480.0, 1910.0] {
        let place = at(&harness, tick, 60);
        single_click(&mut harness, place);
        assert_eq!(harness.state().editor.clip(), Some(clip), "{tick}");
        assert_eq!(starts(&harness).len(), 1, "{tick}");
    }
    let grey = at(&harness, 480.0, 62);
    single_click(&mut harness, grey);
    assert_eq!(harness.state().editor.clip(), Some(ghost));
}

/// The end of a note is over the start of the next one with the same pitch: the later note
/// gets the press at its own start. A short note has only the zone of its length.
#[test]
fn the_zones_at_the_ends_of_notes_change_one_note() {
    let notes = [(0.0, 960.0, 60), (960.0, 960.0, 60), (2.0 * BAR, STEP, 60)];
    let (mut harness, _, clip) = roll(&notes);
    let border = at(&harness, 960.0, 60);
    let step = Vec2::new(12.0, 0.0);
    // Two points after the border: the start of the second note.
    let right = border + Vec2::new(2.0, 0.0);
    drag(&mut harness, right, right + step);
    let mut want = notes.to_vec();
    want[1] = (960.0 + STEP, 960.0 - STEP, 60);
    assert_eq!(shapes(&harness, clip), want);
    // Two points before it: the end of the first note.
    let left = border - Vec2::new(2.0, 0.0);
    drag(&mut harness, left, left - step);
    want[0].1 = 960.0 - STEP;
    assert_eq!(shapes(&harness, clip), want);
    // 12 points: the left part moves the note, the right part changes its length.
    let short = at(&harness, 2.0 * BAR, 60);
    let start = short + Vec2::new(2.0, 0.0);
    drag(&mut harness, start, start + step);
    want[2].0 += STEP;
    assert_eq!(shapes(&harness, clip), want);
    let end = short + step * 2.0 - Vec2::new(2.0, 0.0);
    drag(&mut harness, end, end + step);
    want[2].1 += STEP;
    assert_eq!(shapes(&harness, clip), want);
}

/// The handles of a short loop overlap: the clip end is over the loop start, and both are
/// over the middle of the brace.
#[test]
fn the_end_of_the_loop_brace_is_over_its_start() {
    let (mut harness, _, clip) = roll(&[]);
    let ClipRef::Timeline(id) = clip else {
        unreachable!()
    };
    let live = controller_mut(&mut harness);
    live.set_clip_loop(id, Some(2.0 * BAR)).unwrap();
    live.set_midi_clip_loop(clip, BAR, BAR + STEP).unwrap();
    frames(&mut harness, 2);
    let range = |h: &Window| {
        let midi = controller(h).midi_clip(clip).unwrap().1;
        (midi.loop_start(), midi.length())
    };
    // The handles have 10 points each, the loop has 12 points.
    let y = area(&harness).top() - 8.0;
    let start = Pos2::new(at(&harness, BAR, 60).x, y);
    let end = Pos2::new(at(&harness, BAR + STEP, 60).x, y);
    let step = Vec2::new(12.0, 0.0);
    let shared = end - Vec2::new(4.0, 0.0);
    drag(&mut harness, shared, shared + step * 4.0);
    assert_eq!(range(&harness), (BAR, BAR + 5.0 * STEP));
    drag(&mut harness, start, start - step);
    assert_eq!(range(&harness), (BAR - STEP, BAR + 5.0 * STEP));
    let middle = start + step * 2.0;
    drag(&mut harness, middle, middle + step * 2.0);
    assert_eq!(range(&harness), (BAR + STEP, BAR + 7.0 * STEP));
}

/// The notes of a chord stay selected after the frame that writes them, and so do the notes that
/// "Quantize" of the toolbar moves.
#[test]
fn new_notes_of_the_editor_stay_selected() {
    let (mut harness, track, clip) =
        roll(&[(8.0 * STEP + 30.0, STEP, 60), (12.0 * STEP, STEP, 60)]);
    let at_note = at(&harness, 8.5 * STEP, 60);
    single_click(&mut harness, at_note);
    assert_eq!(selected(&harness), [60]);
    click_exact(&mut harness, "Quantize");
    frames(&mut harness, 2);
    let moved = shapes(&harness, clip)[0];
    assert_eq!(moved.0, 8.0 * STEP);
    let starts: Vec<f64> = (harness.state().editor.selected().iter())
        .map(|n| n.start)
        .collect();
    assert_eq!(starts, [moved.0]);

    click_exact(&mut harness, "Step");
    frames(&mut harness, 2);
    chord(&mut harness, track, &[62, 65]);
    assert_eq!(selected(&harness), [62, 65]);
}

/// The last key of a chord goes up in the frame of the release of a note drag, and during a
/// drag: both edits stay, each with its undo step, and the drag keeps its note.
#[test]
fn a_chord_and_a_drag_of_a_note_both_stay() {
    for same_frame in [true, false] {
        let (mut harness, track, clip) = roll(&[(8.0 * STEP, 2.0 * STEP, 60)]);
        click_exact(&mut harness, "Step");
        frames(&mut harness, 2);
        let undo = depth(&harness);
        let from = at(&harness, 9.0 * STEP, 60);
        let to = at(&harness, 13.0 * STEP, 62);
        midi_key(&mut harness, track, 72, true);
        hold(&mut harness, from, to, Modifiers::NONE, 1);
        let key_up = MidiEvent::note_off(72);
        controller_mut(&mut harness).play_step_for_tests(track, key_up);
        if !same_frame {
            frames(&mut harness, 2);
        }
        release(&mut harness, to);
        let step = shapes(&harness, clip)[0];
        assert_eq!((step.0, step.2), (0.0, 72), "same frame: {same_frame}");
        assert_eq!(shapes(&harness, clip)[1..], [(12.0 * STEP, 2.0 * STEP, 62)]);
        assert_eq!(selected(&harness), [62]);
        assert_eq!(depth(&harness), undo + 2);
        controller_mut(&mut harness).undo().unwrap();
        let old = (8.0 * STEP, 2.0 * STEP, 60);
        assert_eq!(shapes(&harness, clip), [step, old]);
    }
}
