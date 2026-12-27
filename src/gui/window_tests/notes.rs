//! Window tests of the text notes (phase 194): the field that parks an idea, the button
//! and the window "Notes".

use super::mixer::Window;
use super::space::double_click;
use super::*;
use crate::controller::NotePlace;

const CMD_SHIFT: Modifiers = Modifiers {
    shift: true,
    ..Modifiers::COMMAND
};

fn controller_mut(harness: &mut Window) -> &mut Controller {
    harness
        .state_mut()
        .controller
        .as_mut()
        .expect("the window runs")
}

fn key(harness: &mut Window, key: Key) {
    press_key(harness, key, Modifiers::NONE);
    frames(harness, 2);
}

fn park(harness: &mut Window) {
    press_key(harness, Key::N, CMD_SHIFT);
    frames(harness, 2);
}

/// The texts of the notes in the order of the window.
fn notes(harness: &Window) -> Vec<String> {
    let notes = controller(harness).notes().into_iter();
    notes.map(|n| n.text.clone()).collect()
}

fn add(harness: &mut Window, text: &str, bar: Option<f64>, track: Option<TrackId>) -> u32 {
    let position = bar.map(|bar| (bar - 1.0) * 3840.0);
    let place = NotePlace { position, track };
    controller_mut(harness).add_note(text, place).unwrap()
}

/// The button in the top bar.
fn button(harness: &Window) -> (String, Rect) {
    let top = |r: &Rect| r.top() < 40.0;
    let mut found = labels_with(harness, "Notes").into_iter();
    let label = found
        .find(|l| rects_of(harness, l).iter().any(top))
        .expect("the button shows");
    let rect = rects_of(harness, &label).into_iter().find(top).unwrap();
    (label, rect)
}

fn field_shows(harness: &Window) -> bool {
    shows_text(harness, "Enter: save · Ctrl+Enter")
}

/// Acceptance test 2: Ctrl+Shift+N, a text and Enter while the song plays. The keys go
/// back to the view: Space stops the song.
#[test]
fn an_idea_goes_into_a_note_while_the_song_plays() {
    let (mut harness, [_, track]) = midi_window();
    harness.state_mut().select_track(track);
    let id = controller(&harness).project().tracks()[1].clips[0].id;
    let at = timeline_clip(&harness, id).center();
    click_at(&mut harness, at, Modifiers::NONE);
    let depth = controller(&harness).history_depth();
    controller_mut(&mut harness).locate(3840.0 * 32.0 + 10.0);
    controller_mut(&mut harness).set_playing_for_tests(true);
    park(&mut harness);
    assert!(shows_text(&harness, "At bar 33 · "), "the place shows");
    // Space, digits, letters and Delete are text here, and no key of the views.
    type_text(&mut harness, "хэт is");
    key(&mut harness, Key::Space);
    key(&mut harness, Key::Delete);
    key(&mut harness, Key::W);
    type_text(&mut harness, " too\nloud");
    assert!(controller(&harness).settings().playing);
    assert_eq!(timeline_clip_count(&harness), 2);
    key(&mut harness, Key::Enter);
    assert!(!field_shows(&harness));
    assert!(shows_text(&harness, "Note saved"));
    assert_eq!(notes(&harness), ["хэт is too loud"]);
    let note = controller(&harness).notes()[0].clone();
    assert_eq!(note.track, Some(track));
    let bar = note.position.map(|p| controller(&harness).tick_bar(p));
    assert_eq!(bar, Some(33));
    assert_eq!(controller(&harness).history_depth(), depth);
    assert!(controller(&harness).settings().playing);
    assert!(!harness.state().notes.open, "nothing opens by itself");
    assert_eq!(button(&harness).0, "Notes · 1");
    controller_mut(&mut harness).sent.clear();
    key(&mut harness, Key::Space);
    assert!(controller(&harness).sent.join(" ").contains("Stop"));
}

/// Ctrl+Enter saves without a place. Esc and an empty text make no note. A click outside
/// keeps a typed text.
#[test]
fn the_field_saves_without_a_place_and_esc_closes_it() {
    let (mut harness, [track, _]) = midi_window();
    harness.state_mut().select_track(track);
    let arrangement = harness.state().active_tab();
    park(&mut harness);
    type_text(&mut harness, "an idea");
    press_key(&mut harness, Key::Enter, Modifiers::COMMAND);
    frames(&mut harness, 2);
    let note = controller(&harness).notes()[0].clone();
    assert_eq!((note.position, note.track), (None, None));

    park(&mut harness);
    type_text(&mut harness, "no");
    key(&mut harness, Key::Tab);
    assert_eq!(harness.state().active_tab(), arrangement);
    key(&mut harness, Key::Escape);
    assert!(!field_shows(&harness));
    park(&mut harness);
    key(&mut harness, Key::Enter);
    assert!(!field_shows(&harness), "an empty text makes no note");
    assert_eq!(notes(&harness), ["an idea"]);

    park(&mut harness);
    type_text(&mut harness, "wait");
    click_at(&mut harness, Pos2::new(700.0, 500.0), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(field_shows(&harness), "a typed text stays");
    park(&mut harness);
    type_text(&mut harness, " here");
    key(&mut harness, Key::Enter);
    assert_eq!(notes(&harness), ["an idea", "wait here"]);
    park(&mut harness);
    click_at(&mut harness, Pos2::new(700.0, 500.0), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!field_shows(&harness), "an empty field goes away");
}

/// The idea comes while another text field has the keys: they go back to it.
#[test]
fn the_keys_go_back_to_the_search_of_the_browser() {
    let mut harness = window();
    press_key(&mut harness, Key::F, Modifiers::COMMAND);
    type_text(&mut harness, "ki");
    let search = harness.ctx.memory(|m| m.focused());
    assert!(search.is_some());
    park(&mut harness);
    type_text(&mut harness, "later");
    key(&mut harness, Key::Enter);
    assert_eq!(notes(&harness), ["later"]);
    assert_eq!(harness.ctx.memory(|m| m.focused()), search);
}

/// Acceptance test 3: the keys of the window.
#[test]
fn the_keys_of_the_window_do_all_with_the_notes() {
    let (mut harness, [first, second]) = midi_window();
    add(&mut harness, "one", Some(5.0), Some(second));
    add(&mut harness, "two", Some(9.0), None);
    add(&mut harness, "three", None, None);
    harness.state_mut().select_track(first);
    key(&mut harness, Key::F3);
    assert_eq!(button(&harness).0, "Notes · 3");
    assert!(shows_text(&harness, "bar 5 · "));
    let depth = controller(&harness).history_depth();

    // Enter goes to the bar and the track.
    key(&mut harness, Key::Enter);
    assert_eq!(harness.state().selection.track(), Some(second));
    assert_eq!(harness.state().arrangement.start_marker(), 3840.0 * 4.0);
    assert_eq!(harness.state().shown_view(), Some(View::Arrangement));

    // Space sets done: the note goes to the end, and stays selected.
    controller_mut(&mut harness).sent.clear();
    key(&mut harness, Key::Space);
    assert_eq!(button(&harness).0, "Notes · 2");
    assert_eq!(notes(&harness), ["two", "three", "one"]);
    assert!(!controller(&harness).sent.join(" ").contains("Play"));
    key(&mut harness, Key::Space);
    assert_eq!(notes(&harness), ["one", "two", "three"]);

    // Shift+Enter edits the text. Esc leaves the old one, and the window stays open.
    key(&mut harness, Key::ArrowDown);
    press_key(&mut harness, Key::Enter, Modifiers::SHIFT);
    frames(&mut harness, 2);
    type_text(&mut harness, " more");
    key(&mut harness, Key::Enter);
    assert_eq!(notes(&harness), ["one", "two more", "three"]);
    press_key(&mut harness, Key::Enter, Modifiers::SHIFT);
    frames(&mut harness, 2);
    type_text(&mut harness, " and more");
    key(&mut harness, Key::Escape);
    assert!(harness.state().notes.open);
    assert_eq!(notes(&harness), ["one", "two more", "three"]);

    // Delete removes, and the message brings the note back.
    key(&mut harness, Key::Delete);
    assert_eq!(notes(&harness), ["one", "three"]);
    assert_eq!(timeline_clip_count(&harness), 2);
    assert!(shows_text(&harness, "Note removed"));
    click_exact(&mut harness, "Undo");
    frames(&mut harness, 2);
    assert_eq!(notes(&harness), ["one", "two more", "three"]);
    // The click on the message takes no keys from the window.
    for _ in 0..3 {
        key(&mut harness, Key::Delete);
    }
    assert!(notes(&harness).is_empty());
    assert!(shows_text(&harness, "No notes. Press Ctrl+Shift+N"));
    assert_eq!(button(&harness).0, "Notes");
    assert_eq!(controller(&harness).history_depth(), depth);
    key(&mut harness, Key::Escape);
    assert!(!harness.state().notes.open);
}

/// The same with the mouse, and the field at the bottom of the window.
#[test]
fn clicks_set_notes_to_done_and_the_field_adds_some() {
    let (mut harness, [_, second]) = midi_window();
    add(&mut harness, "one", Some(5.0), Some(second));
    let at = button(&harness).1.center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 2);
    let field = harness.query_all_by(|n| n.role() == egui::Role::TextInput);
    let field = field
        .map(|n| n.rect())
        .max_by(|a, b| a.top().total_cmp(&b.top()));
    click_at(&mut harness, field.unwrap().center(), Modifiers::NONE);
    for text in ["two", "three"] {
        type_text(&mut harness, text);
        key(&mut harness, Key::Enter);
    }
    assert_eq!(
        notes(&harness),
        ["one", "two", "three"],
        "the field keeps the keys"
    );
    click_exact(&mut harness, "Done: two");
    frames(&mut harness, 2);
    assert_eq!(notes(&harness), ["one", "three", "two"]);
    let name = controller(&harness).project().tracks()[1].name.clone();
    click_exact(&mut harness, &format!("bar 5 · {name}"));
    assert_eq!(harness.state().selection.track(), Some(second));
    let row = rects_of(&harness, "three")[0].center();
    double_click(&mut harness, row);
    frames(&mut harness, 2);
    type_text(&mut harness, "!");
    key(&mut harness, Key::Enter);
    assert_eq!(notes(&harness), ["one", "three!", "two"]);
    click_exact(&mut harness, "Delete all done notes");
    frames(&mut harness, 2);
    assert_eq!(notes(&harness), ["one", "three!"]);
    assert!(shows_text(&harness, "Note removed"));
}

/// Acceptance test 5: the number moves no control of the top bar.
#[test]
fn the_number_of_the_notes_moves_no_control() {
    for size in [1.0, 1.25] {
        let mut harness = window_with(|s| s.zoom = size);
        let bar = |h: &Window| {
            let all = controls(h).into_iter();
            all.map(|(_, _, r)| r)
                .filter(|r| r.top() < 40.0)
                .collect::<Vec<_>>()
        };
        let before = bar(&harness);
        assert!(before.len() > 4);
        for count in 1..=10 {
            add(&mut harness, &format!("idea {count}"), None, None);
            frames(&mut harness, 2);
            assert_eq!(button(&harness).0, format!("Notes · {count}"));
            assert_eq!(bar(&harness), before, "{count} notes at the size {size}");
        }
        // The button is the last control at the right end.
        let right = button(&harness).1.right();
        assert!(before.iter().all(|r| r.right() <= right + 0.5));
    }
}

/// The rows keep their parts apart in all themes and at a larger interface size.
#[test]
fn long_notes_show_no_text_over_text_in_all_themes() {
    use crate::settings::Theme;
    for (theme, size) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.25),
        (Theme::HighContrast, 1.0),
    ] {
        let mut harness = window_with(|s| {
            s.theme = theme;
            s.zoom = size;
        });
        let track = controller(&harness).project().tracks()[0].id;
        let long = "Хэт слишком громкий в припеве, and the bass covers the kick. ".repeat(8);
        add(&mut harness, &long, Some(33.0), Some(track));
        add(&mut harness, "short", None, None);
        let done = add(&mut harness, "done", Some(129.0), Some(track));
        controller_mut(&mut harness)
            .set_note_done(done, true)
            .unwrap();
        key(&mut harness, Key::F3);
        park(&mut harness);
        type_text(&mut harness, &long);
        frames(&mut harness, 2);
        assert!(field_shows(&harness));
        key(&mut harness, Key::Escape);
        assert!(harness.state().notes.open, "Esc closes the field first");
        let area = harness.ctx.memory(|m| m.area_rect(window_id("Notes")));
        let texts = texts_in(&harness, area.expect("the window shows"));
        let own: Vec<_> = texts
            .into_iter()
            .filter(|(t, _)| {
                ["Хэт", "short", "done", "bar ", "Delete"]
                    .iter()
                    .any(|p| t.starts_with(p))
            })
            .collect();
        assert!(own.len() >= 6, "{own:?}");
        assert_eq!(overlaps(&own), Vec::new(), "{theme:?}");
    }
}

/// The last work shows at the top of the window, and the setting hides it.
#[test]
fn the_window_shows_the_last_work_until_the_setting_hides_it() {
    let dir = sounder_test_dir::TestDir::new("window-notes");
    for show in [true, false] {
        let mut harness = window_with(|s| s.show_last_work = show);
        let c = controller_mut(&mut harness);
        c.set_tempo(99.0);
        c.save_project(Some(dir.join("song"))).unwrap();
        c.stop_autosave();
        key(&mut harness, Key::F3);
        assert_eq!(shows_text(&harness, "Last work ("), show);
    }
}

/// Phase 198: an open note goes away with its button or its menu, and comes back with "Undo".
#[test]
fn an_open_note_has_a_button_and_a_menu_to_delete_it() {
    let (mut harness, _) = midi_window();
    for text in ["one", "two", "three"] {
        add(&mut harness, text, None, None);
    }
    key(&mut harness, Key::F3);
    click_exact(&mut harness, "Delete the note: two");
    frames(&mut harness, 2);
    assert_eq!(notes(&harness), ["one", "three"]);
    assert!(controller(&harness).notes().iter().all(|n| !n.done));
    click_exact(&mut harness, "Undo");
    frames(&mut harness, 2);
    assert_eq!(notes(&harness), ["one", "two", "three"]);
    let row = rects_of(&harness, "three")[0].center();
    right_click(&mut harness, row);
    click_label(&mut harness, "Delete the note Delete");
    frames(&mut harness, 2);
    assert_eq!(notes(&harness), ["one", "two"]);
}
