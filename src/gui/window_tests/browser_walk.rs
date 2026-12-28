//! Window tests of the walk through the browser list with the keys (phase 191):
//! the sound of a row, the marks "✓", the next row without a mark and the state of
//! the browser after a restart.

use sounder_core::buffer::AudioBuffer;
use sounder_test_dir::{TestDir, WithDir};

use super::add_instrument::bus_window;
use super::mixer::Window;
use super::*;
use crate::settings::Settings;

/// Write `count` files `<name>_hit_<n>.wav` into a new folder: each one is a tone of
/// 0.1 s, louder than the one before.
pub(super) fn hits(name: &str, count: usize) -> TestDir {
    let dir = TestDir::new(name);
    for n in 0..count {
        let level = 0.05 + 0.9 * n as f32 / count as f32;
        let wave = (0..4_800).map(|i| (i as f32 * 0.05).sin() * level);
        let buffer = AudioBuffer::new(48_000, vec![wave.collect()]);
        crate::audio_edit::write_wav(&dir.join(row_name(name, n) + ".wav"), &buffer).unwrap();
    }
    dir
}

/// Give the name of the row `n` (from 0) of the folder of [`hits`].
pub(super) fn row_name(name: &str, n: usize) -> String {
    format!("{name}_hit_{n:05}")
}

/// Open a window with the folder of [`hits`] and a search that shows its rows.
pub(super) fn hits_window(
    name: &str,
    count: usize,
    change: impl FnOnce(&mut Settings),
) -> WithDir<Window> {
    let dir = hits(name, count);
    let folder = dir.to_path_buf();
    let search = format!("{name}_hit");
    let mut harness = window_with(move |saved| {
        saved.user_folders = vec![folder];
        saved.browser_search = search;
        saved.browser_preview = true;
        change(saved);
    });
    wait_for(&mut harness, "the rows", |h| {
        row(h, &row_name(name, 0)).is_some()
    });
    frames(&mut harness, 2);
    WithDir::new(harness, dir)
}

/// The place of the browser.
pub(super) fn list(harness: &Window) -> Rect {
    harness.state().browser.rect().expect("the browser shows")
}

/// The rectangle of the row `name`, or `None`.
pub(super) fn row(harness: &Window, name: &str) -> Option<Rect> {
    let list = list(harness);
    let mut rows = rects_of(harness, name).into_iter();
    rows.find(|r| list.contains(r.center()))
}

/// The marks "✓" in the browser.
pub(super) fn marks(harness: &Window) -> Vec<Rect> {
    let texts = texts_in(harness, list(harness)).into_iter();
    texts.filter(|(t, _)| t == "✓").map(|(_, r)| r).collect()
}

/// The number of previews that started.
pub(super) fn starts(harness: &Window) -> usize {
    let sent = controller(harness).sent.iter();
    sent.filter(|s| s.starts_with("Preview(Some")).count()
}

/// The name of the file of the preview without its extension.
pub(super) fn playing(harness: &Window) -> Option<String> {
    let file = controller(harness).preview_file()?;
    Some(file.file_stem()?.to_string_lossy().into_owned())
}

/// Wait until `count` previews started and the marks show.
pub(super) fn wait_starts(harness: &mut Window, count: usize) {
    wait_for(harness, "the preview", |h| starts(h) >= count);
    frames(harness, 2);
    assert_eq!(starts(harness), count);
}

pub(super) fn click_row(harness: &mut Window, name: &str) {
    let at = row(harness, name).expect("the row shows").center();
    click_at(harness, at, Modifiers::NONE);
}

/// A long name of a folder is cut in its header: the marks of the rows stay in view, and
/// the number of the rows shows.
#[test]
fn a_long_folder_name_does_not_push_the_marks_out() {
    let name = "a_folder_with_a_name_that_is_wider_than_the_browser";
    let mut harness = hits_window(name, 2, |_| {});
    let at = row(&harness, &row_name(name, 0));
    let texts = texts_in(&harness, list(&harness));
    let header = texts.iter().find(|(t, _)| t.ends_with("… (2)"));
    let header = header.expect("the cut name with its number").1;
    assert!(list(&harness).contains_rect(header));
    click_at(
        &mut harness,
        at.expect("the row shows").center(),
        Modifiers::NONE,
    );
    wait_for(&mut harness, "the mark", |h| marks(h).len() == 1);
    let area = list(&harness);
    assert!(marks(&harness).iter().all(|m| area.contains_rect(*m)));
}

/// Acceptance test 1: each press plays its row, and the row gets its mark.
#[test]
fn down_plays_each_row_and_marks_it() {
    let mut harness = hits_window("walk", 5, |_| {});
    // The start and the search are silent.
    frames(&mut harness, 5);
    assert_eq!(starts(&harness), 0);
    press_key(&mut harness, Key::F, Modifiers::COMMAND);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    for n in 0..3 {
        if n > 0 {
            press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
        }
        wait_starts(&mut harness, n + 1);
        assert_eq!(playing(&harness), Some(row_name("walk", n)));
        assert_eq!(marks(&harness).len(), n + 1);
    }
    // The marks are in the first three rows.
    let third = row(&harness, &row_name("walk", 2)).unwrap();
    assert!(
        marks(&harness)
            .iter()
            .all(|m| m.top() < third.bottom() && m.left() > third.right() - 1.0)
    );
    // At the last row, Down selects no new row: it plays nothing again.
    for _ in 0..2 {
        press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    }
    wait_for(&mut harness, "the last row", |h| {
        playing(h) == Some(row_name("walk", 4))
    });
    frames(&mut harness, 20);
    let count = starts(&harness);
    press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    frames(&mut harness, 5);
    assert_eq!(starts(&harness), count);
    // The files have other levels and the same loudness: the gains go down.
    let gain = |command: &String| -> f32 {
        let text = command.trim_end_matches(')').rsplit(", ").next().unwrap();
        text.parse().unwrap()
    };
    let sent = controller(&harness).sent.iter();
    let gains: Vec<f32> = sent
        .filter(|s| s.starts_with("Preview(Some"))
        .map(gain)
        .collect();
    assert!(gains[0] > gains[1] && gains[1] > gains[2], "{gains:?}");
}

/// Acceptance test 1: a fast walk plays only the row where it rests. A held key also
/// stops the sound of its first row.
#[test]
fn a_fast_walk_plays_only_the_last_row() {
    let mut harness = hits_window("fast", 12, |_| {});
    click_row(&mut harness, &row_name("fast", 0));
    wait_starts(&mut harness, 1);
    let start = harness.ctx.input(|i| i.time) + 1.0;
    let down = |repeat| Event::Key {
        key: Key::ArrowDown,
        physical_key: None,
        pressed: true,
        repeat,
        modifiers: Modifiers::NONE,
    };
    let up = Event::Key {
        key: Key::ArrowDown,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let frame = |h: &mut Window, ms: f64, events: Vec<Event>| {
        h.input_mut().time = Some(start + ms / 1000.0);
        h.input_mut().events.extend(events);
        frames(h, 1);
    };
    // Five presses in 120 ms.
    for n in 0..5 {
        frame(
            &mut harness,
            f64::from(n) * 30.0,
            vec![down(false), up.clone()],
        );
    }
    frame(&mut harness, 260.0, Vec::new());
    assert_eq!(playing(&harness), Some(row_name("fast", 0)), "still rests");
    frame(&mut harness, 280.0, Vec::new());
    wait_starts(&mut harness, 2);
    assert_eq!(playing(&harness), Some(row_name("fast", 5)));
    assert_eq!(marks(&harness).len(), 2);
    // A held key: the sound stops, and one slow frame takes two steps.
    frame(&mut harness, 1_000.0, vec![down(false)]);
    frame(&mut harness, 1_040.0, vec![down(true), down(true)]);
    frame(&mut harness, 1_080.0, vec![down(true)]);
    assert_eq!(playing(&harness), None);
    frame(&mut harness, 1_100.0, vec![up.clone()]);
    frame(&mut harness, 1_300.0, Vec::new());
    wait_starts(&mut harness, 3);
    assert_eq!(playing(&harness), Some(row_name("fast", 9)));
    // The key stays down at the end of the list: the last row plays to its end.
    frame(&mut harness, 2_000.0, vec![down(false), down(true)]);
    frame(&mut harness, 2_200.0, vec![down(true)]);
    wait_starts(&mut harness, 4);
    frame(&mut harness, 2_240.0, vec![down(true)]);
    assert_eq!(playing(&harness), Some(row_name("fast", 11)));
}

/// With "Preview" off the keys are silent and Space plays. Enter adds the row, and the
/// row does not play after that.
#[test]
fn without_preview_only_space_plays() {
    let mut harness = hits_window("off", 3, |s| s.browser_preview = false);
    click_row(&mut harness, &row_name("off", 0));
    press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    frames(&mut harness, 10);
    assert_eq!((starts(&harness), playing(&harness)), (0, None));
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    wait_starts(&mut harness, 1);
    assert_eq!(playing(&harness), Some(row_name("off", 1)));
    click_exact(&mut harness, "Preview");
    // Down and Enter in one frame: the row is in the song, its preview does not start.
    let mut keys = ui_driver::key_events(Key::ArrowDown, Modifiers::NONE);
    keys[0].extend(ui_driver::key_events(Key::Enter, Modifiers::NONE)[0].clone());
    let steps = controller(&harness).history_depth();
    click_row(&mut harness, &row_name("off", 1));
    wait_starts(&mut harness, 2);
    play(&mut harness, keys);
    wait_for(&mut harness, "the sample", |h| {
        controller(h).history_depth() > steps
    });
    frames(&mut harness, 10);
    assert_eq!(starts(&harness), 2);
}

/// Acceptance test 4: Ctrl+Down and Ctrl+Up jump over the heard rows.
#[test]
fn ctrl_down_goes_to_the_next_row_without_a_mark() {
    let mut harness = hits_window("next", 5, |_| {});
    for (count, n) in [1, 2, 0].into_iter().enumerate() {
        click_row(&mut harness, &row_name("next", n));
        wait_starts(&mut harness, count + 1);
    }
    press_key(&mut harness, Key::ArrowDown, Modifiers::COMMAND);
    wait_starts(&mut harness, 4);
    assert_eq!(playing(&harness), Some(row_name("next", 3)));
    // No row above without a mark, but one below.
    press_key(&mut harness, Key::ArrowUp, Modifiers::COMMAND);
    assert!(shows_text(&harness, "No new sound above."));
    press_key(&mut harness, Key::ArrowDown, Modifiers::COMMAND);
    wait_starts(&mut harness, 5);
    assert!(!shows_text(&harness, "No new sound"));
    let selected = harness.state().settings.saved().browser_selected.clone();
    press_key(&mut harness, Key::ArrowDown, Modifiers::COMMAND);
    assert!(shows_text(&harness, "All 5 rows are heard."));
    frames(&mut harness, 10);
    assert_eq!(starts(&harness), 5);
    let mut saved = Settings::default();
    harness.state().browser.save(&mut saved);
    assert!(saved.browser_selected.unwrap().contains("next_hit_00004"));
    assert!(selected.is_some());
    // The next key takes the line away.
    press_key(&mut harness, Key::ArrowUp, Modifiers::NONE);
    assert!(!shows_text(&harness, "All 5 rows"));
}

/// Acceptance test 6: a mark moves nothing, in three themes and at 125 %. The menu and
/// the palette clear the marks, and the settings turn them off.
#[test]
fn a_mark_has_its_own_cell_and_goes_away() {
    for (theme, zoom) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.25),
        (Theme::HighContrast, 1.0),
    ] {
        let mut harness = hits_window("cell", 4, |s| {
            s.theme = theme;
            s.zoom = zoom;
        });
        let rects = |h: &Window| -> Vec<Rect> {
            (0..4)
                .filter_map(|n| row(h, &row_name("cell", n)))
                .collect()
        };
        // The first click also selects a row: the area at the bottom gets its height.
        click_row(&mut harness, &row_name("cell", 3));
        wait_for(&mut harness, "the first mark", |h| marks(h).len() == 1);
        let before = rects(&harness);
        for n in 0..3 {
            click_row(&mut harness, &row_name("cell", n));
            wait_for(&mut harness, "the mark", |h| marks(h).len() == n + 2);
        }
        assert_eq!(rects(&harness), before);
        let area = list(&harness);
        assert!(marks(&harness).iter().all(|m| area.contains_rect(*m)));
        assert_eq!(overlaps(&texts_in(&harness, area)), []);
        let at = before[0].center();
        let menu = ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1);
        play(&mut harness, menu);
        frames(&mut harness, 2);
        click_exact(&mut harness, "Clear the heard marks (4)");
        frames(&mut harness, 5);
        assert_eq!(marks(&harness), [], "also not for the sound that plays");
        assert_eq!(rects(&harness), before);
    }
    let mut harness = hits_window("cell", 4, |_| {});
    click_row(&mut harness, &row_name("cell", 0));
    wait_starts(&mut harness, 1);
    let change = |harness: &mut Window, on| {
        let result = harness.state_mut().settings.update(|s| s.heard_marks = on);
        result.unwrap();
        frames(harness, 2);
    };
    change(&mut harness, false);
    assert_eq!(marks(&harness), []);
    change(&mut harness, true);
    assert_eq!(marks(&harness).len(), 1);
    press_key(&mut harness, Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
    type_text(&mut harness, "clear the heard");
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 3);
    assert_eq!(marks(&harness), []);
}

/// Acceptance test 5: the search, the row and the switch come back, with no sound.
#[test]
fn the_browser_comes_back_after_a_restart() {
    let mut harness = hits_window("back", 60, |_| {});
    let dir = sounder_test_dir::TestDir::new("back-settings");
    let file = dir.join("settings.ron");
    let saved = harness.state().settings.saved().clone();
    harness.state_mut().settings = SettingsUi::new(saved, Some(file.clone()));
    click_row(&mut harness, &row_name("back", 0));
    for _ in 0..45 {
        press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    }
    // The selected row is in the view, and the file gets it after the walk.
    assert!(row(&harness, &row_name("back", 45)).is_some());
    let is_saved = |s: &Settings| {
        s.browser_selected
            .as_ref()
            .is_some_and(|k| k.contains("back_hit_00045"))
    };
    wait_for(&mut harness, "the save", |_| {
        Settings::load(&file).is_ok_and(|s| is_saved(&s))
    });
    let saved = Settings::load(&file).unwrap();
    assert!(saved.browser_preview && saved.browser_search == "back_hit");
    let open = |saved: Settings| {
        let mut controller = offline_controller();
        controller.stop_autosave();
        open_window(controller, saved, View::Session)
    };
    // With the search, and without it: then the section and the subgroup open.
    for search in ["back_hit", ""] {
        let mut second = saved.clone();
        second.browser_search = search.into();
        let mut harness = open(second.clone());
        wait_for(&mut harness, "the row", |h| {
            row(h, &row_name("back", 45)).is_some_and(|r| list(h).contains_rect(r))
        });
        frames(&mut harness, 10);
        assert!(shows_text(&harness, "Double-click or Enter"));
        assert_eq!((starts(&harness), playing(&harness)), (0, None));
        assert!(!harness.state().browser.is_unsaved(&second));
        // A click gives the keys to the list, and the walk goes on from there.
        click_row(&mut harness, &row_name("back", 45));
        press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
        wait_for(&mut harness, "the next row", |h| {
            playing(h) == Some(row_name("back", 46))
        });
    }
    // A row that is gone: no selection and no message.
    std::fs::remove_dir_all(harness.dir()).unwrap();
    let mut harness = open(saved);
    wait_for(&mut harness, "the empty list", |h| {
        shows_text(h, "No item for")
    });
    frames(&mut harness, 5);
    assert!(shows_text(&harness, "Select an item"));
    assert!(harness.state().toasts.shown().is_none());
}

/// Enter in the search goes to the first row. It does not add the row that was
/// selected before, for example the row of the last run.
#[test]
fn enter_in_the_search_adds_nothing() {
    let mut harness = hits_window("enter", 3, |_| {});
    click_row(&mut harness, &row_name("enter", 2));
    wait_starts(&mut harness, 1);
    let steps = controller(&harness).history_depth();
    for (count, key) in [Key::Enter, Key::ArrowDown].into_iter().enumerate() {
        press_key(&mut harness, Key::F, Modifiers::COMMAND);
        press_key(&mut harness, key, Modifiers::NONE);
        wait_starts(&mut harness, count + 2);
        assert_eq!(playing(&harness), Some(row_name("enter", 0)));
        assert_eq!(controller(&harness).history_depth(), steps);
    }
}

/// A row in "Favorites" and in its folder: the walk in the folder goes on.
#[test]
fn a_favorite_does_not_send_the_walk_back() {
    let mut harness = hits_window("twice", 4, |s| {
        let dir = s.user_folders[0].clone();
        let file = dir.join(row_name("twice", 1) + ".wav");
        s.favorites = vec![format!("sample:{}", file.display())];
    });
    click_row(&mut harness, &row_name("twice", 0));
    // A next row before the end of the load takes the place of this sound.
    wait_starts(&mut harness, 1);
    for n in 1..4 {
        press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
        wait_starts(&mut harness, n + 1);
        assert_eq!(playing(&harness), Some(row_name("twice", n)));
    }
}

/// The keys try a preset of an instrument, as a click does. A preset of an effect has
/// no sound and gives no message during the walk.
#[test]
fn the_keys_try_presets() {
    let (mut harness, [_, bass, ..]) = bus_window(View::Arrangement);
    harness.state_mut().selection.put_track(Some(bass));
    click_exact(&mut harness, "Preview");
    // Only the synth presets: the arpeggiator has presets of its own.
    find_in_browser(&mut harness, "arp tonal");
    wait_for(&mut harness, "the preset", |h| row(h, "Arp acid").is_some());
    click_row(&mut harness, "Arp acid");
    let name = |h: &Window| controller(h).trying().map(|t| t.request().name.clone());
    wait_for(&mut harness, "the try", |h| name(h).is_some());
    press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    wait_for(&mut harness, "the next try", |h| {
        name(h).as_deref() == Some("Arp blip")
    });
    frames(&mut harness, 2);
    assert_eq!(marks(&harness).len(), 2);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(name(&harness).is_none());

    press_key(&mut harness, Key::F, Modifiers::COMMAND);
    press_key(&mut harness, Key::A, Modifiers::COMMAND);
    type_text(&mut harness, "delay ·");
    harness.state_mut().toasts.end();
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 3);
    press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    frames(&mut harness, 5);
    assert!(shows_text(&harness, "Double-click or Enter"));
    assert!(harness.state().toasts.shown().is_none() && name(&harness).is_none());
    assert_eq!(marks(&harness), []);
}

/// The hover card of an audio file has its loudness.
#[test]
fn the_hover_card_tells_the_loudness() {
    let mut harness = hits_window("card", 2, |_| {});
    let at = row(&harness, &row_name("card", 1)).unwrap().center();
    hover(&mut harness, at);
    wait_for(&mut harness, "the loudness", |h| {
        shows_text(h, "Loudness: -")
    });
}

/// The frame time of a walk through a large folder:
/// `cargo test --release -- --ignored large_folder_walk --nocapture`.
#[test]
#[ignore = "a timing test"]
fn large_folder_walk() {
    let dir = hits("large", 1);
    let first = dir.join(row_name("large", 0) + ".wav");
    for n in 1..10_000 {
        std::fs::hard_link(&first, dir.join(row_name("large", n) + ".wav")).unwrap();
    }
    let mut harness = window_with(|s| {
        s.user_folders = vec![dir.to_path_buf()];
        s.browser_search = "large_hit".into();
        s.browser_preview = true;
    });
    wait_for(&mut harness, "the rows", |h| {
        row(h, &row_name("large", 0)).is_some()
    });
    click_row(&mut harness, &row_name("large", 0));
    let mut times = Vec::new();
    for _ in 0..300 {
        let mut events = ui_driver::key_events(Key::ArrowDown, Modifiers::NONE);
        harness
            .input_mut()
            .events
            .extend(events.pop_front().unwrap());
        let start = std::time::Instant::now();
        frames(&mut harness, 1);
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    println!("median {:.2} ms, worst {:.2} ms", times[150], times[299]);
    assert!(row(&harness, &row_name("large", 300)).is_some());
}
