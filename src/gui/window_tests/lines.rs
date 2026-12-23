//! Window tests of the lines of the Session (phase 141): names, repeats, the
//! order, and the way into the arrangement and back, with real clicks and drags.

use super::cells::{
    BAR, cell, cell_texts, cells_window, click_part, engine, menu, plays, put_clip, sent,
};
use super::*;
use sounder_engine::OrderStatus;

fn names(harness: &Harness<'static, SounderApp>) -> Vec<String> {
    let scenes = controller(harness).project().scenes().iter();
    scenes.map(|s| s.name.clone()).collect()
}

/// The rectangle of the cell of a line, by its place left of the grid.
fn line(harness: &Harness<'static, SounderApp>, track: TrackId, row: usize) -> Rect {
    let slot = cell(harness, track, row);
    slot.translate(egui::vec2(-slot.width() - 4.0, 0.0))
}

/// Open the menu of a line and click through the items `path`.
fn line_menu(
    harness: &mut Harness<'static, SounderApp>,
    track: TrackId,
    row: usize,
    path: &[&str],
) {
    let at = line(harness, track, row).center_top() + egui::vec2(0.0, 8.0);
    right_click(harness, at);
    frames(harness, 3);
    for (index, label) in path.iter().enumerate() {
        let nodes = harness.query_all_by(|node| {
            let text = node.label().unwrap_or_default();
            text.trim_end_matches('⏵').trim_end() == *label
        });
        let rect = nodes.map(|node| node.rect()).next_back();
        let rect = rect.unwrap_or_else(|| panic!("no menu item {label}"));
        click_at(harness, rect.center(), Modifiers::NONE);
        frames(harness, if index + 1 == path.len() { 3 } else { 6 });
    }
}

/// Click the item `label` of the open menu or window.
fn pick(harness: &mut Harness<'static, SounderApp>, label: &str) {
    let rect = *rects_of(harness, label).last().expect(label);
    click_at(harness, rect.center(), Modifiers::NONE);
    frames(harness, 3);
}

/// L-1, L-3: a new line gets its name with one click in the first free row, a
/// second verse gets the number, and the menu and the rename window have the names.
#[test]
fn lines_get_their_names_from_the_list() {
    let (mut harness, [drums, synth, _]) = cells_window();
    for name in ["Intro", "Verse"] {
        pick(&mut harness, "+ line…");
        pick(&mut harness, name);
    }
    assert_eq!(names(&harness), ["Intro", "Verse"]);
    put_clip(controller_mut(&mut harness), synth, 1);
    frames(&mut harness, 2);
    line_menu(&mut harness, drums, 1, &["Duplicate"]);
    assert_eq!(names(&harness), ["Intro", "Verse", "Verse 2"]);
    assert!(controller(&harness).project().slot(synth, 2).is_some());
    line_menu(&mut harness, drums, 1, &["Insert below", "Chorus"]);
    line_menu(&mut harness, drums, 3, &["Rename", "Outro"]);
    assert_eq!(names(&harness), ["Intro", "Verse", "Chorus", "Outro"]);
    line_menu(&mut harness, drums, 3, &["Move up"]);
    line_menu(&mut harness, drums, 3, &["Delete"]);
    assert_eq!(names(&harness), ["Intro", "Verse", "Outro"]);
    // The rename window: a click on a name, or typed text.
    line_menu(&mut harness, drums, 2, &["Rename", "Other name…"]);
    pick(&mut harness, "Break");
    assert_eq!(names(&harness)[2], "Break");
    line_menu(&mut harness, drums, 2, &["Rename", "Other name…"]);
    press_key(&mut harness, Key::A, Modifiers::COMMAND);
    type_text(&mut harness, "Solo part");
    click_exact(&mut harness, "OK");
    frames(&mut harness, 2);
    assert_eq!(names(&harness)[2], "Solo part");
}

/// L-2, L-4: the repeats and the state of the order show in the cells of the
/// lines, and nothing moves.
#[test]
fn the_lines_play_in_order_and_show_it() {
    let (mut harness, [drums, synth, _]) = cells_window();
    for row in 0..3 {
        put_clip(controller_mut(&mut harness), synth, row);
    }
    frames(&mut harness, 2);
    let places = |h: &Harness<'static, SounderApp>| {
        [0, 1, 2].map(|row| (cell(h, drums, row), rects_of(h, "▶ In order")))
    };
    let before = places(&harness);
    line_menu(&mut harness, drums, 1, &["Length and repeats", "×2"]);
    assert_eq!(controller(&harness).project().scenes()[1].repeats, 2);
    let texts = cell_texts(&harness, line(&harness, drums, 1));
    assert!(texts.contains(&"4 bars ×2".to_owned()), "{texts:?}");

    sent(&mut harness);
    pick(&mut harness, "▶ In order");
    assert!(sent(&mut harness).contains("PlayLines(Some(0))"));
    engine(&mut harness, 5.0 * BAR, &[(synth, plays(1))]);
    let order = OrderStatus {
        next: Some(2),
        pass: 1,
    };
    controller_mut(&mut harness).report_line_for_tests(Some(1), Some(order));
    frames(&mut harness, 2);
    let texts = |h: &Harness<'static, SounderApp>, row| cell_texts(h, line(h, drums, row));
    assert!(texts(&harness, 1).contains(&"2/2".to_owned()));
    assert!(texts(&harness, 2).contains(&"next".to_owned()));
    assert!(!texts(&harness, 0).contains(&"next".to_owned()));
    assert_eq!(places(&harness), before);
    // The second click ends the order, and the music goes on.
    pick(&mut harness, "▶ In order");
    let commands = sent(&mut harness);
    assert!(commands.contains("LeaveOrder") && !commands.contains("Stop"));
    // While a line plays, the button goes on from it.
    controller_mut(&mut harness).report_line_for_tests(Some(1), None);
    frames(&mut harness, 2);
    pick(&mut harness, "▶ In order");
    assert!(sent(&mut harness).contains("PlayLines(None)"));
    line_menu(&mut harness, drums, 2, &["Play in order from here"]);
    assert!(sent(&mut harness).contains("PlayLines(Some(2))"));
}

/// L-5: one click makes the song and shows it. With an arrangement, the window
/// asks: at the end, or replace. Ctrl+Z takes one step back.
#[test]
fn make_song_shows_the_arrangement_and_asks_before_it_replaces() {
    let (mut harness, [_, synth, _]) = cells_window();
    for row in 0..2 {
        put_clip(controller_mut(&mut harness), synth, row);
    }
    let clips = |h: &Harness<'static, SounderApp>| {
        controller(h).project().track(synth).unwrap().clips.len()
    };
    frames(&mut harness, 2);
    pick(&mut harness, "Make song");
    assert_eq!(harness.state().view, View::Arrangement);
    assert_eq!(clips(&harness), 2);
    assert_eq!(harness.state().arrangement.selection().len(), 2);
    assert!(shows_text(
        &harness,
        "2 lines are in the arrangement: 2 clips"
    ));

    let again = |h: &mut Harness<'static, SounderApp>, choice: &str| {
        h.state_mut().view = View::Session;
        frames(h, 3);
        pick(h, "Make song");
        assert!(shows_text(h, "Replace removes 2 clips and 2 locators."));
        pick(h, choice);
    };
    again(&mut harness, "Cancel");
    assert_eq!(clips(&harness), 2);
    again(&mut harness, "At the end, from bar 9");
    pick(&mut harness, "Make song");
    assert_eq!(clips(&harness), 4);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(clips(&harness), 2);
    again(&mut harness, "Replace the arrangement");
    pick(&mut harness, "Make song");
    assert_eq!(clips(&harness), 2);
    let locators = &controller(&harness).project().song().locators;
    assert_eq!(locators.len(), 2);
}

/// Drag from `from` in the Session over the Arrangement tab, rest there until the
/// tab opens, and release over the clip row of `track` at `tick`.
fn drag_to_timeline(
    harness: &mut Harness<'static, SounderApp>,
    from: Pos2,
    track: TrackId,
    tick: f64,
) {
    let tab = rects_of(harness, "Arrangement")[0].center();
    harness.state_mut().view = View::Arrangement;
    frames(harness, 3);
    let to = row_point(harness, track, tick);
    harness.state_mut().view = View::Session;
    frames(harness, 3);
    drag_with_rest(harness, (from, tab, to), 30);
    assert_eq!(harness.state().view, View::Arrangement);
}

/// L-8: a line and a block of cells go onto the timeline with a drag over the tab.
#[test]
fn a_line_and_a_block_of_cells_drag_onto_the_timeline() {
    let (mut harness, [drums, synth, _]) = cells_window();
    for (track, row) in [(drums, 0), (synth, 0), (synth, 1)] {
        put_clip(controller_mut(&mut harness), track, row);
    }
    frames(&mut harness, 2);
    let starts = |h: &Harness<'static, SounderApp>, track| -> Vec<f64> {
        let clips = &controller(h).project().track(track).unwrap().clips;
        clips.iter().map(|c| c.start() / BAR).collect()
    };
    let from = line(&harness, drums, 0).center_top() + egui::vec2(0.0, 8.0);
    drag_to_timeline(&mut harness, from, drums, 1.1 * BAR);
    assert_eq!(
        (starts(&harness, drums), starts(&harness, synth)),
        (vec![1.0], vec![1.0])
    );
    let locators = &controller(&harness).project().song().locators;
    assert_eq!(locators.len(), 1);
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    harness.state_mut().view = View::Session;
    frames(&mut harness, 3);
    assert!(starts(&harness, drums).is_empty());

    // The block: both rows of the two tracks. The clips keep their tracks.
    harness
        .state_mut()
        .session
        .select_block(&[drums, synth], 0..2);
    frames(&mut harness, 2);
    let from = cell(&harness, synth, 0).center_top() + egui::vec2(0.0, 8.0);
    drag_to_timeline(&mut harness, from, drums, 2.0 * BAR);
    assert_eq!(starts(&harness, drums), [2.0]);
    assert_eq!(starts(&harness, synth), [2.0, 6.0]);
    assert_eq!(harness.state().arrangement.selection().len(), 3);
}

/// L-6, L-8: the menus of a cell, of a line and of a section.
#[test]
fn menus_copy_to_the_arrangement_and_a_section_comes_back() {
    let (mut harness, [drums, synth, _]) = cells_window();
    pick(&mut harness, "+ line…");
    pick(&mut harness, "Verse");
    put_clip(controller_mut(&mut harness), synth, 0);
    frames(&mut harness, 2);
    menu(
        &mut harness,
        (synth, 0),
        &["To the arrangement, at the end"],
    );
    assert_eq!(harness.state().view, View::Arrangement);
    harness.state_mut().view = View::Session;
    frames(&mut harness, 3);
    line_menu(&mut harness, drums, 0, &["To the arrangement, at the end"]);
    let starts = |h: &Harness<'static, SounderApp>| -> Vec<f64> {
        let clips = &controller(h).project().track(synth).unwrap().clips;
        clips.iter().map(|c| c.start() / BAR).collect()
    };
    assert_eq!(starts(&harness), [0.0, 4.0]);
    assert!(shows_text(
        &harness,
        "Line \"Verse\" is in the arrangement: 1 clip in bars 5 to 8."
    ));

    let sections = controller(&harness).sections();
    let bar = harness
        .state()
        .arrangement
        .section_rect(sections.last().unwrap());
    right_click(&mut harness, bar.center());
    frames(&mut harness, 3);
    click_label(&mut harness, "To the Session");
    frames(&mut harness, 3);
    assert_eq!(harness.state().view, View::Session);
    assert_eq!(names(&harness), ["Verse", "Verse 2"]);
    assert_eq!(controller(&harness).slot_bars(synth, 1), Some(4.0));
}

/// L-0: a cell of a group offers nothing to add. The stop mark stays.
#[test]
fn a_group_has_no_clips_to_add() {
    let (mut harness, [drums, synth, _]) = cells_window();
    let group = controller_mut(&mut harness)
        .group_tracks(&[drums, synth])
        .unwrap();
    frames(&mut harness, 3);
    let at = cell(&harness, group, 0);
    assert_eq!(cell_texts(&harness, at), ["■"]);
    click_at(&mut harness, at.center(), Modifiers::NONE);
    press_key(&mut harness, Key::N, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(controller(&harness).project().scenes().is_empty());
    sent(&mut harness);
    click_part(&mut harness, at, "■");
    assert!(sent(&mut harness).contains("PressSlot"));
    menu(&mut harness, (group, 0), &["Stop the group"]);
    assert!(!shows_text(&harness, "Load sample"));
}

/// The header row and the cells keep their places in all themes and at 125 %, and
/// the texts of the line column stay in their cells.
#[test]
fn the_line_column_fits_in_all_themes_and_sizes() {
    for (theme, zoom) in [
        (crate::settings::Theme::Dark, 1.0),
        (crate::settings::Theme::Light, 1.25),
        (crate::settings::Theme::HighContrast, 1.25),
    ] {
        let (mut harness, [drums, synth, _]) = cells_window();
        put_clip(controller_mut(&mut harness), synth, 0);
        controller_mut(&mut harness)
            .set_scene_repeats(0, 32)
            .unwrap();
        controller_mut(&mut harness)
            .set_scene_bars(0, Some(128))
            .unwrap();
        harness
            .state_mut()
            .update_settings(move |s| s.theme = theme);
        scale_interface(&mut harness, zoom);
        let column = line(&harness, drums, 0);
        for label in ["▶ In order", "Make song"] {
            let rect = rects_of(&harness, label)[0];
            assert!(
                column.x_range().contains(rect.left()) && column.x_range().contains(rect.right()),
                "{label}"
            );
            assert!(rect.bottom() <= column.top(), "{label} covers line 1");
        }
        let order = OrderStatus {
            next: Some(0),
            pass: 31,
        };
        engine(&mut harness, BAR, &[(synth, plays(0))]);
        controller_mut(&mut harness).report_line_for_tests(Some(0), Some(order));
        frames(&mut harness, 2);
        let texts = texts_in(&harness, column.expand(1.0));
        for text in ["128 bars ×32", "32/32"] {
            assert!(texts.iter().any(|(t, _)| t == text), "{text}: {texts:?}");
        }
    }
}
