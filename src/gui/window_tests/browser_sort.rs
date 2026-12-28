//! Window tests of the sort of the browser (phase 234): the menu, the keys, the use
//! counts and the place of the rows.

use sounder_test_dir::{TestDir, WithDir};

use super::browser_walk::{click_row, hits, list, playing, row, row_name, starts, wait_starts};
use super::mixer::Window;
use super::*;
use crate::browser::sort::SortOrder;
use crate::settings::Settings;

/// The files of a test, not in the order of their names.
const FILES: [&str; 4] = ["srt 10", "SRT 9", "srt b", "srt 1"];

/// The files A to Z.
const BY_NAME: [&str; 4] = ["srt 1", "SRT 9", "srt 10", "srt b"];

/// Write [`FILES`] as samples into a new folder.
fn files() -> TestDir {
    let dir = hits("srt", 1);
    let first = dir.join(row_name("srt", 0) + ".wav");
    for name in FILES {
        std::fs::copy(&first, dir.join(format!("{name}.wav"))).unwrap();
    }
    std::fs::remove_file(first).unwrap();
    dir
}

/// Open a window that shows only [`FILES`] in the browser.
fn sort_window(change: impl FnOnce(&mut Settings)) -> WithDir<Window> {
    let dir = files();
    let folder = dir.to_path_buf();
    let mut harness = window_with(move |saved| {
        saved.user_folders = vec![folder];
        saved.browser_search = "srt".into();
        change(saved);
    });
    wait_for(&mut harness, "the rows", |h| row(h, "srt 1").is_some());
    frames(&mut harness, 2);
    WithDir::new(harness, dir)
}

/// The names of the rows of [`FILES`] from the top.
fn shown(harness: &Window) -> Vec<String> {
    let mut texts = texts_in(harness, list(harness));
    texts.retain(|(t, _)| FILES.contains(&t.as_str()));
    texts.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
    texts.into_iter().map(|(t, _)| t).collect()
}

/// The rectangle of the menu that shows `order`.
fn menu(harness: &Window, order: SortOrder) -> Rect {
    let texts = texts_in(harness, list(harness)).into_iter();
    let mut texts = texts.filter(|(t, _)| t == order.label());
    texts.next().expect("the menu shows its order").1
}

/// Choose the item `name` in the menu.
fn choose(harness: &mut Window, name: &str) {
    let now = harness.state().settings.saved().browser_sort;
    let at = menu(harness, now).center();
    click_at(harness, at, Modifiers::NONE);
    frames(harness, 3);
    let item = *rects_of(harness, name).last().expect("the menu is open");
    click_at(harness, item.center(), Modifiers::NONE);
    frames(harness, 3);
}

/// Add the row `name` to the song with a double-click.
fn add(harness: &mut Window, name: &str) {
    let steps = controller(harness).history_depth();
    let at = row(harness, name).expect("the row shows").center();
    space::double_click(harness, at);
    wait_for(harness, "the sample", |h| {
        controller(h).history_depth() > steps
    });
    frames(harness, 3);
}

/// The number of items with a use count.
fn counted(harness: &Window) -> usize {
    let uses = harness.state().settings.saved().browser_uses.as_ref();
    uses.map_or(0, |uses| uses.len())
}

/// The start has A to Z. The menu sorts the rows, and the settings keep the choice.
#[test]
fn the_menu_sorts_the_rows() {
    let mut harness = sort_window(|_| {});
    assert_eq!(shown(&harness), BY_NAME);
    choose(&mut harness, "By type");
    assert_eq!(shown(&harness), ["srt 1", "srt 10", "SRT 9", "srt b"]);
    let saved = harness.state().settings.saved().browser_sort;
    assert_eq!(saved, SortOrder::Type);
    choose(&mut harness, "Name");
    assert_eq!(shown(&harness), BY_NAME);
    press_key(&mut harness, Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
    type_text(&mut harness, "sort the browser: last");
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 3);
    let saved = harness.state().settings.saved().browser_sort;
    assert_eq!(saved, SortOrder::LastUsed);
}

/// The sections without a search have the order too: the effects are A to Z.
#[test]
fn the_effects_are_a_to_z() {
    let mut harness = window_with(|_| {});
    wait_for(&mut harness, "the effects", |h| {
        row(h, "Auto pan").is_some()
    });
    let top = |h: &Window, name: &str| row(h, name).expect("the effect shows").top();
    let names = [
        "Audio effect rack",
        "Auto filter",
        "Auto pan",
        "Beat repeat",
    ];
    let tops = names.map(|name| top(&harness, name));
    assert!(tops.is_sorted(), "{tops:?}");
    choose(&mut harness, "By type");
    assert!(top(&harness, "EQ") < top(&harness, "Filter"));
    assert!(top(&harness, "Filter") < top(&harness, "Auto filter"));
}

/// A search for "pad" shows the presets with this word before the drum machine, which only
/// has pads in its description. Enter goes to a preset.
#[test]
fn the_section_with_the_best_result_comes_first() {
    let mut harness = window_with(|_| {});
    find_in_browser(&mut harness, "pad");
    wait_for(&mut harness, "the presets", |h| {
        row(h, "Choir Pad").is_some()
    });
    press_key(&mut harness, Key::F, Modifiers::COMMAND);
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 3);
    let selected = harness.state().browser.selected_row();
    assert!(selected.is_some_and(|key| key.starts_with("preset:")));
}

/// Down, Ctrl+Down and the candidates go through the rows as they show.
#[test]
fn the_keys_follow_the_order() {
    let mut harness = sort_window(|s| s.browser_preview = true);
    // The name of the file is known before its sound starts, and a row gets its mark at the
    // start of its sound: Ctrl+Up goes to a row whose sound a next row cut off.
    let mut count = 0;
    let mut hear = |h: &mut Window, name: &str| {
        count += 1;
        wait_starts(h, count);
        assert_eq!(playing(h).as_deref(), Some(name));
    };
    click_row(&mut harness, "SRT 9");
    hear(&mut harness, "SRT 9");
    press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    hear(&mut harness, "srt 10");
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    frames(&mut harness, 3);
    press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    hear(&mut harness, "srt b");
    press_key(&mut harness, Key::ArrowUp, Modifiers::COMMAND);
    hear(&mut harness, "srt 1");
    let candidates = controller(&harness).candidates().keys();
    assert!(candidates.len() == 1 && candidates[0].ends_with("srt 10.wav"));
    // A preview is not a use.
    assert_eq!((starts(&harness), counted(&harness)), (4, 0));
}

/// An add counts, but no row moves under the pointer. The next list has the new order.
#[test]
fn a_use_moves_no_row_before_the_next_list() {
    let mut harness = sort_window(|s| s.browser_sort = SortOrder::MostUsed);
    assert_eq!(shown(&harness), BY_NAME);
    let before = row(&harness, "srt b");
    add(&mut harness, "srt b");
    assert_eq!(counted(&harness), 1);
    let folder = |h: &Window| shown(h).split_off(shown(h).len() - 4);
    assert_eq!(folder(&harness), BY_NAME);
    assert_eq!(
        row(&harness, "srt b").map(|r| r.x_range()),
        before.map(|r| r.x_range())
    );
    // A new candidate makes the list again. It is no reason to sort.
    let key = harness.state().browser.selected_row().unwrap().to_owned();
    let list = controller_mut(&mut harness).candidates_mut();
    list.add(vec![key]).unwrap();
    frames(&mut harness, 3);
    assert_eq!(folder(&harness), BY_NAME);
    controller_mut(&mut harness)
        .candidates_mut()
        .clear()
        .unwrap();

    let sorted = ["srt b", "srt 1", "SRT 9", "srt 10"];
    // A search with other words is a new list.
    harness.state_mut().browser.set_search("sr");
    frames(&mut harness, 3);
    assert_eq!(folder(&harness), sorted);
    // The browser that shows again is one too.
    add(&mut harness, "srt 10");
    assert_eq!(folder(&harness), sorted);
    for _ in 0..2 {
        press_key(&mut harness, Key::B, Modifiers::COMMAND | Modifiers::ALT);
        frames(&mut harness, 3);
    }
    assert_eq!(folder(&harness), ["srt 10", "srt b", "srt 1", "SRT 9"]);
    choose(&mut harness, "Name");
    assert_eq!(folder(&harness), BY_NAME);
}

/// "Reset the use counts" has an "Undo", and "Recent" stays.
#[test]
fn the_reset_forgets_the_counts() {
    let mut harness = sort_window(|s| {
        s.browser_sort = SortOrder::LastUsed;
        s.add_recent("effect:eq".into());
        s.add_recent("effect:eq".into());
    });
    let before = harness.state().settings.saved().browser_uses.clone();
    choose(&mut harness, "Reset the use counts");
    assert_eq!(counted(&harness), 0);
    assert_eq!(harness.state().settings.saved().recent, ["effect:eq"]);
    click_exact(&mut harness, "Undo");
    frames(&mut harness, 3);
    assert_eq!(harness.state().settings.saved().browser_uses, before);
}

/// The menu and the rows keep their place in each order and with a search, also in the
/// narrowest browser, at 125 % and in each theme.
#[test]
fn the_sort_line_keeps_the_grid() {
    for (theme, zoom) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.25),
        (Theme::HighContrast, 1.0),
    ] {
        let mut harness = sort_window(|s| {
            s.theme = theme;
            s.zoom = zoom;
        });
        let area = list(&harness);
        let edge = Pos2::new(area.right() + 8.0, area.center().y);
        drag(&mut harness, edge, Pos2::new(20.0, edge.y));
        frames(&mut harness, 5);
        let area = list(&harness);
        assert!(area.width() < 190.0, "{area:?}");
        let line = |h: &Window| -> Vec<Rect> {
            let texts = texts_in(h, area).into_iter();
            let found = texts.filter(|(t, _)| t == "4 results" || FILES.contains(&t.as_str()));
            let mut rects: Vec<Rect> = found.map(|(_, r)| r).collect();
            rects.sort_by(|a, b| a.top().total_cmp(&b.top()));
            rects
        };
        let tops = |rects: &[Rect]| rects.iter().map(|r| r.left_top()).collect::<Vec<_>>();
        let (first, left) = (line(&harness), menu(&harness, SortOrder::Name).left());
        assert_eq!(first.len(), 5);
        for order in SortOrder::ALL {
            choose(&mut harness, order.label());
            // The first letters have different free space at their left.
            let shift = (menu(&harness, order).left() - left).abs();
            assert!(shift < 1.5, "{order:?}: {shift}");
            assert!(area.contains_rect(menu(&harness, order)));
            let now = line(&harness);
            assert_eq!(tops(&now)[0], tops(&first)[0], "{order:?}");
            let ys = |rects: &[Rect]| rects.iter().map(|r| r.top()).collect::<Vec<_>>();
            assert_eq!(ys(&now), ys(&first), "{order:?}");
            assert_eq!(overlaps(&texts_in(&harness, area)), [], "{order:?}");
        }
        let at = menu(&harness, SortOrder::Type);
        harness.state_mut().browser.set_search("");
        frames(&mut harness, 3);
        assert_eq!(menu(&harness, SortOrder::Type), at);
    }
}

/// The frame time of the list with 10 000 samples in 200 subfolders: a frame where the
/// list is built again (a new search, a new candidate) and a frame without a change.
/// `cargo test --release -- --ignored large_folder_lists --nocapture`.
#[test]
#[ignore = "a timing test"]
fn large_folder_lists() {
    let dir = hits("many", 1);
    let first = dir.join(row_name("many", 0) + ".wav");
    for folder in 0..200 {
        let folder = dir.join(format!("Pack {folder}"));
        std::fs::create_dir(&folder).unwrap();
        for n in 0..50 {
            std::fs::hard_link(&first, folder.join(format!("Kick {n}.wav"))).unwrap();
        }
    }
    let mut harness = window_with(|s| s.user_folders = vec![dir.to_path_buf()]);
    wait_for(&mut harness, "the scan", |h| {
        h.state().browser.catalog().1 > 0
    });
    let mut measure = |what: &str, change: &mut dyn FnMut(&mut Window, usize)| {
        let mut times: Vec<f64> = Vec::new();
        for n in 0..60 {
            change(&mut harness, n);
            let start = std::time::Instant::now();
            frames(&mut harness, 1);
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(f64::total_cmp);
        println!(
            "{what}: median {:.2} ms, worst {:.2} ms",
            times[30], times[59]
        );
    };
    measure("closed, no change", &mut |_, _| {});
    measure("closed, new candidate", &mut |h, n| {
        let list = controller_mut(h).candidates_mut();
        list.clear().unwrap();
        list.add(vec![format!("effect:{n}")]).unwrap();
    });
    let texts = ["kick", "kic", "pack 1", "k"];
    measure("new search", &mut |h, n| {
        h.state_mut().browser.set_search(texts[n % texts.len()]);
    });
    measure("search, no change", &mut |_, _| {});
    measure("another order", &mut |h, n| {
        let sort = SortOrder::ALL[n % 4];
        h.state_mut()
            .settings
            .update(|s| s.browser_sort = sort)
            .unwrap();
    });
}
