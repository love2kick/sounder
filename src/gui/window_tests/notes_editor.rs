//! Window tests of the notes editor (phase 145): the scroll of the pitches,
//! notes and steps that a drag draws, and the box selection.

use super::cells::{cell, cells_window, click_part};
use super::space::{double_click, pad_steps, step_grid, step_grid_in, step_window, wheel};
use super::*;
use sounder_model::Note;

/// The ticks of a step of 1/16.
const STEP: f64 = 240.0;

/// Make a clip with "+ 4 bars" in the first cell of `track`, as a person does.
fn new_clip(harness: &mut Harness<'static, SounderApp>, track: TrackId) -> ClipRef {
    let at = cell(harness, track, 0);
    hover(harness, at.center());
    click_part(harness, at, "+ 4 bars");
    frames(harness, 3);
    ClipRef::Slot(track, 0)
}

/// Make a window of `size` with a new drum clip (`true`) or a new bass clip in
/// the piano roll of the detail area with the height button `height`.
fn roll_window(
    size: Vec2,
    height: &str,
    drum_clip: bool,
) -> (Harness<'static, SounderApp>, ClipRef, TrackId) {
    let (mut harness, [drums, bass, _]) = cells_window();
    harness.set_size(size);
    frames(&mut harness, 3);
    let track = if drum_clip { drums } else { bass };
    let clip = new_clip(&mut harness, track);
    click_exact(&mut harness, height);
    frames(&mut harness, 3);
    if drum_clip {
        click_exact(&mut harness, "Piano roll");
        frames(&mut harness, 3);
    }
    (harness, clip, track)
}

/// Make a window with a melodic clip of one bar in the Arrangement and its piano roll.
fn timeline_window() -> (Harness<'static, SounderApp>, ClipRef) {
    let (mut harness, [track, _]) = midi_window();
    let id = controller(&harness).project().track(track).unwrap().clips[0].id;
    let clip = ClipRef::Timeline(id);
    harness.state_mut().editor.open(clip);
    harness.state_mut().show_detail(DetailTab::Clip);
    frames(&mut harness, 4);
    (harness, clip)
}

fn notes(harness: &Harness<'static, SounderApp>, clip: ClipRef) -> Vec<Note> {
    let midi = controller(harness).midi_clip(clip).unwrap().1;
    midi.notes().to_vec()
}

/// The start, the length and the pitch of each note.
fn shapes(harness: &Harness<'static, SounderApp>, clip: ClipRef) -> Vec<(f64, f64, u8)> {
    let notes = notes(harness, clip).into_iter();
    notes.map(|n| (n.start, n.length, n.pitch)).collect()
}

fn depth(harness: &Harness<'static, SounderApp>) -> usize {
    controller(harness).history_depth()
}

fn scroll(harness: &Harness<'static, SounderApp>) -> f32 {
    harness.state().editor.pitch_view().0
}

fn roll(harness: &Harness<'static, SounderApp>) -> Rect {
    harness.state().editor.notes_rect.unwrap()
}

fn at(harness: &Harness<'static, SounderApp>, tick: f64, pitch: u8) -> Pos2 {
    harness.state().editor.note_point(tick, pitch)
}

fn drag_with(
    harness: &mut Harness<'static, SounderApp>,
    from: Pos2,
    to: Pos2,
    modifiers: Modifiers,
) {
    play(harness, ui_driver::drag_events(from, to, modifiers));
    frames(harness, 2);
}

fn button(pos: Pos2, pressed: bool) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        },
    ]
}

/// Set the grid to 1/16 with the grid menu.
fn grid_16(harness: &mut Harness<'static, SounderApp>) {
    // A test must not depend on "Auto": the zoom changes with the window.
    let menu = harness.query_all_by(|n| n.value().is_some_and(|v| v.starts_with("Grid ")));
    let menu = menu.map(|n| n.rect()).next().expect("the grid menu");
    click_at(harness, menu.center(), Modifiers::NONE);
    frames(harness, 4);
    let item = *rects_of(harness, "1/16").last().expect("1/16 in the menu");
    click_at(harness, item.center(), Modifiers::NONE);
    frames(harness, 4);
}

/// N-1: in each size of the detail area, the wheel scrolls the pitches over a
/// free place, a note, the keys and the lane, also with the small steps of a touchpad.
#[test]
fn the_wheel_scrolls_the_pitches_in_the_detail_area() {
    for size in [SIZE, Vec2::new(1900.0, 1000.0)] {
        for height in ["S", "M", "L"] {
            for drums in [true, false] {
                let (mut harness, clip, _) = roll_window(size, height, drums);
                let rect = roll(&harness);
                // The pitch in the middle of the view.
                let (top, row) = harness.state().editor.pitch_view();
                let pitch = 127 - ((top + rect.height() / 2.0) / row) as u8;
                let note = Note::new(0.0, 1920.0, pitch, 100);
                controller_mut(&mut harness)
                    .set_notes(clip, vec![note], "Note")
                    .unwrap();
                frames(&mut harness, 2);
                let on_note = at(&harness, 960.0, pitch);
                assert!(rect.contains(on_note), "{height} {drums}");
                for place in [
                    on_note,
                    rect.center() + Vec2::new(200.0, 0.0),
                    Pos2::new(rect.left() - 20.0, rect.center().y),
                    Pos2::new(rect.center().x, rect.bottom() + 25.0),
                ] {
                    let start = scroll(&harness);
                    for delta in [50.0, -50.0, 2.0, -2.0] {
                        let before = scroll(&harness);
                        wheel(&mut harness, place, Vec2::new(0.0, delta));
                        let moved = before - scroll(&harness);
                        assert!((moved - delta).abs() < 0.6, "{height} {place}: {moved}");
                    }
                    assert!((scroll(&harness) - start).abs() < 1.0);
                }
            }
        }
    }
}

/// N-1: Shift, Ctrl, and Ctrl+Shift with the wheel scroll and zoom the time and
/// change the row height, in a clip of the Arrangement too.
#[test]
fn the_wheel_with_modifiers_scrolls_and_zooms() {
    let (mut harness, _) = timeline_window();
    let place = roll(&harness).center();
    let turn = |harness: &mut Harness<'static, SounderApp>, modifiers: Modifiers, y: f32| {
        let events = vec![
            Event::PointerMoved(place),
            Event::ModifiersChanged(modifiers),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, y),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers,
            },
        ];
        play(harness, VecDeque::from([events]));
        frames(harness, 20);
        let end = vec![Event::ModifiersChanged(Modifiers::NONE)];
        play(harness, VecDeque::from([end]));
        let editor = &harness.state().editor;
        (editor.pitch_view(), editor.time_view())
    };
    let ((_, row), (zoom, _)) = turn(&mut harness, Modifiers::NONE, 20.0);
    let ((_, new_row), (wide, _)) = turn(&mut harness, Modifiers::COMMAND, 60.0);
    assert!(wide > zoom && new_row == row, "Ctrl zooms the time");
    let ((pitch, _), (_, time)) = turn(&mut harness, Modifiers::SHIFT, -60.0);
    assert!(time > 0.0, "Shift scrolls the time");
    let both = Modifiers::COMMAND | Modifiers::SHIFT;
    let ((_, high), (same, _)) = turn(&mut harness, both, 60.0);
    assert!(high > row && same == wide, "Ctrl+Shift: the row height");
    assert!(pitch > 0.0);
}

/// N-2: an empty drum clip opens with the pads and their names. In the small
/// area the first pads show, and the scroll reaches the other pads.
#[test]
fn a_new_drum_clip_shows_the_pads_with_their_names() {
    for (size, zoom) in [(SIZE, 1.0), (Vec2::new(1900.0, 1000.0), 1.0), (SIZE, 1.25)] {
        for height in ["S", "M", "L"] {
            let (mut harness, _, _) = roll_window(size, height, true);
            let _ = scale(&mut harness, zoom);
            let names = |h: &Harness<'static, SounderApp>| {
                let rect = roll(h);
                let keys = Rect::from_min_max(
                    Pos2::new(rect.left() - 96.0, rect.top()),
                    rect.left_bottom(),
                );
                let mut found: Vec<usize> = texts_in(h, keys)
                    .iter()
                    .filter(|(_, r)| keys.expand(2.0).contains_rect(*r))
                    .filter_map(|(t, _)| t.split_once(' ')?.0.parse().ok())
                    .collect();
                found.sort_unstable();
                found
            };
            let all: Vec<usize> = (1..=16).collect();
            let shown = names(&harness);
            match height {
                // The size changed after the first view.
                _ if zoom > 1.0 => assert!(shown.len() >= 4, "{height}: {shown:?}"),
                "S" => assert!(shown.starts_with(&[1, 2, 3, 4]), "{shown:?}"),
                _ => assert_eq!(shown, all, "{size} {height}"),
            }
            let keys = roll(&harness).left_center() - Vec2::new(20.0, 0.0);
            wheel(&mut harness, keys, Vec2::new(0.0, -60.0));
            let mut seen = names(&harness);
            for _ in 0..12 {
                wheel(&mut harness, keys, Vec2::new(0.0, 20.0));
                seen.extend(names(&harness));
            }
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen, all, "{size} {height} {zoom}: all pads in reach");
        }
    }
}

fn scale(harness: &mut Harness<'static, SounderApp>, zoom: f32) -> f32 {
    harness.ctx.set_zoom_factor(zoom);
    frames(harness, 5);
    zoom
}

/// N-2: the scroll bar has its place at the right of the notes in each theme. A
/// drag of its handle and a press on its free part scroll. No control moves.
#[test]
fn the_scroll_bar_scrolls_and_moves_no_control() {
    for zoom in [1.0, 1.25] {
        let (mut harness, _, _) = roll_window(SIZE, "M", false);
        scale(&mut harness, zoom);
        for theme in [Theme::Light, Theme::HighContrast, Theme::Dark] {
            settings::apply_theme(&harness.ctx, theme);
            frames(&mut harness, 2);
            let bar = rects_of(&harness, "Scroll the pitches")[0];
            let rect = roll(&harness);
            assert!((bar.left() - rect.right()).abs() < 0.5 && bar.width() >= 14.0);
            assert!((bar.height() - rect.height()).abs() < 0.5);
            let panel = harness.state().layout_rects.1;
            let before = control_rects(&harness, panel);

            // The free part above and below the handle: the ends of the pitches.
            click_at(&mut harness, bar.center_top() + Vec2::Y, Modifiers::NONE);
            frames(&mut harness, 2);
            assert_eq!(scroll(&harness), 0.0);
            let bottom = bar.center_bottom() - Vec2::Y;
            click_at(&mut harness, bottom, Modifiers::NONE);
            frames(&mut harness, 2);
            let row = harness.state().editor.pitch_view().1;
            let end = 128.0 * row - rect.height();
            assert!((scroll(&harness) - end).abs() < 0.5);
            // The handle, up by half of the bar.
            let grab = bar.center_bottom() - Vec2::new(0.0, 10.0);
            drag(
                &mut harness,
                grab,
                grab - Vec2::new(0.0, bar.height() / 2.0),
            );
            frames(&mut harness, 2);
            assert!(scroll(&harness) > 0.0 && scroll(&harness) < end * 0.6);
            assert_same_rects(&harness, panel, &before, "the scroll bar");
        }
    }
}

/// N-2: a drag on the keys scrolls the rows under the pointer. The pressed key
/// sounds one time.
#[test]
fn a_drag_on_the_keys_scrolls_and_keeps_the_key() {
    let (mut harness, _, _) = roll_window(SIZE, "M", true);
    let from = roll(&harness).left_center() - Vec2::new(30.0, 0.0);
    let before = scroll(&harness);
    controller_mut(&mut harness).sent.clear();
    drag(&mut harness, from, from + Vec2::new(0.0, 40.0));
    frames(&mut harness, 2);
    assert!((before - scroll(&harness) - 40.0).abs() < 1.0);
    let sent = &controller(&harness).sent;
    let keys = sent.iter().filter(|c| c.starts_with("TrackNote")).count();
    assert_eq!(keys, 2, "one key goes down and up: {sent:?}");
}

/// N-3: a drag on a free place draws one note from the grid cell of the press to
/// the pointer: one undo step, one graph, and the note sounds.
#[test]
fn a_drag_draws_a_note_with_its_length() {
    for drums in [true, false] {
        let (mut harness, clip, _) = roll_window(SIZE, "M", drums);
        grid_16(&mut harness);
        let pitch = if drums { 38 } else { 60 };
        let undo = depth(&harness);
        controller_mut(&mut harness).sent.clear();
        let from = at(&harness, 4.6 * STEP, pitch);
        let to = at(&harness, 9.3 * STEP, pitch) + Vec2::new(0.0, 14.0);
        drag_with(&mut harness, from, to, Modifiers::NONE);
        assert_eq!(shapes(&harness, clip), [(4.0 * STEP, 6.0 * STEP, pitch)]);
        assert_eq!(depth(&harness), undo + 1);
        assert_eq!(harness.state().editor.selected().len(), 1);
        let sent = controller(&harness).sent.join("\n");
        assert!(sent.contains(&format!(", {pitch}, 100)")), "{sent}");
        assert!(sent.contains(&format!(", {pitch}, 0)")), "{sent}");

        // To the left: one step. In front of a note: up to this note.
        let (a, b) = (
            at(&harness, 20.5 * STEP, pitch),
            at(&harness, 16.0 * STEP, pitch),
        );
        drag_with(&mut harness, a, b, Modifiers::NONE);
        let (a, b) = (
            at(&harness, 1.5 * STEP, pitch),
            at(&harness, 12.0 * STEP, pitch),
        );
        drag_with(&mut harness, a, b, Modifiers::NONE);
        let want = [
            (STEP, 3.0 * STEP, pitch),
            (4.0 * STEP, 6.0 * STEP, pitch),
            (20.0 * STEP, STEP, pitch),
        ];
        assert_eq!(shapes(&harness, clip), want);
        assert_eq!(depth(&harness), undo + 3);
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        assert_eq!(shapes(&harness, clip), []);
    }
}

/// N-3: a click leaves no note: it sets the insert position and clears the
/// selection. A long press makes a note, and a double-click still adds one.
#[test]
fn a_click_makes_no_note_and_a_long_press_does() {
    let (mut harness, clip) = timeline_window();
    grid_16(&mut harness);
    let note = at(&harness, 960.0, 60);
    click_at(&mut harness, note, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(harness.state().editor.selected().len(), 1);
    let undo = depth(&harness);
    let free = at(&harness, 10.5 * STEP, 62);
    // A click that shakes by some points is a click.
    let near = free + Vec2::new(3.0, 2.0);
    play(
        &mut harness,
        VecDeque::from([button(free, true), button(near, false)]),
    );
    frames(&mut harness, 3);
    assert_eq!(harness.state().editor.selected(), []);
    assert_eq!((notes(&harness, clip).len(), depth(&harness)), (1, undo));

    // A frame of the test takes a quarter of a second.
    let rest = || Vec::new();
    play(
        &mut harness,
        VecDeque::from([button(free, true), rest(), rest(), button(free, false)]),
    );
    frames(&mut harness, 5);
    assert_eq!(shapes(&harness, clip)[1], (10.0 * STEP, STEP, 62));
    assert_eq!(
        (notes(&harness, clip).len(), depth(&harness)),
        (2, undo + 1)
    );

    let other = at(&harness, 12.1 * STEP, 64);
    double_click(&mut harness, other);
    frames(&mut harness, 3);
    assert_eq!(
        (notes(&harness, clip).len(), depth(&harness)),
        (3, undo + 2)
    );
    let other = at(&harness, 12.5 * STEP, 64);
    double_click(&mut harness, other);
    frames(&mut harness, 3);
    assert_eq!(
        notes(&harness, clip).len(),
        2,
        "a double-click removes a note"
    );
}

/// Press at `from`, move to `to`, press Escape and release the button.
fn cancelled_drag(harness: &mut Harness<'static, SounderApp>, from: Pos2, to: Pos2) {
    let mut events = ui_driver::drag_events(from, to, Modifiers::NONE);
    let release = events.split_off(events.len() - 2);
    events.extend(ui_driver::key_events(Key::Escape, Modifiers::NONE));
    events.push_back(vec![Event::PointerMoved(to + Vec2::new(9.0, 0.0))]);
    events.push_back(Vec::new());
    events.push_back(Vec::new());
    events.extend(release);
    play(harness, events);
    frames(harness, 3);
}

/// N-3: Escape cancels a new note and the move of a note. A drag on a note
/// moves it, a drag of its end changes its length.
#[test]
fn escape_cancels_a_drag_and_a_drag_on_a_note_edits_it() {
    let (mut harness, clip) = timeline_window();
    grid_16(&mut harness);
    let undo = depth(&harness);
    let old = notes(&harness, clip);
    let (a, b) = (at(&harness, 9.5 * STEP, 62), at(&harness, 13.0 * STEP, 62));
    cancelled_drag(&mut harness, a, b);
    let (a, b) = (at(&harness, 2.5 * STEP, 60), at(&harness, 6.5 * STEP, 62));
    cancelled_drag(&mut harness, a, b);
    assert_eq!((notes(&harness, clip), depth(&harness)), (old, undo));

    drag_with(&mut harness, a, b, Modifiers::NONE);
    assert_eq!(shapes(&harness, clip), [(4.0 * STEP, 8.0 * STEP, 62)]);
    let end = at(&harness, 12.0 * STEP, 62) - Vec2::new(2.0, 0.0);
    let to = at(&harness, 8.0 * STEP, 62) - Vec2::new(2.0, 0.0);
    drag_with(&mut harness, end, to, Modifiers::NONE);
    assert_eq!(shapes(&harness, clip), [(4.0 * STEP, 4.0 * STEP, 62)]);
    assert_eq!(depth(&harness), undo + 2);
}

/// N-4: Ctrl+drag selects the notes in a box and Shift+drag adds a box. They
/// make no note, in the Draw mode Ctrl+drag selects too. In this mode a drag
/// makes a note on each grid step, also with one jump of the pointer.
#[test]
fn ctrl_drag_selects_and_the_draw_mode_fills_the_row() {
    let (mut harness, clip, _) = roll_window(SIZE, "L", false);
    grid_16(&mut harness);
    let row = [(0.0, 46), (960.0, 48), (1920.0, 50)];
    let row = row.map(|(start, pitch)| Note::new(start, 240.0, pitch, 100));
    controller_mut(&mut harness)
        .set_notes(clip, row.to_vec(), "Notes")
        .unwrap();
    frames(&mut harness, 2);
    let undo = depth(&harness);
    let selected = |h: &Harness<'static, SounderApp>| h.state().editor.selected().len();
    let (a, b) = (at(&harness, 500.0, 44), at(&harness, 1000.0, 49));
    drag_with(&mut harness, a, b, Modifiers::COMMAND);
    assert_eq!(selected(&harness), 1);
    let (c, d) = (at(&harness, 1700.0, 52), at(&harness, 2000.0, 49));
    drag_with(&mut harness, c, d, Modifiers::SHIFT);
    assert_eq!(selected(&harness), 2);
    click_exact(&mut harness, "✏ Draw");
    drag_with(&mut harness, a, b, Modifiers::COMMAND);
    assert_eq!(selected(&harness), 1);
    assert_eq!((notes(&harness, clip).len(), depth(&harness)), (3, undo));

    let (from, to) = (at(&harness, 100.0, 40), at(&harness, 7.5 * STEP, 40));
    play(
        &mut harness,
        VecDeque::from([
            button(from, true),
            vec![Event::PointerMoved(to)],
            button(to, false),
        ]),
    );
    frames(&mut harness, 3);
    let drawn: Vec<f64> = (shapes(&harness, clip).iter())
        .filter(|(_, length, pitch)| *pitch == 40 && *length == STEP)
        .map(|(start, ..)| start / STEP)
        .collect();
    assert_eq!(drawn, [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
    assert_eq!(depth(&harness), undo + 1);
}

/// N-3: a drag over the steps sets them in the row of the press, a drag from a
/// set step clears them. A pointer that jumps leaves no hole and one drag is one undo step.
#[test]
fn a_drag_paints_and_clears_steps() {
    let (mut harness, [drums, ..]) = cells_window();
    let clip = new_clip(&mut harness, drums);
    let undo = depth(&harness);
    let panel = harness.state().layout_rects.1;
    let (left, width, y) = step_grid_in(&harness, panel, 0, "1 ");
    let cell = |step: usize| Pos2::new(left + (step as f32 + 0.5) * width, y);
    let steps = |h: &Harness<'static, SounderApp>, pad| pad_steps(h, clip, drums, pad);
    // One jump of the pointer, and a hand that moves up to the next row.
    let jump = |from: Pos2, to: Pos2| {
        let moved = vec![Event::PointerMoved(to)];
        VecDeque::from([button(from, true), moved, button(to, false)])
    };
    play(&mut harness, jump(cell(2), cell(9) - Vec2::new(0.0, 20.0)));
    frames(&mut harness, 3);
    assert_eq!(steps(&harness, 0), (2..=9).collect::<Vec<_>>());
    assert_eq!(
        steps(&harness, 1),
        [] as [usize; 0],
        "the drag stays in its row"
    );
    assert_eq!(depth(&harness), undo + 1);

    // From a set step to the left: clear. A new drag keeps the set steps.
    drag(&mut harness, cell(5), cell(0));
    frames(&mut harness, 3);
    assert_eq!(steps(&harness, 0), [6, 7, 8, 9]);
    let shift = ui_driver::click_events(cell(7), PointerButton::Primary, Modifiers::SHIFT, 1);
    play(&mut harness, shift);
    frames(&mut harness, 2);
    drag(&mut harness, cell(11), cell(6));
    frames(&mut harness, 3);
    assert_eq!(steps(&harness, 0), (6..=11).collect::<Vec<_>>());
    let velocities: Vec<u8> = notes(&harness, clip).iter().map(|n| n.velocity).collect();
    assert_eq!(velocities, [100, 127, 100, 100, 100, 100]);
    assert_eq!(depth(&harness), undo + 4);

    // Escape, Alt+drag on a free step and a click near the edge of a cell.
    cancelled_drag(&mut harness, cell(0), cell(4));
    drag_with(&mut harness, cell(0), cell(4), Modifiers::ALT);
    assert_eq!(depth(&harness), undo + 4);
    let edge = Pos2::new(left + 2.0 * width - 2.0, y);
    play(&mut harness, jump(edge, edge + Vec2::new(4.0, 0.0)));
    frames(&mut harness, 3);
    assert_eq!(steps(&harness, 0)[0], 1);
    assert_eq!(steps(&harness, 0).len(), 7);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(steps(&harness, 0), [6, 7, 8, 9]);
}

/// N-3: on a later page of a long clip a drag paints the steps of this page and
/// ends at the end of the page.
#[test]
fn a_drag_paints_on_a_later_page() {
    let (mut harness, clip, track) = step_window();
    click_exact(&mut harness, "Bar 8");
    frames(&mut harness, 2);
    let (left, width, y) = step_grid(&harness, 96, "3 ");
    let cell = |step: usize| Pos2::new(left + ((step - 96) as f32 + 0.5) * width, y);
    let before = pad_steps(&harness, clip, track, 2);
    drag(&mut harness, cell(100), cell(104));
    frames(&mut harness, 3);
    drag(&mut harness, cell(126), cell(140));
    frames(&mut harness, 3);
    let mut want = before;
    want.extend([100, 101, 102, 103, 104, 126, 127]);
    assert_eq!(pad_steps(&harness, clip, track, 2), want);
}
