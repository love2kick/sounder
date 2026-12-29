//! Window tests of phase 149: what a cell holds, the selection of a cell, "●" of the
//! transport bar with its target, and a Replace that a person can take back.

use super::cells::{BAR, cell, cell_texts, cells_window, click_part, engine, put_clip, sent};
use super::*;
use crate::settings::Theme;
use sounder_engine::{LaneStatus, Queued};
use sounder_model::{AutomationOwner, AutomationTarget};
use sounder_test_dir::{TestDir, WithDir};

/// What "●" does now: its state, and its hint with the target.
fn press(harness: &Harness<'static, SounderApp>) -> (bool, String) {
    let press = harness.state().record_press(controller(harness));
    (press.on, press.hint)
}

/// Give the message of the window.
fn message(harness: &Harness<'static, SounderApp>) -> String {
    let toast = harness.state().toasts.shown();
    toast.map_or_else(String::new, |toast| toast.text.clone())
}

/// Tell if the painted text `text` in `area` is cut ("Em…").
fn is_cut(harness: &Harness<'static, SounderApp>, area: Rect, text: &str) -> bool {
    harness.output().shapes.iter().any(|c| match &c.shape {
        egui::epaint::Shape::Text(t) if area.contains(t.pos) && t.galley.text() == text => {
            t.galley.elided || !c.clip_rect.contains_rect(t.visual_bounding_rect())
        }
        _ => false,
    })
}

/// Put a clip of the demo audio into the first cell of `track`.
fn put_audio(live: &mut Controller, track: TrackId) {
    let buffer = sounder_core::buffer::AudioBuffer::new(48_000, vec![vec![0.2; 96_000]; 2]);
    let clip = sounder_model::AudioTimelineClip::new(sounder_model::ClipModel {
        source: sounder_model::ClipSource::Memory(std::sync::Arc::new(buffer)),
        sample_rate: 48_000,
        params: sounder_model::ClipParams {
            looped: true,
            ..sounder_model::ClipParams::full(96_000, 0.0, 48_000.0)
        },
    });
    let clip = sounder_model::SlotClip::Audio(clip);
    live.add_scenes_until(1);
    live.set_slot_for_test(track, 0, sounder_model::SlotModel::new("Loop", None, clip));
}

/// C-3: a cell names its content in words: "MIDI", "Audio" or "Empty". The words fit, they do
/// not cover other texts, and they reach the contrast of 4.5:1, in all themes, at 100 % and at
/// 125 %.
#[test]
fn a_cell_tells_its_content_in_all_themes() {
    for (theme, zoom) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.0),
        (Theme::HighContrast, 1.0),
        (Theme::Dark, 1.25),
        (Theme::Light, 1.25),
        (Theme::HighContrast, 1.25),
    ] {
        let (mut harness, [drums, synth, audio]) = cells_window();
        settings::apply_theme(&harness.ctx, theme);
        harness.ctx.set_zoom_factor(zoom);
        put_clip(controller_mut(&mut harness), drums, 0);
        put_audio(controller_mut(&mut harness), audio);
        frames(&mut harness, 3);
        for (track, kind) in [(drums, "MIDI"), (audio, "Audio"), (synth, "Empty")] {
            for hovered in [false, true] {
                let at = cell(&harness, track, 0);
                let to = if hovered {
                    at.center()
                } else {
                    Pos2::new(2.0, 2.0)
                };
                hover(&mut harness, to);
                let texts = texts_in(&harness, at.shrink(2.0));
                assert!(texts.iter().any(|(t, _)| t == kind), "{theme:?} {texts:?}");
                assert_eq!(overlaps(&texts), [], "{theme:?} {zoom}");
                assert!(
                    !is_cut(&harness, at, kind),
                    "{theme:?} {zoom}: {kind} is cut"
                );
                for (text, rect) in &texts {
                    assert!(at.contains_rect(*rect), "{text} {rect:?} {at:?}");
                }
                assert!(texts.iter().all(|(t, _)| !t.contains('●')), "{texts:?}");
                assert_eq!(
                    texts.iter().any(|(t, _)| t == "+ 4 bars"),
                    hovered && kind == "Empty",
                    "the button shows only under the pointer"
                );
            }
        }
        let visuals = harness.ctx.global_style().visuals.clone();
        let plate = visuals.panel_fill.blend(visuals.faint_bg_color);
        let ink = visuals.weak_text_color();
        let ratio = theme::contrast(plate.blend(ink), plate);
        assert!(ratio >= 4.5, "{theme:?}: Empty has {ratio:.2}");
    }
}

/// C-1, C-2: a click on the free part of an empty cell only selects it and its line, also in a
/// free row and on an audio track. Then the cell shows its button, and one click on it makes the
/// clip. A double-click on the free part makes nothing.
#[test]
fn a_click_on_the_free_part_of_a_cell_only_selects() {
    let (mut harness, [_, synth, audio]) = cells_window();
    put_clip(controller_mut(&mut harness), synth, 1);
    frames(&mut harness, 2);
    let steps = controller(&harness).history_depth();
    sent(&mut harness);
    for (track, row) in [(synth, 0), (audio, 1), (synth, 5)] {
        let at = cell(&harness, track, row);
        click_part(&mut harness, at, "Empty");
        click_part(&mut harness, at, "Empty");
        let session = &harness.state().session;
        assert_eq!(session.selection(), (Some((track, row)), None));
        if row < 2 {
            assert_eq!(controller(&harness).selected_scene(), row);
        }
    }
    assert_eq!(controller(&harness).history_depth(), steps, "no edit");
    assert_eq!(sent(&mut harness), "", "no launch, no stop, no recording");
    assert_eq!(controller(&harness).project().scenes().len(), 2);

    // The selected cell keeps its button without the pointer.
    hover(&mut harness, Pos2::new(2.0, 2.0));
    let at = cell(&harness, synth, 5);
    assert_eq!(cell_texts(&harness, at), ["■", "Empty", "+ 4 bars"]);
    click_part(&mut harness, at, "+ 4 bars");
    assert_eq!(controller(&harness).slot_bars(synth, 5), Some(4.0));
}

/// C-2: "●" and Ctrl+R record into the selected cell of the Session view. The hint names the
/// target. While a cell records or waits, they end or cancel it, also with another cell selected.
#[test]
fn the_record_button_follows_the_selected_cell() {
    let (mut harness, [drums, synth, _]) = cells_window();
    put_clip(controller_mut(&mut harness), drums, 0);
    controller_mut(&mut harness)
        .rename_track(synth, "Bass")
        .unwrap();
    frames(&mut harness, 2);
    let at = cell(&harness, synth, 1);
    click_part(&mut harness, at, "Empty");
    let (on, hint) = press(&harness);
    assert!(!on);
    let target = format!("Record into {synth} Bass, line 2 (4 bars)");
    assert!(hint.starts_with(&target), "{hint}");
    sent(&mut harness);
    press_key(&mut harness, Key::R, Modifiers::COMMAND);
    frames(&mut harness, 2);
    let commands = sent(&mut harness);
    assert!(
        commands.contains(&format!("RecordLine {{ track: {synth:?}, scene: 1")),
        "{commands}"
    );
    assert!(!commands.contains("SetArrangementRecord"), "{commands}");
    assert!(harness.state().keyboard.enabled, "the keys play the notes");

    // It waits: the button cancels, also when the person selects another cell.
    let waits = LaneStatus {
        queued: Some(Queued::Record(1)),
        fires_at: 2.0 * BAR,
        ..LaneStatus::default()
    };
    engine(&mut harness, BAR, &[(synth, waits)]);
    let other = cell(&harness, drums, 2);
    click_part(&mut harness, other, "Empty");
    let (on, hint) = press(&harness);
    assert!(on && hint.starts_with(&format!("Cancel the recording in {synth} Bass, line 2")));
    let records = LaneStatus {
        recording: Some(1),
        record_start: BAR,
        record_length: Some(4.0 * BAR),
        ..LaneStatus::default()
    };
    engine(&mut harness, 2.0 * BAR, &[(synth, records)]);
    assert!(press(&harness).1.starts_with("End the recording in"));
    sent(&mut harness);
    click_exact(&mut harness, "●");
    assert!(sent(&mut harness).contains(&format!("PressSlot({synth:?}, 1)")));
    engine(&mut harness, 3.0 * BAR, &[(synth, LaneStatus::default())]);

    // A full MIDI cell: the overdub, and a second press ends it.
    let at = cell(&harness, drums, 0);
    click_at(&mut harness, at.center(), Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(
        press(&harness).1.starts_with("Overdub into \""),
        "{:?}",
        press(&harness)
    );
    click_exact(&mut harness, "●");
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).clip_overdub(), Some((drums, 0)));
    let (on, hint) = press(&harness);
    assert!(on && hint.starts_with("End the overdub in"), "{hint}");
    press_key(&mut harness, Key::R, Modifiers::COMMAND);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).clip_overdub(), None);
}

/// C-2: without a cell that can record, "●" starts nothing and a message tells what to do. The
/// way to record a played session stays: the toolbar and the "Record" menu, from each view.
#[test]
fn the_record_button_never_starts_a_surprise() {
    let (mut harness, [drums, _, audio]) = cells_window();
    let group = controller_mut(&mut harness).group_tracks(&[drums]).unwrap();
    frames(&mut harness, 2);
    let steps = controller(&harness).history_depth();
    let nothing = |harness: &mut Harness<'static, SounderApp>, text: &str| {
        sent(harness);
        harness.state_mut().toasts.end();
        click_exact(harness, "●");
        frames(harness, 2);
        let shown = message(harness);
        assert!(shown.contains(text), "{shown}");
        assert!(shown.contains("● Record to the arrangement"), "{shown}");
        assert_eq!(sent(harness), "");
        assert!(!controller(harness).is_arrangement_recording());
    };
    nothing(&mut harness, "Click an empty cell of a MIDI track first");
    let at = cell(&harness, audio, 0);
    click_part(&mut harness, at, "Empty");
    nothing(&mut harness, "is an audio track");
    let at = cell(&harness, group, 0);
    click_at(&mut harness, at.center(), Modifiers::NONE);
    nothing(&mut harness, "A group has no clips");
    assert_eq!(controller(&harness).history_depth(), steps);

    // Without an audio output the start of an arrangement recording gives this message.
    let started = "The audio output does not run";
    // The Arrangement view and the mixer: the arrangement, as before.
    for view in [View::Arrangement, View::Mixer] {
        harness.state_mut().view = view;
        frames(&mut harness, 2);
        assert!(press(&harness).1.starts_with("Record to the arrangement"));
        harness.state_mut().toasts.end();
        press_key(&mut harness, Key::R, Modifiers::COMMAND);
        frames(&mut harness, 2);
        assert!(message(&harness).starts_with(started));
    }

    // The Session: the toolbar and the menu record the arrangement.
    harness.state_mut().view = View::Session;
    frames(&mut harness, 2);
    let item = "● Record to the arrangement";
    let toolbar = rects_of(&harness, item);
    assert_eq!(toolbar.len(), 1);
    for from_menu in [false, true] {
        harness.state_mut().toasts.end();
        if from_menu {
            click_exact(&mut harness, "Record ⏷");
            frames(&mut harness, 3);
        }
        let now = rects_of(&harness, item).into_iter();
        let mut now = now.filter(|rect| from_menu != toolbar.contains(rect));
        click_at(&mut harness, now.next().unwrap().center(), Modifiers::NONE);
        frames(&mut harness, 2);
        assert!(message(&harness).starts_with(started), "{from_menu}");
    }

    // While it runs, "●" ends it in each view, also with a selected cell.
    for view in [View::Session, View::Arrangement, View::Mixer] {
        harness.state_mut().view = view;
        controller_mut(&mut harness).start_capture_for_tests();
        frames(&mut harness, 2);
        let (on, hint) = press(&harness);
        assert!(on && hint.starts_with("End the recording to the arrangement"));
        click_exact(&mut harness, "●");
        frames(&mut harness, 2);
        assert!(!controller(&harness).is_arrangement_recording(), "{view:?}");
    }
}

/// A window with a line in the grid and an arrangement with a clip, automation and a locator.
fn song_window() -> (WithDir<Harness<'static, SounderApp>>, TrackId) {
    let (mut harness, [_, synth, _]) = cells_window();
    let live = controller_mut(&mut harness);
    put_clip(live, synth, 0);
    let clip = live
        .insert_timeline_midi_clip(synth, 9.0 * BAR, BAR)
        .unwrap();
    assert!(live.project().clip(clip).is_some());
    live.add_locator(9.0 * BAR, "Old part");
    let dir = TestDir::new("song-copies");
    live.use_archive(&dir, false);
    let owner = AutomationOwner::Track(synth);
    let pan = AutomationTarget::Pan;
    live.add_automation_lane(owner, pan).unwrap();
    live.add_automation_point(owner, pan, BAR, 0.5).unwrap();
    frames(&mut harness, 2);
    (WithDir::new(harness, dir), synth)
}

/// Replace the arrangement with "Make song", as a person does.
fn replace(harness: &mut Harness<'static, SounderApp>) {
    harness.state_mut().view = View::Session;
    frames(harness, 3);
    for label in ["Make song", "Replace the arrangement"] {
        click_exact(harness, label);
        frames(harness, 3);
    }
    let button = rects_of(harness, "Make song");
    let modal = button.iter().max_by(|a, b| a.top().total_cmp(&b.top()));
    click_at(harness, modal.unwrap().center(), Modifiers::NONE);
    frames(harness, 3);
}

/// R-2, R-3: the window names in one line what goes away, "At the end" is the first choice,
/// and the message after a Replace has an "Undo" that brings all back.
#[test]
fn a_replace_tells_what_goes_and_its_message_takes_it_back() {
    let (mut harness, _) = song_window();
    let before = controller(&harness).project_file_text();
    click_exact(&mut harness, "Make song");
    frames(&mut harness, 3);
    let question = harness.state().make_song.as_ref().unwrap();
    assert_eq!(question.place, ArrangePlace::End);
    let line = "Replace removes 1 clip, 1 automation lane and 1 locator. Undo or File → Versions… \
                brings it back.";
    let all = Rect::from_min_size(Pos2::ZERO, SIZE);
    let texts = texts_in(&harness, all);
    let (_, rect) = texts
        .iter()
        .find(|(text, _)| text == line)
        .expect("the line");
    assert!(rect.height() < 20.0, "one line: {rect:?}");
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).project_file_text(), before);

    let copies = controller(&harness).versions(None).unwrap().len();
    replace(&mut harness);
    assert_ne!(controller(&harness).project_file_text(), before);
    assert_eq!(
        controller(&harness).versions(None).unwrap().len(),
        copies + 1
    );
    assert!(message(&harness).ends_with("The arrangement from before is in File → Versions…."));
    // Another message waits: the "Undo" stays at least 10 seconds.
    harness.state_mut().add_notice(Notice {
        kind: NoticeKind::Error,
        text: "Another message".into(),
    });
    let start = harness.ctx.input(|i| i.time);
    while harness.ctx.input(|i| i.time) - start < 10.0 {
        harness.step();
    }
    click_exact(&mut harness, "Undo");
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).project_file_text(), before);
    assert_eq!(message(&harness), "Another message");
}

/// R-2: the "Undo" of the message takes back only its own step: with another edit, or an undo
/// with the keys, it goes away.
#[test]
fn the_undo_of_the_message_goes_away_with_the_next_edit() {
    for edit in [true, false] {
        let (mut harness, synth) = song_window();
        replace(&mut harness);
        assert_eq!(rects_of(&harness, "Undo").len(), 1);
        if edit {
            controller_mut(&mut harness)
                .rename_track(synth, "Bass")
                .unwrap();
        } else {
            press_key(&mut harness, Key::Z, Modifiers::COMMAND);
        }
        frames(&mut harness, 2);
        assert!(rects_of(&harness, "Undo").is_empty());
        assert_eq!(message(&harness), "");
        assert_eq!(
            controller(&harness).project().track(synth).unwrap().name == "Bass",
            edit
        );
    }
}

/// R-3: "Versions…" lists the copy, and it opens as a project without a file, with the old
/// arrangement. The question about unsaved changes comes first.
#[test]
fn the_versions_window_opens_the_copy_from_before_a_replace() {
    let (mut harness, _) = song_window();
    replace(&mut harness);
    click_exact(&mut harness, "File");
    frames(&mut harness, 3);
    click_label(&mut harness, "Versions…");
    frames(&mut harness, 3);
    wait_for(&mut harness, "the list", |h| {
        !labels_with(h, "")
            .iter()
            .all(|label| !label.ends_with("Before Replace"))
    });
    let row = labels_with(&harness, "")
        .into_iter()
        .find(|l| l.ends_with("Before Replace"));
    click_exact(&mut harness, &row.unwrap());
    frames(&mut harness, 3);
    click_exact(&mut harness, "Open as copy");
    frames(&mut harness, 3);
    click_label(&mut harness, "Do not save");
    frames(&mut harness, 3);
    let live = controller(&harness);
    assert!(live.project_path().is_none());
    assert!(
        live.project_name().starts_with("Untitled ("),
        "{}",
        live.project_name()
    );
    let locators = &live.project().song().locators;
    assert_eq!(
        locators.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(),
        ["Old part"]
    );
}

/// R-3: a copy that cannot be written stops the Replace. The window asks again, Enter does not
/// answer it, and only the button replaces without the copy.
#[test]
fn a_replace_without_its_copy_asks_again() {
    let (mut harness, _) = song_window();
    let folder = harness.dir().join("no-copy");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("archive"), "a file, not a folder").unwrap();
    controller_mut(&mut harness).use_archive(&folder, false);
    let before = controller(&harness).project_file_text();
    replace(&mut harness);
    assert!(shows_text(&harness, "Replace without a copy?"));
    assert!(shows_text(
        &harness,
        "Nothing changed. Sounder cannot keep a copy"
    ));
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).project_file_text(), before);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!shows_text(&harness, "Replace without a copy?"));

    replace(&mut harness);
    let button = rects_of(&harness, "Replace without a copy");
    click_at(&mut harness, button[0].center(), Modifiers::NONE);
    frames(&mut harness, 3);
    assert_ne!(controller(&harness).project_file_text(), before);
    assert!(
        !message(&harness).contains("Versions"),
        "{}",
        message(&harness)
    );
    click_exact(&mut harness, "Undo");
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).project_file_text(), before);
}
