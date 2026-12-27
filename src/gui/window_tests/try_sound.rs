//! Window tests of the try of a sound (phase 157): the window "Add instrument",
//! its replace mode, and the preview of presets in the browser.

use super::add_instrument::{
    bus_window, instrument, instrument_at, is_open, newest, order, window_rect,
};
use super::mixer::Window;
use super::*;

const TRY_KEYS: &str = "A to L: play notes";

/// Open "Add instrument" with the keys, after the selected track.
fn open_chooser(harness: &mut Window, after: TrackId) {
    harness.state_mut().selection.put_track(Some(after));
    frames(harness, 2);
    press_key(harness, Key::I, Modifiers::COMMAND | Modifiers::ALT);
    frames(harness, 2);
    assert!(is_open(harness));
}

/// Search for `text`, select the first row with Down and Up, and press Space.
fn try_first(harness: &mut Window, text: &str) {
    type_text(harness, text);
    press_key(harness, Key::ArrowDown, Modifiers::NONE);
    press_key(harness, Key::ArrowUp, Modifiers::NONE);
    space(harness);
    assert!(controller(harness).trying().is_some(), "no try of {text}");
}

/// Press Space with its text, as a keyboard does. A plugin loads some frames later.
fn space(harness: &mut Window) {
    let mut events = ui_driver::key_events(Key::Space, Modifiers::NONE);
    events[0].push(Event::Text(" ".into()));
    play(harness, events);
    frames(harness, 6);
}

fn text(harness: &Window) -> String {
    controller(harness).project_file_text()
}

fn depth(harness: &Window) -> usize {
    controller(harness).history_depth()
}

fn count(harness: &Window, command: &str) -> usize {
    let sent = controller(harness).sent.iter();
    sent.filter(|s| s.starts_with(command)).count()
}

/// Test 13 of the plan.
#[test]
fn space_tries_a_sound_and_esc_takes_it_back() {
    let (mut harness, [_, bass, ..]) = bus_window(View::Arrangement);
    let (tracks, steps, before) = (order(&harness), depth(&harness), text(&harness));
    open_chooser(&mut harness, bass);
    try_first(&mut harness, "sup");
    assert_eq!(order(&harness).len(), tracks.len() + 1);
    let new = newest(&harness);
    assert_eq!(instrument(&harness, new), "Supernova");
    assert_eq!(controller(&harness).keys_track(), Some(new));
    assert!(is_open(&harness), "the window stays");
    assert!(shows_text(&harness, "Trying: Supernova"));
    assert!(shows_text(&harness, TRY_KEYS));
    // The selection waits for the choice.
    assert_eq!(harness.state().selection.track(), Some(bass));
    assert_eq!(depth(&harness), steps);
    // A letter plays the sound and does not go into the search.
    let sent = count(&harness, "TrackNote");
    press_key(&mut harness, Key::A, Modifiers::NONE);
    frames(&mut harness, 1);
    let live = controller(&harness).sent.len();
    assert!(live > sent && is_open(&harness));
    assert!(shows_text(&harness, "Trying: Supernova"));
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(!is_open(&harness));
    assert_eq!(order(&harness), tracks);
    assert_eq!(depth(&harness), steps);
    assert_eq!(text(&harness), before);
    assert_eq!(harness.state().selection.track(), Some(bass));
}

#[test]
fn enter_keeps_the_sound_as_one_step_and_selects_its_track() {
    let (mut harness, [bus, bass, keys, voice]) = bus_window(View::Session);
    let steps = depth(&harness);
    open_chooser(&mut harness, bass);
    try_first(&mut harness, "sampler");
    assert!(shows_text(&harness, "This sound has no samples"));
    // The next row takes the same track.
    press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    space(&mut harness);
    assert_eq!(order(&harness).len(), 5);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 4);
    assert!(!is_open(&harness) && controller(&harness).trying().is_none());
    let new = newest(&harness);
    assert_eq!(order(&harness), [bus, bass, new, keys, voice]);
    assert_eq!(depth(&harness), steps + 1);
    assert_eq!(harness.state().selection.track(), Some(new));
    press_key(&mut harness, Key::Z, Modifiers::COMMAND);
    frames(&mut harness, 3);
    assert_eq!(order(&harness), [bus, bass, keys, voice]);
}

/// Enter on another row takes that row, not the sound of the try.
#[test]
fn enter_on_another_row_takes_the_row() {
    let (mut harness, [_, bass, ..]) = bus_window(View::Arrangement);
    let steps = depth(&harness);
    open_chooser(&mut harness, bass);
    try_first(&mut harness, "sampler");
    let field = window_rect(&harness);
    let search = texts_in(&harness, field);
    let search = search.iter().find(|(t, _)| t == "sampler").unwrap().1;
    // A click on the search gives the letters back to it.
    click_at(&mut harness, search.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!shows_text(&harness, TRY_KEYS));
    press_key(&mut harness, Key::A, Modifiers::COMMAND);
    type_text(&mut harness, "sup");
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 6);
    assert!(!is_open(&harness));
    assert_eq!(order(&harness).len(), 5);
    assert_eq!(instrument(&harness, newest(&harness)), "Supernova");
    assert_eq!(depth(&harness), steps + 1);
}

/// A search with two words keeps its space.
#[test]
fn space_in_a_search_text_is_a_space() {
    let (mut harness, [_, bass, ..]) = bus_window(View::Arrangement);
    open_chooser(&mut harness, bass);
    type_text(&mut harness, "supernova");
    space(&mut harness);
    type_text(&mut harness, "pad");
    frames(&mut harness, 2);
    assert!(controller(&harness).trying().is_none());
    assert!(shows_text(&harness, "supernova pad"));
}

/// The button "▶" tries the row of the replace mode. A click outside takes it back.
#[test]
fn a_click_outside_gives_the_old_instrument_back() {
    let (mut harness, [_, bass, ..]) = bus_window(View::Arrangement);
    let before = text(&harness);
    let at = instrument_at(&harness, bass);
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 3);
    click_exact(&mut harness, "Replace…");
    frames(&mut harness, 2);
    type_text(&mut harness, "sampler");
    frames(&mut harness, 2);
    let window = window_rect(&harness);
    let mut play = rects_of(&harness, "▶").into_iter();
    let play = play.rfind(|r| window.contains(r.center()));
    let row = play.expect("the button").center();
    click_at(&mut harness, row, Modifiers::NONE);
    frames(&mut harness, 4);
    assert_eq!(instrument(&harness, bass), "Sampler");
    assert_eq!(order(&harness).len(), 4, "no new track");
    assert_eq!(window_rect(&harness), window, "the window does not move");
    let outside = Pos2::new(window.right() + 40.0, window.bottom() + 20.0);
    click_at(&mut harness, outside, Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(!is_open(&harness));
    assert_eq!(text(&harness), before);
}

/// Search the browser for `name` in the place of the old search.
fn search_browser(harness: &mut Window, name: &str) {
    press_key(harness, Key::F, Modifiers::COMMAND);
    press_key(harness, Key::A, Modifiers::COMMAND);
    type_text(harness, name);
    press_key(harness, Key::Escape, Modifiers::NONE);
    frames(harness, 2);
}

/// Search the browser for each Synth v2 preset of `names` and click its row. The
/// last try stays while the person searches.
fn preview_rows(harness: &mut Window, names: &[&str]) {
    let browser = harness.state().browser.rect().unwrap();
    let place = |h: &Window, name: &str| {
        let mut rows = rects_of(h, name).into_iter();
        rows.find(|r| browser.contains(r.center()))
            .map(|r| r.center())
    };
    for name in names {
        let was = controller(harness).trying().is_some();
        search_browser(harness, name);
        assert_eq!(controller(harness).trying().is_some(), was);
        wait_for(harness, "the preset row", |h| place(h, name).is_some());
        let at = place(harness, name).unwrap();
        click_at(harness, at, Modifiers::NONE);
        frames(harness, 2);
        let line = format!("Trying {name}");
        assert!(shows_text(harness, &line), "no line {line}");
    }
}

const ARPS: [&str; 5] = ["Arp acid", "Arp blip", "Arp glass", "Arp pulse", "Arp saw"];

/// B-1 of the plan.
#[test]
fn five_previews_in_the_browser_then_esc_or_enter() {
    let (mut harness, [_, bass, ..]) = bus_window(View::Arrangement);
    harness.state_mut().selection.put_track(Some(bass));
    frames(&mut harness, 2);
    let (before, steps) = (text(&harness), depth(&harness));
    click_exact(&mut harness, "Preview");
    preview_rows(&mut harness, &ARPS);
    assert_eq!(order(&harness).len(), 4, "the presets go to the same synth");
    assert_eq!(depth(&harness), steps);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(text(&harness), before);
    assert_eq!(depth(&harness), steps);
    preview_rows(&mut harness, &ARPS);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 3);
    assert!(controller(&harness).trying().is_none());
    assert_eq!(depth(&harness), steps + 1);
    assert_ne!(text(&harness), before);
    // The buttons do the same.
    let kept = text(&harness);
    preview_rows(&mut harness, &["Bell keys"]);
    click_exact(&mut harness, "Back");
    frames(&mut harness, 2);
    assert_eq!(text(&harness), kept);
    preview_rows(&mut harness, &["Bell keys"]);
    click_exact(&mut harness, "Keep");
    frames(&mut harness, 2);
    assert_eq!(depth(&harness), steps + 2);
    // A double-click takes the sound in one step, also after its first click.
    search_browser(&mut harness, "Air pad");
    let browser = harness.state().browser.rect().unwrap();
    let row = |h: &Window| {
        let mut rows = rects_of(h, "Air pad").into_iter();
        rows.find(|r| browser.contains(r.center()))
    };
    wait_for(&mut harness, "the preset row", |h| row(h).is_some());
    let at = row(&harness).unwrap().center();
    space::double_click(&mut harness, at);
    frames(&mut harness, 3);
    assert!(controller(&harness).trying().is_none());
    assert_eq!(depth(&harness), steps + 3);
}

/// A hidden browser cannot show how to go back: the try ends.
#[test]
fn a_hidden_browser_ends_the_preview() {
    let (mut harness, [_, bass, ..]) = bus_window(View::Arrangement);
    harness.state_mut().selection.put_track(Some(bass));
    frames(&mut harness, 2);
    let before = text(&harness);
    click_exact(&mut harness, "Preview");
    preview_rows(&mut harness, &ARPS[..1]);
    harness
        .state_mut()
        .update_settings(|s| s.show_browser = false);
    frames(&mut harness, 3);
    assert!(controller(&harness).trying().is_none());
    assert_eq!(text(&harness), before);
}

/// The texts of a try fit at 125 % in all themes, and the window keeps its place.
#[test]
fn the_texts_of_a_try_fit() {
    let (mut harness, [_, bass, ..]) = bus_window(View::Arrangement);
    harness.ctx.set_zoom_factor(1.25);
    frames(&mut harness, 3);
    open_chooser(&mut harness, bass);
    for theme in [Theme::Light, Theme::HighContrast, Theme::Dark] {
        settings::apply_theme(&harness.ctx, theme);
        frames(&mut harness, 3);
        let window = window_rect(&harness);
        // The first Space starts the try, the next ones play it again.
        space(&mut harness);
        assert_eq!(window_rect(&harness), window);
        let texts = texts_in(&harness, window);
        let keys = texts.iter().find(|(text, _)| text.starts_with(TRY_KEYS));
        let (text, rect) = keys.expect("the keys text");
        assert!(text.ends_with("Esc: take it back"), "cut: {text}");
        assert!(window.contains_rect(*rect), "{rect} in {window}");
    }
    assert_eq!(order(&harness).len(), 5);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(order(&harness).len(), 4);
}
