//! Window tests of the sound of an edit (phase 238): a new step and a new note are silent while
//! the song plays. A pad, the name of a row and a key of the piano roll play at all times.

use super::edge_scroll::BAR;
use super::edge_scroll_notes::{area, at, roll};
use super::mixer::Window;
use super::space::{pad_steps, step_grid, step_window};
use super::*;

/// The ticks of a step: 1/16.
const STEP: f64 = 240.0;

/// Set the play state and forget the commands so far.
fn set_playing(harness: &mut Window, playing: bool) {
    controller_mut(harness).set_playing_for_tests(playing);
    frames(harness, 2);
    controller_mut(harness).sent.clear();
}

/// Give the notes that the window sent to the instruments, and forget them.
fn notes(harness: &mut Window) -> Vec<String> {
    let mut sent = std::mem::take(&mut controller_mut(harness).sent);
    sent.retain(|c| c.starts_with("PadNote") || c.starts_with("TrackNote"));
    sent
}

/// Click at `pos` and wait: the next click is not the second one of a double-click.
fn single_click(harness: &mut Window, pos: Pos2) {
    click_at(harness, pos, Modifiers::NONE);
    frames(harness, 4);
}

#[test]
fn a_new_step_is_silent_while_the_song_plays() {
    let (mut harness, clip, track) = step_window();
    let (left, width, y) = step_grid(&harness, 0, "4 ");
    let cell = |step: usize| Pos2::new(left + (step as f32 + 0.5) * width, y);
    let name = Pos2::new(step_name(&harness).center().x, y);
    let mut want = Vec::new();
    for (playing, first) in [(false, 0), (true, 6)] {
        set_playing(&mut harness, playing);
        let sound = if playing { 0 } else { 2 };
        single_click(&mut harness, cell(first));
        assert_eq!(notes(&mut harness).len(), sound, "a click, {playing}");
        // A drag over the cells paints steps: only the first one sounds.
        drag(&mut harness, cell(first + 2), cell(first + 4));
        frames(&mut harness, 4);
        assert_eq!(notes(&mut harness).len(), sound, "a drag, {playing}");
        want.extend([first, first + 2, first + 3, first + 4]);
        assert_eq!(pad_steps(&harness, clip, track, 3), want);
        single_click(&mut harness, name);
        assert_eq!(notes(&mut harness).len(), 2, "the name, {playing}");
    }
}

/// The rectangle of the name of row 4.
fn step_name(harness: &Window) -> Rect {
    let mut texts = texts_in(harness, harness.state().layout_rects.0).into_iter();
    texts.find(|(t, _)| t.starts_with("4 ")).expect("row 4").1
}

#[test]
fn a_pad_plays_while_the_song_plays() {
    let (mut harness, _, track) = step_window();
    let devices = &mut harness.state_mut().devices;
    devices.show_channel(ChannelTarget::Track(track));
    frames(&mut harness, 4);
    let pad = drums::pad_rect(&harness.ctx, track, 0).expect("the pad shows");
    for playing in [false, true] {
        set_playing(&mut harness, playing);
        single_click(&mut harness, pad.center());
        assert_eq!(notes(&mut harness).len(), 2, "{playing}");
    }
}

#[test]
fn a_note_of_the_piano_roll_is_silent_while_the_song_plays() {
    let (mut harness, _, clip) = roll(&[(0.0, STEP, 60)]);
    let shapes = |h: &Window| -> Vec<(f64, u8)> {
        let midi = controller(h).midi_clip(clip).unwrap().1;
        midi.notes().iter().map(|n| (n.start, n.pitch)).collect()
    };
    for (playing, start) in [(false, 4.0 * STEP), (true, 8.0 * STEP)] {
        set_playing(&mut harness, playing);
        // The pen draws a note.
        let from = at(&harness, start + 10.0, 62);
        let to = at(&harness, start + 2.0 * STEP - 10.0, 62);
        drag(&mut harness, from, to);
        frames(&mut harness, 4);
        assert!(shapes(&harness).contains(&(start, 62)));
        let sound = if playing { 0 } else { 2 };
        assert_eq!(notes(&mut harness).len(), sound, "the pen, {playing}");

        // A move to another pitch plays the old and the new pitch.
        let from = at(&harness, start + STEP, 62);
        let to = at(&harness, start + STEP, 64);
        drag(&mut harness, from, to);
        frames(&mut harness, 4);
        assert!(shapes(&harness).contains(&(start, 64)));
        let sent = notes(&mut harness);
        assert_eq!(sent.is_empty(), playing, "a move: {sent:?}");

        // A press on a note.
        let on = at(&harness, start + STEP, 64);
        single_click(&mut harness, on);
        assert_eq!(notes(&mut harness).len(), sound, "a press, {playing}");

        // A key at the left plays.
        let key = Pos2::new(area(&harness).left() - 20.0, on.y);
        single_click(&mut harness, key);
        let sent = notes(&mut harness);
        assert_eq!(sent.len(), 2, "a key, {playing}: {sent:?}");
        assert!(sent[0].contains(", 64, "), "{sent:?}");
    }
    assert!(shapes(&harness).iter().all(|(start, _)| *start < BAR));
}
