//! The slots and the scenes of the Session view.

use super::*;

/// Phase 77: a scene with a tempo and a time signature shows them on its button.
#[test]
fn a_scene_button_shows_its_tempo_and_meter() {
    let mut harness = window();
    {
        let controller = harness.state_mut().controller.as_mut().unwrap();
        controller.set_scene_tempo(0, Some(128.0)).unwrap();
        controller
            .set_scene_signature(0, sounder_core::time::TimeSignature::new(3, 4))
            .unwrap();
    }
    frames(&mut harness, 2);
    let labels = labels_with(&harness, "1 ");
    assert!(
        labels.iter().any(|l| l.starts_with("1 128 3/4 · ")),
        "{labels:?}"
    );
}

/// W-030: the Session grid scrolls to the selected track. The selected header
/// is in the view at 1400 points, also for the last track.
#[test]
fn the_session_grid_scrolls_to_the_selected_track() {
    let mut harness = window();
    let last = controller(&harness)
        .project()
        .tracks()
        .last()
        .map(|t| (t.id, format!("{} {}", t.id, t.name)))
        .expect("the demo has tracks");
    let header_in_view = |h: &Harness<'static, SounderApp>| {
        let (view, _) = h.state().layout_rects;
        texts_in(h, view)
            .iter()
            .any(|(text, rect)| *text == last.1 && view.contains_rect(*rect))
    };
    assert!(
        !header_in_view(&harness),
        "the last track is right of the view at the start"
    );
    harness.state_mut().select_track(last.0);
    frames(&mut harness, 4);
    assert!(header_in_view(&harness), "the grid scrolls to {}", last.1);
}

/// W-030 step 7: "To the arrangement, at the play head" in the scene menu
/// puts the clips of the scene on the timeline, and one Ctrl+Z takes them back.
#[test]
fn the_scene_menu_copies_its_clips_to_the_arrangement() {
    let mut harness = window();
    let (view, _) = harness.state().layout_rects;
    let scene = controller(&harness).project().scenes()[0].name.clone();
    let button = texts_in(&harness, view)
        .into_iter()
        .find(|(text, _)| text.ends_with(&scene))
        .expect("the Session view shows the first scene");
    let slots = controller(&harness)
        .project()
        .tracks()
        .iter()
        .filter(|t| t.slots.first().is_some_and(Option::is_some))
        .count();
    let before = timeline_clip_count(&harness);
    play(
        &mut harness,
        ui_driver::click_events(
            button.1.center(),
            PointerButton::Secondary,
            Modifiers::NONE,
            1,
        ),
    );
    click_label(&mut harness, "To the arrangement, at the play head");
    frames(&mut harness, 2);
    // The copies start at the play head (bar 1) and replace the clips there.
    let at_start = controller(&harness)
        .project()
        .tracks()
        .iter()
        .filter(|t| t.slots.first().is_some_and(Option::is_some))
        .filter(|t| {
            t.clips
                .iter()
                .any(|c| c.start() == 0.0 && c.name == t.slots[0].as_ref().unwrap().name)
        })
        .count();
    assert_eq!(at_start, slots);
    assert!(shows_text(
        &harness,
        &format!("Line \"{scene}\" is in the arrangement: {slots} clips")
    ));
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(timeline_clip_count(&harness), before);
}

/// Give the rectangles of the AccessKit nodes `label` in the order of the
/// grid rows (top to bottom), each row from the left.
fn grid_order(harness: &Harness<'static, SounderApp>, label: &str) -> Vec<Rect> {
    let mut rects = rects_of(harness, label);
    rects.sort_by(|a, b| {
        a.top()
            .total_cmp(&b.top())
            .then(a.left().total_cmp(&b.left()))
    });
    rects
}

/// Phase 101: a project with tracks and no scenes shows a grid of free rows
/// with "+ 4 bars" under each MIDI track. A click on "+ 4 bars" in row 3 makes
/// three scenes and a clip, and opens the clip. Two undo steps take back
/// the clip and the scenes.
#[test]
fn a_project_without_scenes_shows_free_rows_and_a_click_makes_a_scene() {
    let (mut harness, [first, second]) = midi_window();
    harness.state_mut().view = View::Session;
    frames(&mut harness, 3);
    let rows = super::super::session::MIN_ROWS;
    assert_eq!(grid_order(&harness, "+ 4 bars").len(), 2 * rows);
    assert_eq!(grid_order(&harness, "■").len(), 2 * rows);
    assert!(controller(&harness).project().scenes().is_empty());
    for scene in 0..rows {
        let a = harness.state().session.slot_rect((first, scene)).unwrap();
        let b = harness.state().session.slot_rect((second, scene)).unwrap();
        assert_eq!((a.top(), a.size()), (b.top(), b.size()), "row {scene}");
    }

    // The first "+ 4 bars" of row 3 is the slot of the first track.
    let add = grid_order(&harness, "+ 4 bars")[4];
    click_at(&mut harness, add.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    let project = controller(&harness).project();
    assert_eq!(project.scenes().len(), 3);
    assert!(project.slot(first, 2).is_some());
    assert!(project.slot(first, 0).is_none() && project.slot(second, 2).is_none());
    assert_eq!(harness.state().editor.clip(), Some(ClipRef::Slot(first, 2)));
    assert_eq!(grid_order(&harness, "+ 4 bars").len(), 2 * rows - 1);

    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert!(controller(&harness).project().scenes().is_empty());
}

/// Phase 101: a full slot and an empty slot in one row have the same
/// rectangle size and top, and the scene button lines up with them.
#[test]
fn full_and_empty_slots_have_one_size() {
    let harness = window();
    let project = controller(&harness).project();
    let tracks = project.tracks();
    let full = tracks
        .iter()
        .find(|t| t.slots.first().is_some_and(Option::is_some))
        .expect("the demo has a clip in scene 1")
        .id;
    let empty = tracks
        .iter()
        .find(|t| t.slots.first().is_some_and(Option::is_none))
        .expect("the demo has an empty slot in scene 1")
        .id;
    let session = &harness.state().session;
    let full = session.slot_rect((full, 0)).expect("the full slot shows");
    let empty = session.slot_rect((empty, 0)).expect("the empty slot shows");
    assert_eq!(full.size(), empty.size());
    assert_eq!(full.top(), empty.top());
    // The free row under the last scene has slots of the same size.
    let free = session
        .slot_rect((tracks[0].id, project.scenes().len()))
        .expect("the free row shows");
    assert_eq!(free.size(), full.size());
    let scene = grid_order(&harness, "1 Intro")[0];
    assert!(
        (scene.center().y - full.center().y).abs() < 1.0,
        "{scene:?} {full:?}"
    );
}

/// U-4: Right moves the selected slot to the next track and Enter launches
/// it. Down moves the row and the selected scene follows. Left of the first
/// track is the scene column: Enter launches the scene.
#[test]
fn arrow_keys_move_the_slot_and_enter_launches_it() {
    let mut harness = window();
    let tracks = first_two_tracks(&harness);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    assert_eq!(
        harness.state().session.selection(),
        (Some((tracks[0], 0)), None)
    );
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    assert_eq!(
        harness.state().session.selection(),
        (Some((tracks[1], 0)), None)
    );
    controller_mut(&mut harness).sent.clear();
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    let press = format!("{:?}", sounder_engine::Command::PressSlot(tracks[1], 0));
    assert!(
        controller(&harness).sent.contains(&press),
        "{:?}",
        controller(&harness).sent
    );

    press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(
        harness.state().session.selection(),
        (Some((tracks[1], 1)), None)
    );
    assert_eq!(controller(&harness).selected_scene(), 1);
    press_key(&mut harness, Key::ArrowLeft, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowLeft, Modifiers::NONE);
    assert_eq!(harness.state().session.selection(), (None, None));
    controller_mut(&mut harness).sent.clear();
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    assert!(
        controller(&harness)
            .sent
            .iter()
            .any(|c| c.starts_with("LaunchScene(1,")),
        "{:?}",
        controller(&harness).sent
    );
}

/// U-4: Shift and the arrow keys select 2 × 2 slots. Delete empties the
/// four slots as one undo step, Ctrl+C and Ctrl+V copy the block to the
/// free rows under it.
#[test]
fn a_block_of_slots_clears_as_one_undo_step_and_pastes() {
    let (mut harness, tracks) = midi_window();
    {
        let controller = controller_mut(&mut harness);
        controller.add_scenes_until(2);
        for track in tracks {
            for row in 0..2 {
                controller.insert_midi_clip(track, row, Some(1)).unwrap();
            }
        }
    }
    harness.state_mut().view = View::Session;
    frames(&mut harness, 3);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowRight, Modifiers::SHIFT);
    press_key(&mut harness, Key::ArrowDown, Modifiers::SHIFT);
    assert_eq!(
        harness.state().session.selection(),
        (Some((tracks[1], 1)), Some((tracks[0], 0)))
    );
    let full = |h: &Harness<'static, SounderApp>, rows: std::ops::Range<usize>| {
        rows.flat_map(|row| tracks.map(|track| (track, row)))
            .filter(|&(track, row)| controller(h).project().slot(track, row).is_some())
            .count()
    };
    press_key(&mut harness, Key::C, Modifiers::COMMAND);
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    assert_eq!(full(&harness, 0..2), 0);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    assert_eq!(full(&harness, 0..2), 4);

    press_key(&mut harness, Key::ArrowLeft, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(
        harness.state().session.selection(),
        (Some((tracks[0], 2)), None)
    );
    press_key(&mut harness, Key::V, Modifiers::COMMAND);
    assert_eq!(controller(&harness).project().scenes().len(), 4);
    assert_eq!(full(&harness, 2..4), 4);
}

/// Make the Session window with two MIDI tracks and three scenes. The first two
/// rows have clips.
fn slot_window() -> (Harness<'static, SounderApp>, [TrackId; 2]) {
    let (mut harness, tracks) = midi_window();
    let c = controller_mut(&mut harness);
    c.add_scenes_until(3);
    for track in tracks {
        for row in 0..2 {
            c.insert_midi_clip(track, row, Some(1)).unwrap();
        }
    }
    harness.state_mut().view = View::Session;
    frames(&mut harness, 3);
    (harness, tracks)
}

/// Give the rows of the full slots of `tracks`.
fn full_rows(harness: &Harness<'static, SounderApp>, tracks: [TrackId; 2]) -> [Vec<usize>; 2] {
    let project = controller(harness).project();
    tracks.map(|track| {
        (0..project.scenes().len())
            .filter(|&row| project.slot(track, row).is_some())
            .collect()
    })
}

/// A10: a drag from "+ 4 bars" and a Shift+drag from a clip select a rectangle.
/// They make no clip, move no clip and launch nothing.
#[test]
fn a_drag_selects_a_rectangle_of_slots() {
    let (mut harness, tracks) = slot_window();
    let steps = controller(&harness).history_labels().0.len();
    // The right part of an empty MIDI slot is "+ 4 bars".
    let from = slot(&harness, tracks[1], 3).right_center() - Vec2::new(8.0, 0.0);
    let to = slot(&harness, tracks[0], 1).center();
    drag(&mut harness, from, to);
    let selection = harness.state().session.selection();
    assert_eq!(selection, (Some((tracks[0], 1)), Some((tracks[1], 3))));

    for start in [
        slot(&harness, tracks[0], 0).center(),
        slot(&harness, tracks[0], 0).left_center() + Vec2::new(6.0, 0.0),
    ] {
        // Outside of the grid the nearest slot counts.
        let to = slot(&harness, tracks[1], 1).center() + Vec2::new(200.0, 0.0);
        play(
            &mut harness,
            ui_driver::drag_events(start, to, Modifiers::SHIFT),
        );
        let selection = harness.state().session.selection();
        assert_eq!(selection, (Some((tracks[1], 1)), Some((tracks[0], 0))));
    }
    assert_eq!(full_rows(&harness, tracks), [vec![0, 1], vec![0, 1]]);
    assert_eq!(controller(&harness).history_labels().0.len(), steps);
    for track in tracks {
        for row in 0..3 {
            let state = controller(&harness).slot_state(track, row);
            assert!(
                matches!(
                    state,
                    sounder_model::SlotState::Stopped | sounder_model::SlotState::Empty
                ),
                "{track}:{row} {state:?}"
            );
        }
    }
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    assert_eq!(
        full_rows(&harness, tracks),
        [Vec::<usize>::new(), Vec::new()]
    );
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    assert_eq!(full_rows(&harness, tracks), [vec![0, 1], vec![0, 1]]);
}

/// A10: Shift+click selects from the selected slot to the clicked one. A click
/// on "+ 4 bars" still makes a clip.
#[test]
fn shift_click_extends_the_slot_selection() {
    let (mut harness, tracks) = slot_window();
    let first = slot(&harness, tracks[0], 0).center();
    click_at(&mut harness, first, Modifiers::NONE);
    for (track, row) in [(tracks[1], 1), (tracks[1], 2), (tracks[0], 1)] {
        let at = slot(&harness, track, row).left_center() + Vec2::new(40.0, 0.0);
        click_at(&mut harness, at, Modifiers::SHIFT);
        let selection = harness.state().session.selection();
        assert_eq!(selection, (Some((track, row)), Some((tracks[0], 0))));
    }
    assert_eq!(full_rows(&harness, tracks), [vec![0, 1], vec![0, 1]]);
    let add = slot(&harness, tracks[1], 2).right_center() - Vec2::new(8.0, 0.0);
    click_at(&mut harness, add, Modifiers::NONE);
    assert_eq!(full_rows(&harness, tracks), [vec![0, 1], vec![0, 1, 2]]);
}

/// A10: a drag of a selected slot moves the block, Ctrl+drag copies it. One
/// undo step each, and the selection goes with the block.
#[test]
fn a_drag_of_a_selected_slot_moves_the_block() {
    let (mut harness, tracks) = slot_window();
    let select = |harness: &mut Harness<'static, SounderApp>| {
        let first = slot(harness, tracks[0], 0).center();
        click_at(harness, first, Modifiers::NONE);
        let last = slot(harness, tracks[1], 1).center();
        click_at(harness, last, Modifiers::SHIFT);
    };
    select(&mut harness);
    let (from, to) = (
        slot(&harness, tracks[0], 1).center(),
        slot(&harness, tracks[0], 2).center(),
    );
    drag(&mut harness, from, to);
    assert_eq!(full_rows(&harness, tracks), [vec![1, 2], vec![1, 2]]);
    let selection = harness.state().session.selection();
    assert_eq!(selection, (Some((tracks[0], 1)), Some((tracks[1], 2))));
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    assert_eq!(full_rows(&harness, tracks), [vec![0, 1], vec![0, 1]]);

    select(&mut harness);
    let to = slot(&harness, tracks[0], 3).center();
    play(
        &mut harness,
        ui_driver::drag_events(from, to, Modifiers::COMMAND),
    );
    assert_eq!(
        full_rows(&harness, tracks),
        [vec![0, 1, 2, 3], vec![0, 1, 2, 3]]
    );

    // A block that does not fit stays, and a message tells why.
    select(&mut harness);
    let (from, to) = (
        slot(&harness, tracks[0], 0).center(),
        slot(&harness, tracks[1], 0).center(),
    );
    drag(&mut harness, from, to);
    assert_eq!(
        full_rows(&harness, tracks),
        [vec![0, 1, 2, 3], vec![0, 1, 2, 3]]
    );
}

/// A10 with the interface size 125 %.
#[test]
fn the_slot_rectangle_works_with_a_larger_interface() {
    let (mut harness, tracks) = slot_window();
    harness.ctx.set_zoom_factor(1.25);
    frames(&mut harness, 3);
    let from = slot(&harness, tracks[0], 0).center();
    let to = slot(&harness, tracks[1], 1).center();
    play(
        &mut harness,
        ui_driver::drag_events(from, to, Modifiers::SHIFT),
    );
    let selection = harness.state().session.selection();
    assert_eq!(selection, (Some((tracks[1], 1)), Some((tracks[0], 0))));
}
