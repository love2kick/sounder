use std::time::Duration;

use eframe::egui::Key;
use sounder_engine::{ChannelTarget, TrackId};

use super::edit_keys::{EditKey, clipboard_events_to_keys, edit_key, idle_key_text, key_owner};
use super::frame_times::{ACTIVE_FRAME, IDLE_FRAME, frame_time, next_frame_delay};
use super::playing::capture_text;
use super::startup::parse_window_size;
use super::status_bar::{audio_text, keys_text, selection_text, trim_number};
use super::toasts::{INFO_TOAST_SECONDS, TOAST_SECONDS, toast_place};
use super::whats_new::{WHATS_NEW, whats_new_title};
use super::*;
use crate::controller::{ClipRef, NewTrack, Notice, NoticeKind};
use crate::gui::messages::notice_text;
use crate::gui::theme;

#[test]
fn clipboard_events_become_keys() {
    let mut events = vec![
        egui::Event::Copy,
        egui::Event::Text("a".into()),
        egui::Event::Paste("x".into()),
        egui::Event::Cut,
    ];
    clipboard_events_to_keys(&mut events);
    let keys: Vec<(Key, bool, bool)> = events
        .iter()
        .filter_map(|event| match event {
            egui::Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } => Some((*key, *pressed, modifiers.command)),
            _ => None,
        })
        .collect();
    assert_eq!(
        keys,
        [
            (Key::C, true, true),
            (Key::C, false, true),
            (Key::V, true, true),
            (Key::V, false, true),
            (Key::X, true, true),
            (Key::X, false, true),
        ]
    );
    assert!(
        events.contains(&egui::Event::Text("a".into())),
        "other events stay"
    );
}

#[test]
fn frames_follow_the_play_frame_rate() {
    assert_eq!(
        frame_time(true, true, 30),
        Duration::from_secs_f64(1.0 / 30.0)
    );
    assert_eq!(
        frame_time(true, false, 60),
        Duration::from_secs_f64(1.0 / 60.0)
    );
    assert_eq!(frame_time(false, true, 20), ACTIVE_FRAME);
    assert_eq!(frame_time(false, false, 30), IDLE_FRAME);
}

#[test]
fn the_wait_to_the_next_frame_takes_off_the_frame_cost() {
    let frame = Duration::from_millis(33);
    assert_eq!(
        next_frame_delay(frame, Duration::from_millis(5)),
        Duration::from_millis(28)
    );
    assert_eq!(
        next_frame_delay(frame, Duration::from_millis(40)),
        Duration::ZERO
    );
}

#[test]
fn audio_text_gives_the_rate_and_the_block() {
    assert_eq!(audio_text(48_000, Some(240)), "48 kHz · 240");
    assert_eq!(audio_text(44_100, None), "44.1 kHz");
}

#[test]
fn trim_number_drops_trailing_zeros() {
    assert_eq!(trim_number(4.0), "4");
    assert_eq!(trim_number(1.5), "1.5");
    assert_eq!(trim_number(0.25), "0.25");
}

#[test]
fn selection_text_names_the_clip_or_the_track() {
    let mut controller = crate::controller::offline_controller();
    assert_eq!(selection_text(&controller, None, None), None);
    let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
    controller.add_scene("");
    controller.insert_midi_clip(track, 0, Some(1)).unwrap();
    let name = controller.project().track(track).unwrap().name.clone();
    assert_eq!(
        selection_text(&controller, None, Some(ChannelTarget::Track(track))),
        Some(format!("Track: {name}"))
    );
    let text = selection_text(&controller, Some(ClipRef::Slot(track, 0)), None).unwrap();
    assert!(text.starts_with("Clip: "), "{text}");
    assert!(text.ends_with(" · 1 bar"), "{text}");
    controller.shutdown();
}

#[test]
fn whats_new_has_a_title_and_changes() {
    let title = concat!("Sounder ", env!("CARGO_PKG_VERSION"), " (");
    assert!(whats_new_title().starts_with(title));
    assert!(
        WHATS_NEW
            .lines()
            .skip(1)
            .filter(|l| !l.trim().is_empty())
            .count()
            >= 3
    );
}

#[test]
fn edit_keys_that_do_nothing_get_a_text() {
    assert_eq!(edit_key(Key::V, true), Some(EditKey::Paste));
    assert_eq!(edit_key(Key::V, false), None);
    assert_eq!(edit_key(Key::Delete, false), Some(EditKey::Delete));
    assert_eq!(edit_key(Key::Delete, true), None);
    assert_eq!(
        idle_key_text(EditKey::Paste, false),
        Some("Ctrl+V: nothing to paste. Copy a clip, a slot or a device first.")
    );
    assert_eq!(idle_key_text(EditKey::Paste, true), None);
    for key in [
        EditKey::Copy,
        EditKey::Cut,
        EditKey::Duplicate,
        EditKey::Delete,
    ] {
        let text = idle_key_text(key, true).unwrap();
        assert!(text.len() <= 80 && text.ends_with('.'), "{text}");
    }
}

#[test]
fn toasts_show_under_or_over_the_widget() {
    use egui::{Align2, pos2, vec2};
    let room = egui::Rect::from_min_max(pos2(200.0, 100.0), pos2(1390.0, 600.0));
    let button = egui::Rect::from_min_size(pos2(300.0, 140.0), vec2(60.0, 20.0));
    let place = |y| toast_place(button.translate(vec2(0.0, y)), room);
    assert_eq!(place(0.0), (Align2::LEFT_TOP, pos2(300.0, 164.0)));
    assert_eq!(place(400.0), (Align2::LEFT_BOTTOM, pos2(300.0, 536.0)));
    // A button of the transport and one of the device panel.
    assert_eq!(place(-120.0), (Align2::LEFT_TOP, pos2(300.0, 100.0)));
    assert_eq!(place(600.0), (Align2::LEFT_BOTTOM, pos2(300.0, 600.0)));
}

#[test]
fn errors_and_clip_toasts_stay_longer() {
    let toast = |kind, clip| Toast {
        text: String::new(),
        kind,
        clip,
        undo: None,
        hold: false,
        until: None,
        near: None,
    };
    assert_eq!(toast(NoticeKind::Info, None).seconds(), INFO_TOAST_SECONDS);
    assert_eq!(toast(NoticeKind::Error, None).seconds(), TOAST_SECONDS);
    let clip = Some(ClipRef::Slot(TrackId(1), 0));
    assert_eq!(toast(NoticeKind::Info, clip).seconds(), TOAST_SECONDS);
    let done = Toast {
        undo: Some(ToastUndo::Edit(1)),
        ..toast(NoticeKind::Info, None)
    };
    assert_eq!(done.seconds(), TOAST_SECONDS);
    let replace = Toast { hold: true, ..done };
    assert!(replace.seconds() >= 10.0);
}

#[test]
fn edit_keys_go_to_the_place_of_the_last_click() {
    assert_eq!(
        key_owner(true, true, true, true, true, View::Session),
        "text field"
    );
    let notes = key_owner(false, true, true, true, true, View::Session);
    assert_eq!(notes, "notes");
    let browser = key_owner(false, false, true, true, true, View::Session);
    assert_eq!(browser, "browser");
    assert_eq!(
        key_owner(false, false, false, true, true, View::Session),
        "clip editor"
    );
    assert_eq!(
        key_owner(false, false, false, false, true, View::Session),
        "device"
    );
    assert_eq!(
        key_owner(false, false, false, false, false, View::Arrangement),
        "Arrangement"
    );
}

#[test]
fn window_size_reads_width_and_height() {
    assert_eq!(parse_window_size("1920x1080"), Some([1920.0, 1080.0]));
    assert_eq!(parse_window_size(" 1400 X 860 "), Some([1400.0, 860.0]));
    assert_eq!(parse_window_size("1920"), None);
    assert_eq!(parse_window_size("10x10"), None);
    assert_eq!(parse_window_size("ax860"), None);
}

#[test]
fn keys_text_shows_octave_velocity_and_target() {
    let mut keyboard = ComputerKeyboard::default();
    assert_eq!(
        keys_text(&keyboard, Some("12 Lead")),
        "Keys: C3 · vel 100 → 12 Lead"
    );
    assert_eq!(
        keys_text(&keyboard, None),
        "Keys: C3 · vel 100 → no track (click a MIDI track)"
    );
    keyboard.scale = Some(sounder_model::ProjectScale {
        root: 9,
        scale: sounder_core::midi::Scale::Minor,
    });
    assert_eq!(
        keys_text(&keyboard, Some("1 Bass")),
        "Keys: A minor · C3 · vel 100 → 1 Bass"
    );
    keyboard.enabled = false;
    assert_eq!(keys_text(&keyboard, Some("1 Bass")), "Keys: off");
}

#[test]
fn capture_text_names_the_clip_and_its_place() {
    use crate::controller::NewTrack;
    let mut controller = crate::controller::offline_controller();
    let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
    controller.rename_track(track, "Lead").unwrap();
    controller.add_scene("");
    controller.add_scene("");
    controller.insert_midi_clip(track, 1, Some(1)).unwrap();
    controller
        .rename_clip(ClipRef::Slot(track, 1), "Capture 3")
        .unwrap();
    assert_eq!(
        capture_text(&controller, ClipRef::Slot(track, 1), 1),
        "Clip 'Capture 3' in slot 2 of Lead"
    );
    let id = controller
        .insert_timeline_midi_clip(track, 7_680.0, 1_920.0)
        .unwrap();
    assert_eq!(
        capture_text(&controller, ClipRef::Timeline(id), 2),
        "Clip 'MIDI clip' on Lead at bar 3 and 1 more"
    );
}

#[test]
fn notice_text_marks_errors() {
    let error = Notice {
        kind: NoticeKind::Error,
        text: "bad".into(),
    };
    let info = Notice {
        kind: NoticeKind::Info,
        text: "good".into(),
    };
    let palette = theme::Palette::of(&egui::Visuals::dark());
    assert_eq!(notice_text(&error, &palette).text(), "bad");
    assert_eq!(notice_text(&info, &palette).text(), "good");
}
