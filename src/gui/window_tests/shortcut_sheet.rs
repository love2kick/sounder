//! Window tests of the cheat sheet and the Help menu (phase 255).

use super::mixer::Window;
use egui::vec2;

use super::*;

const TITLE: &str = "Keyboard shortcuts";

/// Open the sheet from the Help menu.
pub(super) fn open_sheet(harness: &mut Window) {
    open_menu(harness);
    click_label(harness, TITLE);
    frames(harness, 4);
    assert!(harness.state().sheet.open);
}

/// Open the Help menu at the top. The status bar has a button with the same name.
pub(super) fn open_menu(harness: &mut Window) {
    let menu = rects_of(harness, "Help")
        .into_iter()
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .expect("the menu Help shows");
    click_at(harness, menu.center(), Modifiers::NONE);
    frames(harness, 3);
}

/// Give the rectangle of the sheet.
fn sheet(harness: &Window) -> Rect {
    let rect = harness.ctx.memory(|m| m.area_rect(window_id(TITLE)));
    rect.expect("the sheet shows")
}

/// The text beside the search field: the first text of the sheet.
const FIRST: &str = "Point at a line for the details.";

/// Give the painted texts of the sheet, without those of the views under it.
fn sheet_texts(harness: &Window) -> Vec<(String, Rect)> {
    let all = texts_in(harness, sheet(harness)).into_iter();
    all.skip_while(|(text, _)| text != FIRST).collect()
}

/// Give the place of the line or the heading `label` of the sheet.
fn line(harness: &Window, label: &str) -> Option<Rect> {
    let mut texts = sheet_texts(harness).into_iter();
    texts.find(|(text, _)| text == label).map(|(_, rect)| rect)
}

/// Type `text` into the search of the sheet.
pub(super) fn search(harness: &mut Window, text: &str) {
    let at = sheet(harness).left_top() + vec2(60.0, 48.0);
    click_at(harness, at, Modifiers::NONE);
    type_text(harness, text);
    frames(harness, 4);
}

#[test]
fn the_search_shows_only_the_lines_with_the_words() {
    let mut harness = window();
    open_sheet(&mut harness);
    assert!(line(&harness, "Metronome").is_some());
    search(&mut harness, "locator");
    assert!(line(&harness, "Add locator").is_some());
    assert!(line(&harness, "Metronome").is_none());
    // The button ✕ is beside the text.
    let clear = line(&harness, FIRST).unwrap().left_center() - vec2(18.0, 0.0);
    click_at(&mut harness, clear, Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(line(&harness, "Metronome").is_some());
}

#[test]
fn the_group_of_the_active_view_is_the_first() {
    let mut harness = window();
    open_sheet(&mut harness);
    for (view, group) in [
        (View::Arrangement, "Arrangement"),
        (View::Mixer, "Tracks and mixer"),
        (View::Session, "Session"),
    ] {
        harness.state_mut().view = view;
        frames(&mut harness, 3);
        let at = line(&harness, group).expect("the group shows").min;
        let play = line(&harness, "Play and record")
            .expect("the group shows")
            .min;
        assert!(
            at.x < play.x && (at.y - play.y).abs() < 6.0,
            "{group} {at:?} {play:?}"
        );
    }
}

/// The sheet stays open beside the work: the keys go to the program.
#[test]
fn the_keys_of_the_program_work_while_the_sheet_is_open() {
    let mut harness = window();
    open_sheet(&mut harness);
    let metronome = |h: &Window| controller(h).settings().metronome;
    let before = metronome(&harness);
    press_key(&mut harness, Key::M, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_ne!(metronome(&harness), before);
    // A click on the sheet does not take the keys.
    let heading = line(&harness, "Play and record").unwrap().center();
    click_at(&mut harness, heading, Modifiers::NONE);
    press_key(&mut harness, Key::M, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(metronome(&harness), before);
    assert!(harness.state().sheet.open);
    press_key(&mut harness, Key::Tab, Modifiers::NONE);
    assert_eq!(harness.state().view, View::Arrangement);
    // Only the search field takes the letters and Space.
    controller_mut(&mut harness).sent.clear();
    search(&mut harness, "m ");
    assert!(controller(&harness).sent.is_empty());
    click_at(&mut harness, heading, Modifiers::NONE);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    assert!(!harness.state().sheet.open);
}

/// The sheet is inside the window, its lines do not cover each other, and the most used groups
/// show without a scroll. The interface size and the theme do not change this.
#[test]
fn the_sheet_fits_a_small_screen() {
    for (theme, zoom) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.0),
        (Theme::HighContrast, 1.5),
    ] {
        let mut harness = window();
        harness.set_size(vec2(1366.0, 768.0) / zoom);
        settings::apply_theme(&harness.ctx, theme);
        scale_interface(&mut harness, zoom);
        harness.state_mut().view = View::Arrangement;
        open_sheet(&mut harness);
        let area = sheet(&harness);
        let about = format!("{theme:?} {zoom}");
        assert!(harness.ctx.content_rect().contains_rect(area), "{about}");
        let mut groups = vec!["Arrangement", "Play and record"];
        if zoom == 1.0 {
            groups.extend(["Edit", "Session", "Notes in the clip editor", "Project"]);
        }
        for group in groups {
            let heading = line(&harness, group).unwrap_or_else(|| panic!("{about}: {group}"));
            assert!(area.contains_rect(heading), "{about}: {group}");
        }
        assert_eq!(overlaps(&sheet_texts(&harness)), [], "{about}");
    }
}

/// The search and the pointer do not move the lines of the page.
#[test]
fn the_lines_keep_their_places() {
    let mut harness = window();
    open_sheet(&mut harness);
    let names = ["Undo", "Metronome", "Save", "Launch"];
    let places = |h: &Window| names.map(|name| line(h, name));
    let before = places(&harness);
    assert!(before.iter().all(Option::is_some));
    hover(&mut harness, before[1].unwrap().center());
    press_key(&mut harness, Key::M, Modifiers::COMMAND);
    frames(&mut harness, 10);
    assert_eq!(places(&harness), before);
}

#[test]
fn the_help_menu_opens_the_windows() {
    let mut harness = window();
    open_menu(&mut harness);
    click_label(&mut harness, "Help window");
    frames(&mut harness, 2);
    assert!(harness.state().help.open);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    open_menu(&mut harness);
    click_exact(&mut harness, "What's new");
    frames(&mut harness, 3);
    assert!(harness.state().whats_new.open);
}

#[test]
fn the_palette_opens_the_sheet() {
    let mut harness = window();
    press_key(&mut harness, Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
    frames(&mut harness, 3);
    let typed = egui::Event::Text("keyboard shortcuts".into());
    play(&mut harness, vec![vec![typed]].into());
    frames(&mut harness, 3);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(harness.state().sheet.open);
}
