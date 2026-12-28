//! Window tests of the clicks in the Session grid: the double click on an empty slot over two
//! frames, and who gets a click where two areas of a cell meet or overlap (phase 209).

use sounder_model::ClipRepeat;

use super::cells::{cell, cell_texts, cells_window, menu, put_clip, sent};
use super::*;

type Window = Harness<'static, SounderApp>;

/// The width of the launch area of a cell in points.
const LAUNCH: f32 = 28.0;

/// The width of the button "+ 4 bars" in points.
const ADD: f32 = 61.0;

/// The primary button goes down or up at `pos`, in its own frame.
fn button(harness: &mut Window, pos: Pos2, pressed: bool) {
    harness.input_mut().events.extend([
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        },
    ]);
    frames(harness, 1);
}

/// Click at `pos` and wait: the next click is not the second one of a double-click.
fn single_click(harness: &mut Window, pos: Pos2) {
    click_at(harness, pos, Modifiers::NONE);
    frames(harness, 4);
}

/// Count the engine commands with the name `name` since the last call of [`sent`].
fn count(commands: &str, name: &str) -> usize {
    commands
        .lines()
        .filter(|line| line.starts_with(name))
        .count()
}

/// Give the rectangle of the widget with a label from `prefix` that is in `at`.
fn widget_in(harness: &Window, at: Rect, prefix: &str) -> Rect {
    let labels = labels_with(harness, prefix).into_iter();
    let mut rects = labels.flat_map(|label| rects_of(harness, &label));
    rects
        .find(|rect| at.contains(rect.center()))
        .unwrap_or_else(|| panic!("no {prefix} in the cell"))
}

fn repeat(harness: &Window, track: TrackId, row: usize) -> ClipRepeat {
    let slot = controller(harness).project().slot(track, row);
    slot.expect("a clip").repeat()
}

fn selected(harness: &Window) -> Option<(TrackId, usize)> {
    harness.state().session.selected_slot()
}

/// The second press of a double click on ■ of an empty slot comes in the frame after the first
/// release. It sends no press. A press after the time of a double click sends one, and so does a
/// quick press on another slot.
#[test]
fn a_double_click_on_an_empty_slot_presses_it_one_time() {
    let (mut harness, [drums, synth, _]) = cells_window();
    put_clip(controller_mut(&mut harness), drums, 1);
    frames(&mut harness, 2);
    let mark = |h: &Window, track| cell(h, track, 0).left_center() + Vec2::new(LAUNCH / 2.0, 0.0);
    let (first, other) = (mark(&harness, synth), mark(&harness, drums));
    sent(&mut harness);
    let press = |harness: &mut Window, at: Pos2| {
        button(harness, at, true);
        button(harness, at, false);
        sent(harness)
    };
    let commands = press(&mut harness, first);
    assert!(
        commands.contains(&format!("PressSlot({synth:?}, 0)")),
        "{commands}"
    );
    let commands = press(&mut harness, first);
    assert_eq!(count(&commands, "PressSlot"), 0, "{commands}");
    // The slot of the other track has no first press.
    let commands = press(&mut harness, other);
    assert!(
        commands.contains(&format!("PressSlot({drums:?}, 0)")),
        "{commands}"
    );
    frames(&mut harness, 4);
    for _ in 0..2 {
        let commands = press(&mut harness, first);
        assert_eq!(count(&commands, "PressSlot"), 1, "{commands}");
        frames(&mut harness, 4);
    }
    assert!(controller(&harness).project().slot(synth, 0).is_none());
    assert_eq!(selected(&harness), None, "the mark selects nothing");
}

/// A double click on ▷ of a full slot sends two presses: only an empty slot skips the second one.
#[test]
fn a_double_click_on_a_full_slot_presses_it_two_times() {
    let (mut harness, [_, synth, _]) = cells_window();
    put_clip(controller_mut(&mut harness), synth, 0);
    frames(&mut harness, 2);
    let at = cell(&harness, synth, 0).left_center() + Vec2::new(LAUNCH / 2.0, 0.0);
    sent(&mut harness);
    for pressed in [true, false, true, false] {
        button(&mut harness, at, pressed);
    }
    let commands = sent(&mut harness);
    assert_eq!(count(&commands, "PressSlot"), 2, "{commands}");
    assert_eq!(count(&commands, "ReleaseSlot"), 2, "{commands}");
    assert_eq!(selected(&harness), None);
}

/// A full slot: left of the line is the launch, right of it the name. The repeat button and the
/// overdub mark are over the name and get the click alone.
#[test]
fn the_parts_of_a_full_slot_share_no_click() {
    let (mut harness, [_, synth, _]) = cells_window();
    put_clip(controller_mut(&mut harness), synth, 0);
    frames(&mut harness, 2);
    let at = cell(&harness, synth, 0);
    let line = at.left_center() + Vec2::new(LAUNCH, 0.0);
    sent(&mut harness);

    single_click(&mut harness, line - Vec2::new(1.0, 0.0));
    let commands = sent(&mut harness);
    assert_eq!(count(&commands, "PressSlot"), 1, "{commands}");
    assert_eq!(selected(&harness), None);

    let sign = widget_in(&harness, at, "Repeat: ").center();
    let before = repeat(&harness, synth, 0);
    single_click(&mut harness, sign);
    assert_ne!(repeat(&harness, synth, 0), before);
    assert_eq!(selected(&harness), None, "the button selects nothing");

    let after = repeat(&harness, synth, 0);
    single_click(&mut harness, line + Vec2::new(1.0, 0.0));
    assert_eq!(selected(&harness), Some((synth, 0)));
    // Above the repeat button the right edge of the cell is a part of the name.
    single_click(&mut harness, at.right_top() + Vec2::new(-4.0, 3.0));
    assert_eq!(repeat(&harness, synth, 0), after);
    assert_eq!(count(&sent(&mut harness), "PressSlot"), 0);

    // With the overdub, its mark takes the whole right end.
    controller_mut(&mut harness)
        .overdub_clip(synth, 0)
        .expect("the overdub starts");
    frames(&mut harness, 2);
    let mark = widget_in(&harness, at, "● Overdub clip").center();
    single_click(&mut harness, mark);
    assert_eq!(controller(&harness).clip_overdub(), None);
    assert_eq!(repeat(&harness, synth, 0), after);
}

/// An empty slot: ■ stops, the middle selects, the right end makes the clip. One point left of
/// the button only selects.
#[test]
fn the_parts_of_an_empty_slot_share_no_click() {
    let (mut harness, [drums, synth, _]) = cells_window();
    put_clip(controller_mut(&mut harness), drums, 0);
    frames(&mut harness, 2);
    let at = cell(&harness, synth, 0);
    let made = |h: &Window| controller(h).project().slot(synth, 0).is_some();
    sent(&mut harness);

    single_click(
        &mut harness,
        at.left_center() + Vec2::new(LAUNCH - 1.0, 0.0),
    );
    assert_eq!(count(&sent(&mut harness), "PressSlot"), 1);
    assert_eq!(selected(&harness), None);

    single_click(
        &mut harness,
        at.left_center() + Vec2::new(LAUNCH + 1.0, 0.0),
    );
    assert_eq!(selected(&harness), Some((synth, 0)));
    let split = at.right_center() - Vec2::new(ADD, 0.0);
    single_click(&mut harness, split - Vec2::new(1.0, 0.0));
    assert!(!made(&harness));
    assert_eq!(count(&sent(&mut harness), "PressSlot"), 0);
    single_click(&mut harness, split + Vec2::new(1.0, 0.0));
    assert!(made(&harness));
}

/// A right click opens the menu of the slot from each part, also from the repeat button and
/// from ■. It does not do what a click there does.
#[test]
fn a_right_click_opens_the_menu_of_the_slot_from_each_part() {
    let (mut harness, [_, synth, _]) = cells_window();
    put_clip(controller_mut(&mut harness), synth, 0);
    frames(&mut harness, 2);
    let before = repeat(&harness, synth, 0);
    let full = cell(&harness, synth, 0);
    let empty = cell(&harness, synth, 1);
    let sign = widget_in(&harness, full, "Repeat: ").center();
    let launch = Vec2::new(LAUNCH / 2.0, 0.0);
    sent(&mut harness);
    for (at, item) in [
        (full.left_center() + launch, "Rename…"),
        (full.center(), "Rename…"),
        (sign, "Rename…"),
        (empty.left_center() + launch, "New clip, "),
        (empty.center() - Vec2::new(10.0, 0.0), "New clip, "),
        (empty.right_center() - Vec2::new(8.0, 0.0), "New clip, "),
    ] {
        play(
            &mut harness,
            ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1),
        );
        frames(&mut harness, 3);
        assert!(!labels_with(&harness, item).is_empty(), "{at:?} {item}");
        press_key(&mut harness, Key::Escape, Modifiers::NONE);
        frames(&mut harness, 3);
        assert!(labels_with(&harness, item).is_empty(), "the menu closes");
    }
    assert_eq!(repeat(&harness, synth, 0), before);
    assert!(controller(&harness).project().slot(synth, 1).is_none());
    assert_eq!(selected(&harness), None);
    assert_eq!(count(&sent(&mut harness), "PressSlot"), 0);
}

/// A menu that is open over the grid takes the click: the slot under the item gets nothing.
#[test]
fn an_open_menu_takes_the_click_from_the_slot_under_it() {
    let (mut harness, [drums, synth, _]) = cells_window();
    for row in 0..6 {
        put_clip(controller_mut(&mut harness), drums, row);
        put_clip(controller_mut(&mut harness), synth, row);
    }
    frames(&mut harness, 2);
    sent(&mut harness);
    let steps = controller(&harness).history_depth();
    menu(&mut harness, (drums, 0), &["Copy"]);
    assert_eq!(controller(&harness).history_depth(), steps);
    assert!(controller(&harness).has_slot_clipboard());
    assert_eq!(selected(&harness), None);
    assert_eq!(sent(&mut harness), "");
}

/// A scene cell: the launch area, the name and the length of the line. The length is over the name
/// and opens its list, the rest of the second text line selects the scene.
#[test]
fn the_parts_of_a_scene_cell_share_no_click() {
    let (mut harness, [drums, synth, _]) = cells_window();
    for row in 0..2 {
        put_clip(controller_mut(&mut harness), synth, row);
    }
    frames(&mut harness, 2);
    let first = cell(&harness, drums, 1);
    let lengths = rects_of(&harness, "Line length 4 bars");
    let on_row = |rect: &&Rect| first.y_range().contains(rect.center().y);
    let length = *lengths.iter().find(on_row).expect("the length of line 2");
    let list = |h: &Window| shows_text(h, "Repeats in order and in the song");
    // The name starts at the line right of the launch area.
    let line = Pos2::new(length.left() - 1.0, first.center().y);
    controller_mut(&mut harness).select_scene(0);
    sent(&mut harness);

    single_click(&mut harness, length.center());
    assert!(list(&harness));
    assert_eq!(controller(&harness).selected_scene(), 0);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(!list(&harness));

    single_click(&mut harness, length.right_center() + Vec2::new(8.0, 0.0));
    assert!(!list(&harness));
    assert_eq!(controller(&harness).selected_scene(), 1);
    assert_eq!(count(&sent(&mut harness), "LaunchScene"), 0);

    controller_mut(&mut harness).select_scene(0);
    single_click(&mut harness, line - Vec2::new(8.0, 0.0));
    assert_eq!(count(&sent(&mut harness), "LaunchScene"), 1);
    assert!(!list(&harness));

    // The menu of the line opens from the launch area and from the length.
    for at in [line - Vec2::new(8.0, 0.0), length.center()] {
        play(
            &mut harness,
            ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1),
        );
        frames(&mut harness, 3);
        assert!(!labels_with(&harness, "Play in order from here").is_empty());
        assert!(!list(&harness));
        press_key(&mut harness, Key::Escape, Modifiers::NONE);
        frames(&mut harness, 3);
    }
    assert_eq!(count(&sent(&mut harness), "LaunchScene"), 0);
}

/// The first free row: "+ line…" is over the name. It opens the names and makes no line, the text
/// line above it makes the line.
#[test]
fn the_names_of_a_new_line_are_over_the_free_row() {
    let (mut harness, [drums, ..]) = cells_window();
    let names = rects_of(&harness, "+ line…")[0];
    single_click(&mut harness, names.center());
    assert!(!labels_with(&harness, "Verse").is_empty());
    assert_eq!(controller(&harness).project().scenes().len(), 0);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 3);
    let top = Pos2::new(names.center().x, names.top() - 6.0);
    single_click(&mut harness, top);
    assert_eq!(controller(&harness).project().scenes().len(), 1);
    let at = cell(&harness, drums, 0);
    assert!(cell_texts(&harness, at).contains(&"Empty".to_owned()));
}

/// A drag from the free part of an empty slot selects a rectangle, and the selected scene goes to
/// its row. The rectangle goes back with the pointer. A drag from ■ selects nothing.
#[test]
fn the_band_follows_the_pointer_and_its_row_is_the_selected_scene() {
    let (mut harness, [drums, synth, audio]) = cells_window();
    for row in 0..4 {
        put_clip(controller_mut(&mut harness), drums, row);
    }
    controller_mut(&mut harness).select_scene(0);
    frames(&mut harness, 2);
    let free = |h: &Window, track, row| cell(h, track, row).left_center() + Vec2::new(40.0, 0.0);
    let (from, far, near) = (
        free(&harness, synth, 1),
        free(&harness, audio, 3),
        free(&harness, synth, 2),
    );
    button(&mut harness, from, true);
    for (to, corner) in [(far, (audio, 3)), (near, (synth, 2))] {
        for _ in 0..2 {
            harness.input_mut().events.push(Event::PointerMoved(to));
            frames(&mut harness, 1);
        }
        let now = harness.state().session.selection();
        assert_eq!(now, (Some(corner), Some((synth, 1))));
        assert_eq!(
            controller(&harness).selected_scene(),
            0,
            "not before the release"
        );
    }
    button(&mut harness, near, false);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).selected_scene(), 2);

    let selection = harness.state().session.selection();
    let mark = cell(&harness, synth, 0).left_center() + Vec2::new(LAUNCH / 2.0, 0.0);
    drag(&mut harness, mark, far);
    assert_eq!(harness.state().session.selection(), selection);
}

/// Hold `key` down for some frames as the system does: the press comes again and again.
fn hold_key(harness: &mut Window, key: Key) {
    let event = |pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let mut events: VecDeque<Vec<Event>> = (0..5).map(|_| vec![event(true)]).collect();
    events.push_back(vec![event(false)]);
    play(harness, events);
}

/// Enter that stays down starts the selected slot or the selected scene one time, and R that
/// stays down starts one recording and does not end it. The next press counts again.
#[test]
fn a_launch_key_that_stays_down_counts_one_time() {
    let (mut harness, [_, synth, _]) = cells_window();
    put_clip(controller_mut(&mut harness), synth, 0);
    harness.state_mut().session.show_slot((synth, 0));
    frames(&mut harness, 2);
    for _ in 0..2 {
        sent(&mut harness);
        hold_key(&mut harness, Key::Enter);
        let commands = sent(&mut harness);
        assert_eq!(count(&commands, "PressSlot"), 1, "{commands}");
        assert_eq!(count(&commands, "ReleaseSlot"), 1, "{commands}");
    }
    // The arrow to the left of the first track: the scene column.
    for _ in 0..3 {
        press_key(&mut harness, Key::ArrowLeft, Modifiers::NONE);
    }
    assert_eq!(selected(&harness), None);
    sent(&mut harness);
    hold_key(&mut harness, Key::Enter);
    let commands = sent(&mut harness);
    assert_eq!(count(&commands, "LaunchScene"), 1, "{commands}");
    harness.state_mut().session.show_slot((synth, 1));
    frames(&mut harness, 2);
    sent(&mut harness);
    hold_key(&mut harness, Key::R);
    let commands = sent(&mut harness);
    assert_eq!(count(&commands, "RecordLine"), 1, "{commands}");
    assert_eq!(count(&commands, "PressSlot"), 0, "{commands}");
}
