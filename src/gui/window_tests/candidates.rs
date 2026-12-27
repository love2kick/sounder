//! Window tests of the candidates of the browser (phase 193): put rows aside with Right,
//! compare them with Shift+Right, throw the weaker ones out with Left.

use super::browser_walk::{click_row, hits_window, list, marks, playing, row, row_name, starts};
use super::mixer::Window;
use super::try_sample::{click_swap, key, swap_window, tells, tried, wait_try};
use super::*;

/// The marks "◆" in the browser.
fn diamonds(harness: &Window) -> Vec<Rect> {
    let texts = texts_in(harness, list(harness)).into_iter();
    texts.filter(|(t, _)| t == "◆").map(|(_, r)| r).collect()
}

/// The names of the visible rows of `name` in their order. A row can show two times.
fn shown(harness: &Window, name: &str) -> Vec<String> {
    let mut texts = texts_in(harness, list(harness));
    let row = |t: &str| t.starts_with(&format!("{name}_hit_"));
    texts.retain(|(t, r)| row(t) && row_place(harness, *r));
    texts.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    texts.into_iter().map(|(t, _)| t).collect()
}

/// Tell if a text is in the list, not in the lines over or under it.
fn row_place(harness: &Window, rect: Rect) -> bool {
    let list = list(harness);
    rect.top() > list.top() + 60.0 && rect.bottom() < list.bottom() - browser::FOOTER_HEIGHT
}

fn candidates(harness: &Window) -> &[String] {
    controller(harness).candidates().keys()
}

fn selected(harness: &Window) -> Option<String> {
    let browser = harness.state().browser.selected_row()?;
    Some(crate::browser::key_name(browser))
}

/// Put the rows `numbers` aside, each with a click and Right.
fn put_aside(harness: &mut Window, name: &str, numbers: &[usize]) {
    for &n in numbers {
        // The last row of the name is the one in its folder.
        let mut rows = rects_of(harness, &row_name(name, n));
        rows.retain(|r| row_place(harness, *r));
        rows.sort_by(|a, b| a.top().total_cmp(&b.top()));
        let at = rows.last().expect("the row shows").center();
        click_at(harness, at, Modifiers::NONE);
        frames(harness, 2);
        key(harness, Key::ArrowRight);
    }
}

fn compare(harness: &mut Window) {
    press_key(harness, Key::ArrowRight, Modifiers::SHIFT);
    frames(harness, 3);
}

/// Acceptance test 1: Right adds and Left removes. An add plays nothing. The settings
/// keep the list, and a view keeps its keys.
#[test]
fn right_puts_a_row_aside_and_left_takes_it_back() {
    let mut harness = hits_window("aside", 5, |s| s.browser_preview = false);
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(candidates(&harness).is_empty(), "the list has no keys");
    put_aside(&mut harness, "aside", &[1, 3]);
    assert_eq!(candidates(&harness).len(), 2);
    assert_eq!(starts(&harness), 0);
    // The section is first. Each candidate has a mark in both of its rows.
    let header = rects_of(&harness, "Candidates (2)")[0];
    let rows = shown(&harness, "aside");
    assert_eq!(rows[..3], [1, 3, 0].map(|n| row_name("aside", n)));
    assert!(header.bottom() <= row(&harness, &rows[0]).unwrap().top());
    assert_eq!(diamonds(&harness).len(), 4);
    let saved = |h: &Window| h.state().settings.saved().candidates.clone();
    assert_eq!(saved(&harness), candidates(&harness));
    // Right on a candidate changes nothing. The selection is still the row in the folder:
    // Down goes to the row after it.
    key(&mut harness, Key::ArrowRight);
    assert_eq!(candidates(&harness).len(), 2);
    key(&mut harness, Key::ArrowDown);
    assert_eq!(selected(&harness), Some(row_name("aside", 4)));
    key(&mut harness, Key::ArrowUp);
    key(&mut harness, Key::ArrowLeft);
    assert!(has_text(&harness, "Candidates (1)"));
    assert_eq!(selected(&harness), Some(row_name("aside", 3)));
    assert_eq!(saved(&harness).len(), 1);
    assert_eq!(controller(&harness).history_depth(), 0);
}

fn has_text(harness: &Window, text: &str) -> bool {
    texts_in(harness, list(harness))
        .iter()
        .any(|(t, _)| t == text)
}

/// Acceptance test 2: a compare of three rows, with "Preview" off.
#[test]
fn a_compare_goes_around_until_one_is_left() {
    let mut harness = hits_window("duel", 6, |s| s.browser_preview = false);
    let name = |n| row_name("duel", n);
    put_aside(&mut harness, "duel", &[1, 2, 4]);
    click_row(&mut harness, &name(5));
    frames(&mut harness, 2);
    let before = shown(&harness, "duel");
    compare(&mut harness);
    assert_eq!(shown(&harness, "duel"), [1, 2, 4].map(name));
    let steps = [(1, "1 of 3"), (2, "2 of 3"), (4, "3 of 3"), (1, "1 of 3")];
    for (count, (n, place)) in steps.into_iter().enumerate() {
        if place != "1 of 3" || starts(&harness) == 3 {
            key(&mut harness, Key::ArrowDown);
        }
        // The file is known before its sound starts: a next row would take its place.
        wait_for(&mut harness, "the sound", |h| {
            playing(h) == Some(name(n)) && starts(h) > count
        });
        frames(&mut harness, 2);
        assert!(has_text(&harness, place), "{place}");
        assert_eq!(selected(&harness), Some(name(n)));
    }
    assert_eq!(starts(&harness), 4);
    key(&mut harness, Key::ArrowUp);
    assert_eq!(selected(&harness), Some(name(4)));
    // Left at the last row goes to the first one, which plays.
    key(&mut harness, Key::ArrowLeft);
    wait_for(&mut harness, "the sound", |h| playing(h) == Some(name(1)));
    assert_eq!(shown(&harness, "duel"), [1, 2].map(name));
    assert!(!tells(&harness, "One candidate is left"));
    key(&mut harness, Key::ArrowLeft);
    wait_for(&mut harness, "the sound", |h| playing(h) == Some(name(2)));
    assert!(has_text(&harness, "1 of 1"));
    assert!(tells(&harness, "One candidate is left. Enter uses it."));
    // The settings keep the row from before the compare.
    let state = &harness.state().browser;
    assert!(!state.is_unsaved(harness.state().settings.saved()) || state.compares());
    // Esc: the old list, the old row and no sound. The list has the keys.
    key(&mut harness, Key::Escape);
    assert_eq!(selected(&harness), Some(name(5)));
    assert_eq!(shown(&harness, "duel").len(), before.len() - 2);
    assert!(controller(&harness).preview_file().is_none());
    assert!(harness.state().browser.takes_keys());
    // Shift+Right starts and ends it too. The last Left ends it.
    compare(&mut harness);
    assert!(harness.state().browser.compares());
    compare(&mut harness);
    assert!(!harness.state().browser.compares());
    compare(&mut harness);
    key(&mut harness, Key::ArrowLeft);
    assert!(!harness.state().browser.compares() && candidates(&harness).is_empty());
    assert_eq!(selected(&harness), Some(name(5)));
    compare(&mut harness);
    assert!(tells(&harness, "No candidates yet."));
}

/// A held Left removes one row, not all.
#[test]
fn a_held_left_removes_one_candidate() {
    let mut harness = hits_window("held", 4, |_| {});
    put_aside(&mut harness, "held", &[0, 1, 2]);
    compare(&mut harness);
    let press = |repeat| egui::Event::Key {
        key: Key::ArrowLeft,
        physical_key: None,
        pressed: true,
        repeat,
        modifiers: Modifiers::NONE,
    };
    play(
        &mut harness,
        VecDeque::from([vec![press(false)], vec![press(true)], vec![press(true)]]),
    );
    frames(&mut harness, 3);
    assert_eq!(candidates(&harness).len(), 2);
}

/// Acceptance test 3: the limit, "Clear" and "Undo". The menu adds and removes too.
#[test]
fn the_limit_the_menu_and_clear_with_undo() {
    let mut harness = hits_window("limit", 4, |s| {
        s.browser_preview = false;
        // Files that are gone: they show no row and stay in the settings.
        s.candidates = (0..31).map(|n| format!("sample:/gone/{n}.wav")).collect();
    });
    assert!(!tells(&harness, "Candidates ("));
    let menu = |harness: &mut Window, n: usize, item: &str| {
        let mut rows = rects_of(harness, &row_name("limit", n));
        rows.retain(|r| list(harness).contains(r.center()));
        let at = rows.last().unwrap().center();
        let click = ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1);
        play(harness, click);
        frames(harness, 2);
        click_exact(harness, item);
        frames(harness, 3);
    };
    menu(&mut harness, 0, "Add to candidates");
    assert_eq!(candidates(&harness).len(), 32);
    click_row(&mut harness, &row_name("limit", 1));
    frames(&mut harness, 2);
    let mut rows = rects_of(&harness, &row_name("limit", 1));
    rows.retain(|r| list(&harness).contains(r.center()));
    key(&mut harness, Key::ArrowRight);
    assert_eq!(candidates(&harness).len(), 32);
    assert!(tells(
        &harness,
        "Candidates is full (32). Remove one first."
    ));
    menu(&mut harness, 0, "Remove from candidates");
    assert_eq!(candidates(&harness).len(), 31);
    // "Clear" removes also the files that are gone.
    menu(&mut harness, 1, "Add to candidates");
    let all = candidates(&harness).to_vec();
    click_exact(&mut harness, "Clear");
    frames(&mut harness, 3);
    assert!(candidates(&harness).is_empty() && !tells(&harness, "Candidates ("));
    assert!(harness.state().settings.saved().candidates.is_empty());
    assert_eq!(rects_of(&harness, "32 candidates removed").len(), 1);
    click_exact(&mut harness, "Undo");
    frames(&mut harness, 3);
    assert_eq!(candidates(&harness), all);
    assert_eq!(harness.state().settings.saved().candidates, all);
    // The button starts the compare and gives the keys to the list.
    harness.state_mut().browser.set_keys(false);
    click_exact(&mut harness, "Compare");
    frames(&mut harness, 3);
    assert!(harness.state().browser.compares() && harness.state().browser.takes_keys());
    assert!(has_text(&harness, "1 of 1"));
    click_exact(&mut harness, "Compare");
    frames(&mut harness, 3);
    assert!(!harness.state().browser.compares());
}

/// The search goes past the candidates, and a new search ends a compare.
#[test]
fn a_search_does_not_filter_or_select_the_candidates() {
    let mut harness = hits_window("seek", 4, |s| s.browser_preview = false);
    put_aside(&mut harness, "seek", &[3]);
    compare(&mut harness);
    press_key(&mut harness, Key::F, Modifiers::COMMAND);
    press_key(&mut harness, Key::A, Modifiers::COMMAND);
    type_text(&mut harness, "00001");
    frames(&mut harness, 3);
    assert!(!harness.state().browser.compares());
    let rows = [3, 1].map(|n| row_name("seek", n));
    assert_eq!(shown(&harness, "seek"), rows);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(selected(&harness), Some(row_name("seek", 1)));
}

/// Acceptance test 4: a mark moves nothing, also in a list that is scrolled. The marks
/// and the buttons are clear in each theme and at 125 %.
#[test]
fn the_marks_and_the_section_keep_the_grid() {
    for zoom in [1.0, 1.25] {
        let mut harness = hits_window("grid", 60, |s| s.zoom = zoom);
        let name = |n| row_name("grid", n);
        let at = row(&harness, &name(1)).unwrap();
        click_row(&mut harness, &name(1));
        wait_for(&mut harness, "the mark", |h| marks(h).len() == 1);
        key(&mut harness, Key::ArrowRight);
        let mut rows = rects_of(&harness, &name(1));
        rows.retain(|r| list(&harness).contains(r.center()) && row_place(&harness, *r));
        assert_eq!(rows.len(), 2);
        for rect in rows {
            assert_eq!(rect.x_range(), at.x_range());
            // The heights come from the places: they differ by the rounding.
            assert!((rect.height() - at.height()).abs() < 0.01);
        }
        // "◆" is left of "✓", in both rows.
        let (heard, aside) = (marks(&harness), diamonds(&harness));
        assert_eq!((heard.len(), aside.len()), (2, 2));
        assert!(aside.iter().zip(&heard).all(|(a, h)| a.right() <= h.left()));

        // A scrolled list: each row keeps its rectangle.
        for _ in 0..55 {
            press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
        }
        frames(&mut harness, 3);
        let selected = selected(&harness).unwrap();
        let place = |h: &Window| -> Vec<_> {
            let texts = texts_in(h, list(h)).into_iter();
            texts.filter(|(t, _)| t.starts_with("grid_hit_")).collect()
        };
        let before = place(&harness);
        assert!(before.iter().any(|(t, _)| *t == selected) && before.len() > 5);
        for arrow in [Key::ArrowRight, Key::ArrowLeft] {
            key(&mut harness, arrow);
            frames(&mut harness, 2);
            let after = place(&harness);
            assert_eq!(after.len(), before.len(), "{arrow:?}");
            for (a, b) in after.iter().zip(&before) {
                assert!(
                    a.0 == b.0 && (a.1.top() - b.1.top()).abs() < 0.6,
                    "{a:?} {b:?}"
                );
            }
        }

        // Go up to the section, then to the compare.
        harness.state_mut().browser.set_search("grid_hit_0000");
        frames(&mut harness, 3);
        for theme in [Theme::Dark, Theme::Light, Theme::HighContrast] {
            settings::apply_theme(&harness.ctx, theme);
            for _ in 0..2 {
                frames(&mut harness, 2);
                assert!(!diamonds(&harness).is_empty());
                let texts = texts_in(&harness, list(&harness));
                for button in ["Compare", "Clear"] {
                    assert!(texts.iter().any(|(t, _)| t == button), "{button}");
                }
                assert_eq!(overlaps(&texts), [], "{theme:?} {zoom}");
                harness.state_mut().browser.toggle_compare();
            }
            let palette = theme::Palette::of_ctx(&harness.ctx);
            assert!(theme::contrast(palette.ok, palette.panel) >= 4.5);
        }
    }
}

/// The hot-swap of a pad: the list has only samples, a compare walks only through
/// samples, Enter keeps the last one, and Esc ends one thing at a time.
#[test]
fn a_hot_swap_compares_only_samples() {
    let (files, mut harness, track) = swap_window("swapduel", InstrumentKind::Drums, |s| {
        s.browser_preview = false;
        s.browser_search = "hit".into();
        s.candidates = vec!["effect:eq".into()];
    });
    let text = |h: &Window| controller(h).project_file_text();
    let (before, depth) = (text(&harness), controller(&harness).history_depth());
    let presets = |h: &Window| {
        let badges = texts_in(h, list(h)).into_iter();
        badges.filter(|(t, _)| t == "PRE" || t == "FX").count()
    };
    assert!(tells(&harness, "Candidates (1)") && presets(&harness) > 1);
    click_swap(&mut harness);
    assert_eq!(presets(&harness), 0);
    assert!(!tells(&harness, "Candidates ("));
    compare(&mut harness);
    assert!(tells(&harness, "No candidate fits this place."));

    put_aside(&mut harness, "swapduel", &[1, 2, 3]);
    click_row(&mut harness, &row_name("swapduel", 0));
    frames(&mut harness, 2);
    compare(&mut harness);
    // The effect is not in the walk, and the line tells it.
    wait_try(&mut harness, &files, 1);
    assert!(has_text(&harness, "1 of 3") && has_text(&harness, "+1"));
    assert!(tells(&harness, "Up, Down: try · Left: out"));
    for n in [2, 3, 1] {
        key(&mut harness, Key::ArrowDown);
        wait_try(&mut harness, &files, n);
    }
    assert_eq!(starts(&harness), 0, "no preview over the try");
    // Esc: the try, the compare, the hot-swap, the keys.
    key(&mut harness, Key::Escape);
    assert_eq!(text(&harness), before);
    assert!(harness.state().browser.compares());
    key(&mut harness, Key::Escape);
    assert!(!harness.state().browser.compares() && tells(&harness, "Hot-swap: "));
    assert_eq!(selected(&harness), Some(row_name("swapduel", 0)));
    key(&mut harness, Key::Escape);
    assert!(!tells(&harness, "Hot-swap: ") && harness.state().browser.takes_keys());
    assert!(tells(&harness, "Candidates (4)"));
    key(&mut harness, Key::Escape);
    assert!(!harness.state().browser.takes_keys());

    // Shift+Right ends the compare and its try.
    click_swap(&mut harness);
    compare(&mut harness);
    wait_for(&mut harness, "a try", |h| tried(h, &files).is_some());
    frames(&mut harness, 2);
    compare(&mut harness);
    assert!(controller(&harness).trying().is_none());
    assert_eq!(text(&harness), before);
    // Throw two out, and keep the last one with one undo step.
    compare(&mut harness);
    wait_for(&mut harness, "a try", |h| tried(h, &files).is_some());
    for _ in 0..2 {
        frames(&mut harness, 2);
        let last = tried(&harness, &files);
        key(&mut harness, Key::ArrowLeft);
        wait_for(&mut harness, "the next try", |h| {
            tried(h, &files).is_some_and(|n| Some(n) != last)
        });
    }
    frames(&mut harness, 2);
    assert!(tells(&harness, "One candidate is left. Enter uses it."));
    let last = tried(&harness, &files).unwrap();
    key(&mut harness, Key::Enter);
    let c = controller(&harness);
    assert_eq!(c.sample_file(track, 0), Some(files.path(last).as_path()));
    assert_eq!(c.history_depth(), depth + 1);
    assert!(!harness.state().browser.compares() && !tells(&harness, "Hot-swap: "));
    assert_eq!(candidates(&harness).len(), 2);
}
