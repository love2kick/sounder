//! The browser: search, folders, samples and the space of the list.

use super::*;

/// W-003 step 3 and D1: drag an effect from the browser to a track header.
#[test]
fn browser_drag_of_an_effect_to_a_track_header_adds_it() {
    let mut harness = window();
    let track = TrackId(1);
    let count = |h: &Harness<'static, SounderApp>| {
        controller(h)
            .project()
            .track(track)
            .map_or(0, |t| t.devices.len())
    };
    let before = count(&harness);
    // The search puts the row of the EQ at the top of the list: in the full
    // list it is the last visible row.
    find_in_browser(&mut harness, "EQ");
    let from = rects_of(&harness, "EQ")[0].center();
    // The header of the first track: right of its drag handle.
    let handle = rects_of(&harness, super::super::mixer::DRAG_HINT)[0];
    let to = handle.right_center() + egui::vec2(40.0, 0.0);
    drag(&mut harness, from, to);
    assert_eq!(count(&harness), before + 1);
    let devices = &controller(&harness).project().track(track).unwrap().devices;
    assert_eq!(devices.last().map(|d| d.name()).as_deref(), Some("EQ"));
}

/// W-003 step 14: the search shows the number of results, or tags to try.
#[test]
fn browser_search_shows_the_result_count_or_tags() {
    let mut harness = window();
    wait_for(&mut harness, "the samples", |h| {
        !labels_with(h, "Samples (").is_empty()
    });
    press_key(&mut harness, Key::F, Modifiers::COMMAND);
    type_text(&mut harness, "zzzz");
    assert!(shows_text(&harness, "No item for"));
    press_key(&mut harness, Key::A, Modifiers::COMMAND);
    type_text(&mut harness, "kick");
    // The demo folder can hold local renders of the demo songs (git-ignored), so the
    // count is at least the two kick samples in git.
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    let count = texts_in(&harness, all).into_iter().find_map(|(text, _)| {
        text.split_once(" results")
            .and_then(|(n, _)| n.parse::<usize>().ok())
    });
    assert!(count.is_some_and(|n| n >= 2), "result count: {count:?}");
}

/// D17: a click on a browser row selects it, and the line at the bottom says what Enter does.
#[test]
fn browser_click_selects_a_row() {
    let mut harness = window();
    click_label(&mut harness, "Sampler");
    assert!(shows_text(&harness, "Double-click or Enter"));
}

/// D13: each folder of "Samples" has one header, and a click on it opens it.
#[test]
fn browser_sample_folders_have_one_header_each_and_open() {
    let mut harness = window();
    harness.ctx.options_mut(|o| o.warn_on_id_clash = false);
    open_samples(&mut harness);
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    let headers: Vec<(String, Rect)> = texts_in(&harness, all)
        .into_iter()
        .filter(|(text, _)| text.starts_with("audio ("))
        .collect();
    // The demo has 9 files in `audio` and 8 in `audio/drums`.
    assert_eq!(headers.len(), 1, "{headers:?}");
    click_at(&mut harness, headers[0].1.center(), Modifiers::NONE);
    assert!(shows_text(&harness, "bass_sounder_120"));
}

/// D12: no text of the browser is on top of another text.
#[test]
fn browser_samples_show_no_text_over_text() {
    let mut harness = window();
    open_samples(&mut harness);
    let area = harness.state().browser.rect().expect("the browser shows");
    assert_eq!(overlaps(&texts_in(&harness, area)), []);
    // The folders open: the rows and their kind badges stay apart.
    for prefix in ["audio (", "audio/drums ("] {
        click_label(&mut harness, prefix);
        assert_eq!(overlaps(&texts_in(&harness, area)), [], "{prefix}");
    }
    assert!(shows_text(&harness, "bass_sounder_120"));
    // A selected sample shows its facts at the bottom, apart from the other texts.
    click_label(&mut harness, "bass_sounder_120");
    wait_for(&mut harness, "the facts of the sample", |h| {
        shows_text(h, "Double-click or Enter") && !shows_text(h, "Reading the file")
    });
    frames(&mut harness, 2);
    assert_eq!(overlaps(&texts_in(&harness, area)), []);
}

/// A long file name in the "Recent" list does not make the browser wider.
#[test]
fn a_long_recent_name_does_not_widen_the_browser() {
    let dir = sounder_test_dir::TestDir::new("long-name");
    let file = dir.join(format!("{}.wav", "a very long sample name ".repeat(8)));
    std::fs::write(&file, b"").unwrap();
    let key = format!("sample:{}", file.display());
    let folder = dir.to_path_buf();
    let mut harness = window_with(move |saved| {
        saved.user_folders = vec![folder];
        saved.recent = vec![key];
    });
    let narrow = harness
        .state()
        .browser
        .rect()
        .expect("the browser shows")
        .width();
    wait_for(&mut harness, "the recent list", |h| {
        !labels_with(h, "Recent (").is_empty()
    });
    click_label(&mut harness, "Recent (");
    frames(&mut harness, 3);
    assert!(shows_text(&harness, "a very long sample name"));
    let width = harness
        .state()
        .browser
        .rect()
        .expect("the browser shows")
        .width();
    assert!(width <= narrow + 1.0, "{narrow} -> {width}");
}

/// W-027: the browser takes the full height at the left, and its info line
/// is one line until a row is selected: the list gets the room.
#[test]
fn the_browser_list_takes_the_full_height() {
    let harness = window();
    let browser = harness.state().browser.rect().expect("the browser shows");
    assert!(browser.height() > SIZE.y - 140.0, "{browser:?}");
    let line = texts_in(&harness, browser)
        .into_iter()
        .find(|(text, _)| text.starts_with("Select an item"))
        .expect("the info line shows");
    assert!(line.1.height() < 20.0, "one line: {:?}", line.1);
    assert!(line.1.top() > SIZE.y - 120.0, "at the bottom: {:?}", line.1);
}
