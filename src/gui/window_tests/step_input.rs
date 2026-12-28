//! Window tests of the clicks in the step view of the drum machine: who gets a click where two
//! areas meet or overlap (phase 210).

use sounder_dsp::drums::PADS;

use super::cells::sent;
use super::space::{pad_steps, step_grid, step_window};
use super::*;

type Window = Harness<'static, SounderApp>;

/// The height of a row of the grid in points.
const ROW: f32 = 20.0;

fn single_click(harness: &mut Window, at: Pos2) {
    click_at(harness, at, Modifiers::NONE);
    frames(harness, 4);
}

fn right_click(harness: &mut Window, at: Pos2) {
    let events = ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1);
    play(harness, events);
    frames(harness, 3);
}

fn depth(harness: &Window) -> usize {
    controller(harness).history_depth()
}

/// The steps of each pad of the clip.
fn all_steps(harness: &Window, clip: ClipRef, track: TrackId) -> Vec<Vec<usize>> {
    (0..PADS)
        .map(|pad| pad_steps(harness, clip, track, pad))
        .collect()
}

/// A click near the edge of a cell sets this cell only: not the next step and not the next row.
#[test]
fn the_cells_of_the_grid_share_no_click() {
    let (mut harness, clip, track) = step_window();
    let (left, width, y) = step_grid(&harness, 0, "4 ");
    let before = all_steps(&harness, clip, track);
    assert!(before[2..5].iter().all(|steps| !steps.contains(&5)));
    let steps = depth(&harness);
    let edges = [
        Vec2::new(2.0, 0.0),
        Vec2::new(width - 3.0, 0.0),
        Vec2::new(width / 2.0, 2.0 - ROW / 2.0),
        Vec2::new(width / 2.0, ROW / 2.0 - 2.0),
    ];
    for (count, edge) in edges.into_iter().enumerate() {
        let at = Pos2::new(left + 5.0 * width, y) + edge;
        single_click(&mut harness, at);
        assert_eq!(depth(&harness), steps + count + 1, "{edge:?}");
        let mut want = before.clone();
        if count % 2 == 0 {
            want[3].push(5);
            want[3].sort_unstable();
        }
        assert_eq!(all_steps(&harness, clip, track), want, "{edge:?}");
    }
}

/// The handle of the step count starts right of the last cell. It sets no step, and the last cell
/// does not change the count.
#[test]
fn the_handle_of_the_step_count_and_the_last_cell_share_no_click() {
    let (mut harness, clip, track) = step_window();
    click_exact(&mut harness, "Bar 8");
    frames(&mut harness, 2);
    let (left, width, y) = step_grid(&harness, 96, "4 ");
    let end = left + 32.0 * width;
    let before = all_steps(&harness, clip, track);
    let (steps, length) = (depth(&harness), clip_length(&harness, clip));
    single_click(&mut harness, Pos2::new(end + 7.0, y));
    assert_eq!(depth(&harness), steps);
    single_click(&mut harness, Pos2::new(end - 3.0, y));
    assert_eq!(depth(&harness), steps + 1);
    assert_eq!(pad_steps(&harness, clip, track, 3), [127]);
    controller_mut(&mut harness).undo().unwrap();
    frames(&mut harness, 2);

    let from = Pos2::new(end + 7.0, y);
    drag(&mut harness, from, from - Vec2::new(8.0 * width, 0.0));
    frames(&mut harness, 3);
    assert_eq!(clip_length(&harness, clip), length * 120.0 / 128.0);
    assert_eq!(controller(&harness).undo_label(), Some("Step count"));
    let now = all_steps(&harness, clip, track);
    assert_eq!(now[1..], before[1..], "no step of the drag");
}

fn clip_length(harness: &Window, clip: ClipRef) -> f64 {
    controller(harness).midi_clip(clip).unwrap().1.length()
}

/// The name of a row, the place of its marks and its length: only the name plays the pad and
/// selects it, both open the menu of the row, and none of them sets a step.
#[test]
fn the_parts_left_of_the_steps_share_no_click() {
    let (mut harness, clip, track) = step_window();
    let view = harness.state().layout_rects.0;
    let name = |h: &Window| {
        let mut texts = texts_in(h, view).into_iter();
        texts.find(|(t, _)| t.starts_with("4 ")).expect("row 4").1
    };
    let lane = |h: &Window, pad: usize| shows_text(h, &format!("{} · ", pad + 1));
    let (left, _, y) = step_grid(&harness, 0, "4 ");
    let steps = depth(&harness);
    sent(&mut harness);
    // The length field is 40 points wide, the marks are left of it.
    let (length, marks) = (
        Pos2::new(left - 24.0, y),
        Pos2::new(left - 4.0 - 40.0 - 4.0 - 13.0, y),
    );
    single_click(&mut harness, marks);
    assert_eq!(previews(&sent(&mut harness)), 0, "the marks play nothing");
    single_click(&mut harness, length);
    assert_eq!(previews(&sent(&mut harness)), 0, "the length plays nothing");
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 3);
    let at = name(&harness).center();
    single_click(&mut harness, at);
    assert_eq!(
        previews(&sent(&mut harness)),
        2,
        "the press and the release"
    );
    assert!(lane(&harness, 3));
    for at in [marks, at] {
        right_click(&mut harness, at);
        assert_eq!(rects_of(&harness, "Clear row").len(), 1);
        press_key(&mut harness, Key::Escape, Modifiers::NONE);
        frames(&mut harness, 3);
    }
    assert_eq!(depth(&harness), steps);
    assert!(pad_steps(&harness, clip, track, 3).is_empty());
}

/// Count the notes that the clicks sent to the pads.
fn previews(commands: &str) -> usize {
    let lines = commands.lines();
    lines.filter(|line| line.starts_with("PadNote")).count()
}

/// The menu of a step is over the grid: a click on its item changes this step, and no step under
/// the menu. The menu of an empty step does not open.
#[test]
fn an_open_step_menu_takes_the_click_from_the_steps_under_it() {
    let (mut harness, clip, track) = step_window();
    let (left, width, y) = step_grid(&harness, 0, "1 ");
    let cell = |step: usize| Pos2::new(left + (step as f32 + 0.5) * width, y);
    let before = all_steps(&harness, clip, track);
    let steps = depth(&harness);
    right_click(&mut harness, cell(1));
    assert!(!shows_text(&harness, "Ratchet"));
    right_click(&mut harness, cell(4));
    assert!(shows_text(&harness, "Ratchet"));
    let chance = rects_of(&harness, "50 %")[0].center();
    click_at(&mut harness, chance, Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(controller(&harness).undo_label(), Some("Step settings"));
    assert_eq!(depth(&harness), steps + 1);
    assert_eq!(all_steps(&harness, clip, track), before);
    let midi = controller(&harness).midi_clip(clip).unwrap().1;
    let changed = midi.notes().iter().filter(|n| n.chance == 50).count();
    assert_eq!(changed, 1);
}

/// The menu of the lane is left of its bars. A click in the lane sets the value of one step of the
/// selected row, a click on the menu sets nothing.
#[test]
fn the_lane_and_its_menu_share_no_click() {
    let (mut harness, clip, track) = step_window();
    let view = harness.state().layout_rects.0;
    let (left, width, y) = step_grid(&harness, 0, "1 ");
    let row = Pos2::new(left - 120.0, y);
    single_click(&mut harness, row);
    let texts = texts_in(&harness, view);
    let menu = texts
        .iter()
        .rfind(|(t, _)| t == "Velocity")
        .expect("the lane");
    let menu = menu.1.center();
    let steps = depth(&harness);
    single_click(&mut harness, menu);
    assert_eq!(depth(&harness), steps);
    assert!(shows_text(&harness, "Decay"));
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 3);
    let velocities = |h: &Window| -> Vec<u8> {
        let pitch = controller(h).pad_notes(track).unwrap()[0];
        let notes = controller(h).midi_clip(clip).unwrap().1.notes().to_vec();
        let of_pad = notes.into_iter().filter(|n| n.pitch == pitch);
        of_pad.take(3).map(|n| n.velocity).collect()
    };
    let at = Pos2::new(left + 4.5 * width, menu.y + 20.0);
    single_click(&mut harness, at);
    assert_eq!(depth(&harness), steps + 1);
    let now = velocities(&harness);
    assert_eq!((now[0], now[2]), (100, 100));
    assert!(now[1] != 100, "{now:?}");
    assert_eq!(controller(&harness).undo_label(), Some("Step velocity"));
}
