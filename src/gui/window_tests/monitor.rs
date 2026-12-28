//! Window tests of phase 196: "Dim", "Mono", "Ref", the listening time and the window
//! "Reference".

use std::path::PathBuf;

use super::mixer::Window;
use super::settings_tabs::{open_tab, test_dir};
use super::*;
use crate::controller::NewTrack;
use crate::monitor_choices::MonitorChoices;
use crate::settings::Settings;

const CMD_ALT: Modifiers = Modifiers {
    alt: true,
    ..Modifiers::COMMAND
};

fn controller_mut(harness: &mut Window) -> &mut Controller {
    let controller = harness.state_mut().controller.as_mut();
    controller.expect("the window runs")
}

/// Write a song of `seconds` seconds: a sine at 8 kHz that gets louder.
fn song(dir: &std::path::Path, name: &str, seconds: u32) -> PathBuf {
    let path = dir.join(name);
    let frames = seconds * 8_000;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + frames * 2).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    for value in [1_u16, 1, 0x1F40, 0, 0x3E80, 0, 2, 16] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(frames * 2).to_le_bytes());
    for n in 0..frames {
        let level = 24_000.0 * n as f32 / frames as f32;
        let sample = ((n as f32 * 0.4).sin() * level) as i16;
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Open a window with an empty project and the settings file `file`.
fn file_window(file: &std::path::Path) -> Window {
    let mut saved = Settings::load(file).unwrap_or_default();
    whats_new_title().clone_into(&mut saved.whats_new_seen);
    let mut controller = offline_controller();
    controller.stop_autosave();
    let mut harness = open_window(controller, saved.clone(), View::Session);
    harness.state_mut().settings = SettingsUi::new(saved, Some(file.to_owned()));
    harness
}

/// The rectangle of a button of the top bar.
fn top(harness: &Window, label: &str) -> Rect {
    let mut rects = rects_of(harness, label).into_iter();
    rects
        .find(|rect| rect.top() < 30.0)
        .unwrap_or_else(|| panic!("no {label}"))
}

fn is_lit(harness: &Window, label: &str) -> bool {
    use egui::accesskit::Toggled;
    let mut nodes = harness.query_all_by_label(label);
    let node = nodes.find(|n| n.rect().top() < 30.0).expect("the button");
    let node = node.accesskit_node();
    node.toggled() == Some(Toggled::True) || node.is_selected() == Some(true)
}

/// Acceptance test 5: the key lights "Dim", the choice -20 dB comes back with the settings
/// file, and "Dim" does not.
#[test]
fn dim_is_off_at_each_start_and_keeps_its_level() {
    let dir = test_dir("monitor");
    let file = dir.join("settings.ron");
    let mut harness = file_window(&file);
    assert!(!is_lit(&harness, "Dim"));
    press_key(&mut harness, Key::Q, CMD_ALT);
    frames(&mut harness, 2);
    assert!(is_lit(&harness, "Dim") && controller(&harness).dim());
    assert_eq!(controller(&harness).monitor_choices().dim_db, -12.0);
    let at = top(&harness, "Dim").center();
    right_click(&mut harness, at);
    click_exact(&mut harness, "-20 dB");
    frames(&mut harness, 3);
    let sent = &controller(&harness).sent;
    assert_eq!(sent.last().unwrap(), "SetOutput { gain: 0.1, mono: false }");
    assert_eq!(controller(&harness).history_depth(), 0);
    drop(harness);

    let mut harness = file_window(&file);
    assert!(!is_lit(&harness, "Dim") && !controller(&harness).dim());
    assert_eq!(controller(&harness).monitor_choices().dim_db, -20.0);
    let at = top(&harness, "Mono").center();
    click_at(&mut harness, at, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(is_lit(&harness, "Mono") && controller(&harness).mono());
    std::fs::remove_dir_all(dir).unwrap();
}

/// The keys with a Russian layout: eframe gives the key of the place, with no text for
/// Ctrl. A held key works once.
#[test]
fn the_keys_work_by_their_place_and_only_once() {
    let dir = test_dir("monitor-keys");
    let mut harness = file_window(&dir.join("settings.ron"));
    let press = |key, repeat| Event::Key {
        key,
        physical_key: Some(key),
        pressed: true,
        repeat,
        modifiers: CMD_ALT,
    };
    for key in [Key::Q, Key::M] {
        for repeat in [false, true, true] {
            harness.input_mut().events.push(press(key, repeat));
            frames(&mut harness, 1);
        }
    }
    frames(&mut harness, 1);
    assert!(controller(&harness).dim() && controller(&harness).mono());
    // Without Alt it is another command.
    press_key(&mut harness, Key::M, Modifiers::COMMAND);
    assert!(controller(&harness).mono());
    std::fs::remove_dir_all(dir).unwrap();
}

/// The loudness line of the window "Reference".
fn loudness(harness: &Window) -> String {
    let mut texts = texts_in(harness, Rect::EVERYTHING).into_iter();
    let line = texts.find(|(text, _)| text.contains("LUFS · mix"));
    line.expect("the loudness line").0
}

/// The controls of the top bar in one row: their labels and places.
fn top_row(harness: &Window) -> Vec<(String, Rect)> {
    let area = Rect::from_min_size(Pos2::ZERO, egui::vec2(2_000.0, 28.0));
    let nodes = harness.query_all_by(|n| n.label().is_some_and(|l| !l.is_empty()));
    let nodes = nodes.filter_map(|n| Some((n.accesskit_node().label()?, n.rect())));
    nodes
        .filter(|(_, rect)| area.contains_rect(*rect) && rect.width() > 0.0)
        .collect()
}

/// Acceptance test 5 and 6: no control of the top bar moves when the time shows, and
/// nothing overlaps at 1280 points, at 125 % and with "Larger text".
#[test]
fn the_top_bar_has_room_and_nothing_moves() {
    for (width, zoom, larger) in [
        (1_280.0, 1.0, false),
        (1_280.0, 1.0, true),
        (1_280.0, 1.25, false),
        (1_280.0, 1.25, true),
    ] {
        let case = format!("{width} {zoom} {larger}");
        let mut harness = window_with(|s| {
            s.zoom = zoom;
            s.larger_text = larger;
            s.listening_time_after = Some(45);
        });
        harness.set_size(egui::vec2(width, 720.0) / zoom);
        frames(&mut harness, 4);
        let labels = ["File", "Edit", "View", "Dim", "Mono", "Ref"];
        let before = labels.map(|label| top(&harness, label));
        let notes = harness.state().notes.button_rect();
        // The menus, the monitor and the notes in their order, inside the window.
        let mut order = before.to_vec();
        order.extend(notes);
        for pair in order.windows(2) {
            assert!(pair[0].right() <= pair[1].left() + 0.5, "{case}: {order:?}");
        }
        let edge = width / zoom;
        assert!(order.last().unwrap().right() <= edge, "{case}: {order:?}");
        controller_mut(&mut harness).listen_for(72);
        controller_mut(&mut harness).set_dim(true);
        frames(&mut harness, 3);
        let time = top(&harness, "1:12");
        assert!(time.right() <= before[3].left(), "{case}");
        // The cell of the time ends before the menus.
        assert!(time.left() >= before[2].right(), "{case}: {time:?}");
        assert_eq!(labels.map(|label| top(&harness, label)), before, "{case}");
        assert_eq!(harness.state().notes.button_rect(), notes, "{case}");
        let row = top_row(&harness);
        assert_eq!(overlaps(&row), [], "{case}: {row:?}");
        // "Off" hides the time, and nothing moves.
        let settings = &mut harness.state_mut().settings;
        settings.update(|s| s.listening_time_after = None).unwrap();
        frames(&mut harness, 2);
        assert!(rects_of(&harness, "1:12").is_empty(), "{case}");
        assert_eq!(labels.map(|label| top(&harness, label)), before, "{case}");
    }
}

/// LS-30: the hint of "Dim" has the time, and Settings → Audio has the choice.
#[test]
fn the_hint_of_dim_tells_the_listening_time() {
    let mut harness = window();
    controller_mut(&mut harness).listen_for(72);
    let at = top(&harness, "Dim").center();
    harness.input_mut().events.push(Event::PointerMoved(at));
    frames(&mut harness, 3);
    let hint = harness
        .state()
        .info
        .text()
        .map(str::to_owned)
        .expect("a hint");
    assert!(hint.contains("1 h 12 min without a break"), "{hint}");
    open_tab(&mut harness, settings::Tab::Audio);
    assert!(shows_text(&harness, "Show the listening time after"));
}

/// LS-28: right-click "Ref", the overview, the keys, the last files and the loudness line.
#[test]
fn the_reference_window_shows_the_file_and_sets_the_position() {
    let dir = test_dir("monitor-window");
    let (first, second) = (song(&dir, "first.wav", 60), song(&dir, "second.wav", 30));
    let file = dir.join("settings.ron");
    let mut saved = Settings::default();
    saved.set_monitor_choices(&MonitorChoices {
        files: vec![first.clone(), second.clone()],
        ..MonitorChoices::default()
    });
    saved.save(&file).unwrap();
    let mut harness = file_window(&file);
    let track = NewTrack::Midi(None);
    controller_mut(&mut harness).add_track(track, None).unwrap();
    frames(&mut harness, 3);
    assert!(controller(&harness).loaded_reference().is_none());
    let at = top(&harness, "Ref").center();
    right_click(&mut harness, at);
    wait_for(&mut harness, "the reference", |h| {
        controller(h).loaded_reference().is_some()
    });
    frames(&mut harness, 2);
    // The window opens and plays nothing.
    assert!(!is_lit(&harness, "Ref"));
    assert!(shows_text(&harness, "0:00 of 1:00"));
    assert!(loudness(&harness).starts_with("Reference "));

    let overview = rects_of(&harness, "Overview of the reference")[0];
    let half = overview.center();
    click_at(&mut harness, half, Modifiers::NONE);
    frames(&mut harness, 2);
    let position = |h: &Window| controller(h).reference_position();
    assert!((position(&harness) - 30.0).abs() < 0.3);
    // The window has the keys: 10 s for each press. Delete does not remove the track.
    press_key(&mut harness, Key::ArrowRight, Modifiers::NONE);
    assert!((position(&harness) - 40.0).abs() < 0.3);
    press_key(&mut harness, Key::ArrowLeft, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowLeft, Modifiers::NONE);
    assert!((position(&harness) - 20.0).abs() < 0.3);
    press_key(&mut harness, Key::Delete, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).project().tracks().len(), 1);

    press_key(&mut harness, Key::R, CMD_ALT);
    frames(&mut harness, 2);
    assert!(is_lit(&harness, "Ref") && controller(&harness).hears_reference());
    // The buttons keep their places while the values change.
    let button = rects_of(&harness, "Match the loudness")[0];
    click_exact(&mut harness, "Match the loudness");
    frames(&mut harness, 2);
    assert!(!controller(&harness).monitor_choices().match_loudness);
    assert_eq!(rects_of(&harness, "Match the loudness")[0], button);
    assert!(loudness(&harness).ends_with("gain   0.0 dB"));

    // Another file from the list: it is the first one, and "Ref" stays on.
    let row = rects_of(&harness, "second.wav")[0].center();
    click_at(&mut harness, row, Modifiers::NONE);
    wait_for(&mut harness, "the second file", |h| {
        !controller(h).reference_loads()
    });
    frames(&mut harness, 2);
    assert!(controller(&harness).hears_reference());
    assert_eq!(position(&harness), 0.0);
    let kept = Settings::load(&file).unwrap();
    assert_eq!(kept.reference_files, [second, first]);
    assert!(!kept.reference_match);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(!harness.state().monitor.open);
    assert_eq!(controller(&harness).history_depth(), 1, "only the track");
    std::fs::remove_dir_all(dir).unwrap();
}
