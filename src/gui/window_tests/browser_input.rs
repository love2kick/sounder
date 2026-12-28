//! Window tests of the clicks in a row of the browser: who gets a click where two areas meet or
//! overlap (phase 210).

use super::browser_walk::{
    click_row, hits_window, list, playing, row, row_name, starts, wait_starts,
};
use super::mixer::Window;
use super::*;

fn right_click(harness: &mut Window, at: Pos2) {
    let events = ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1);
    play(harness, events);
    frames(harness, 3);
}

fn selected(harness: &Window) -> Option<String> {
    let key = harness.state().browser.selected_row()?;
    Some(crate::browser::key_name(key))
}

/// The marks "✓" and "◆" have their own cells at the right end of a row. A click there does not
/// select the row and plays nothing. The name selects it, and the badge at the left does not.
#[test]
fn the_cells_of_a_row_share_no_click() {
    let mut harness = hits_window("parts", 4, |s| s.heard_marks = true);
    let name = |n: usize| row_name("parts", n);
    click_row(&mut harness, &name(0));
    wait_starts(&mut harness, 1);
    assert_eq!(selected(&harness), Some(name(0)));
    let at = row(&harness, &name(2)).unwrap();
    let right = list(&harness).right();
    let mut others = vec![Pos2::new(at.left() - 12.0, at.center().y)];
    // The cells are 16 points wide and end at the right end of the list.
    let mut x = at.right() + 6.0;
    while x < right - 14.0 {
        others.push(Pos2::new(x, at.center().y));
        x += 8.0;
    }
    assert!(others.len() > 3);
    for place in others {
        click_at(&mut harness, place, Modifiers::NONE);
        frames(&mut harness, 4);
        assert_eq!(selected(&harness), Some(name(0)), "{place:?}");
        // A new preview changes this name at once, its sound can start later.
        assert_eq!(playing(&harness), Some(name(0)), "{place:?}");
        right_click(&mut harness, place);
        assert!(rects_of(&harness, "Add to a new track").is_empty());
    }
    assert_eq!(starts(&harness), 1);
    // The edges of the name.
    let edges = [
        at.left_top() + Vec2::splat(1.0),
        at.right_bottom() - Vec2::splat(1.0),
    ];
    for (n, place) in edges.into_iter().enumerate() {
        click_row(&mut harness, &name(0));
        wait_starts(&mut harness, 2 * n + 2);
        click_at(&mut harness, place, Modifiers::NONE);
        wait_starts(&mut harness, 2 * n + 3);
        assert_eq!(selected(&harness), Some(name(2)), "{place:?}");
        assert_eq!(playing(&harness), Some(name(2)), "{place:?}");
    }
}

/// An open menu is over the rows: a click on its item does not select or play the row under it.
#[test]
fn an_open_menu_takes_the_click_from_the_row_under_it() {
    let mut harness = hits_window("under", 12, |_| {});
    click_row(&mut harness, &row_name("under", 0));
    wait_starts(&mut harness, 1);
    let at = row(&harness, &row_name("under", 2)).unwrap().center();
    right_click(&mut harness, at);
    let item = nearest_rect(&harness, "Add to favorites", at);
    let item = item.left_center() + Vec2::new(6.0, 0.0);
    let under =
        (3..12).any(|n| row(&harness, &row_name("under", n)).is_some_and(|r| r.contains(item)));
    assert!(under, "the item is over a row");
    click_at(&mut harness, item, Modifiers::NONE);
    frames(&mut harness, 4);
    assert_eq!(selected(&harness), Some(row_name("under", 0)));
    assert_eq!(playing(&harness), Some(row_name("under", 0)));
    assert_eq!(starts(&harness), 1);
    let favorites = &harness.state().settings.saved().favorites;
    assert_eq!(favorites.len(), 1);
    assert!(favorites[0].contains(&row_name("under", 2)));
}

/// "Clear" and "Compare" are over the header of "Candidates": they do not fold the section, and
/// the rest of the header does.
#[test]
fn the_buttons_of_the_candidates_are_over_the_header() {
    let mut harness = hits_window("head", 4, |s| s.browser_preview = false);
    click_row(&mut harness, &row_name("head", 1));
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    frames(&mut harness, 4);
    let rows = |h: &Window| {
        let list = list(h);
        let mut rects = rects_of(h, &row_name("head", 1));
        rects.retain(|r| list.contains(r.center()));
        rects.len()
    };
    assert_eq!(rows(&harness), 2);
    let header = labels_with(&harness, "Candidates (");
    let header = rects_of(&harness, &header[0])[0];
    let compare = rects_of(&harness, "Compare")[0];
    assert!(header.y_range().contains(compare.center().y));
    click_at(&mut harness, compare.center(), Modifiers::NONE);
    frames(&mut harness, 4);
    assert!(harness.state().browser.compares());
    click_exact(&mut harness, "Compare");
    frames(&mut harness, 4);
    assert_eq!(rows(&harness), 2, "the section is open");
    click_at(&mut harness, header.center(), Modifiers::NONE);
    frames(&mut harness, 12);
    assert_eq!(rows(&harness), 1, "the section is closed");
}
