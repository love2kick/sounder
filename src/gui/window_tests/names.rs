//! Window tests of phase 158: the rename of a track in its header, the text of
//! an undo and a redo with the track that they select, and the "Mixer row" of
//! the Session in the settings.

use super::add_instrument::{bus_window, instrument_at, name_at, order};
use super::mixer::Window;
use super::*;
use crate::controller::NewTrack;
use crate::gui::actions::HistoryAction;
use crate::settings::Settings;

const VIEWS: [View; 3] = [View::Session, View::Arrangement, View::Mixer];

fn double_click(harness: &mut Window, at: Pos2) {
    // The click before is not a part of the double-click.
    frames(harness, 4);
    super::space::double_click(harness, at);
    frames(harness, 2);
}

fn name(harness: &Window, track: TrackId) -> &str {
    let track = controller(harness).project().track(track).unwrap();
    &track.name
}

fn is_open(harness: &Window) -> bool {
    super::super::track_name::is_open(&harness.ctx)
}

fn view_rect(harness: &Window) -> Rect {
    harness.state().layout_rects.0
}

/// The controls of the window without the text fields.
fn buttons(harness: &Window) -> Vec<(String, Rect)> {
    let window = Rect::from_min_size(Pos2::ZERO, SIZE);
    let mut rects = control_rects(harness, window);
    rects.retain(|(name, _)| !name.starts_with("TextInput"));
    rects
}

/// Press "Undo" (Ctrl+Z) or "Redo" (Ctrl+Shift+Z).
fn step(harness: &mut Window, modifiers: Modifiers) {
    press_key(harness, Key::Z, modifiers);
    frames(harness, 3);
}

const UNDO: Modifiers = Modifiers::COMMAND;
const REDO: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

/// B-6: a double-click on the name opens the field in its place. No control moves,
/// and the keys go into the text: no note, no stop or start of the song, no clip.
#[test]
fn a_double_click_renames_a_track_in_each_view() {
    for (view, zoom) in VIEWS.into_iter().flat_map(|v| [(v, 1.0), (v, 1.25)]) {
        let (mut harness, [bus, bass, keys, _]) = bus_window(view);
        harness.state_mut().update_settings(|s| s.zoom = zoom);
        frames(&mut harness, 4);
        let at = name_at(&harness, bass);
        click_at(&mut harness, at, Modifiers::NONE);
        frames(&mut harness, 4);
        let before = buttons(&harness);
        let steps = controller(&harness).history_depth();
        double_click(&mut harness, at);
        assert!(is_open(&harness), "{view:?}");
        assert_eq!(
            buttons(&harness),
            before,
            "{view:?} {zoom}: a control moved"
        );
        let detail = harness.state().settings.saved().detail_tab;
        for key in [Key::A, Key::Space, Key::Delete] {
            press_key(&mut harness, key, Modifiers::NONE);
        }
        type_text(&mut harness, "Deep sub");
        assert!(harness.state().keyboard.held_notes().is_empty());
        assert!(!controller(&harness).settings().playing);
        assert_eq!(order(&harness).len(), 4, "Delete is for the text");
        assert_eq!(name(&harness, bass), "Bass");
        press_key(&mut harness, Key::Enter, Modifiers::NONE);
        frames(&mut harness, 2);
        assert!(!is_open(&harness));
        assert_eq!(name(&harness, bass), "Deep sub");
        assert_eq!(controller(&harness).history_depth(), steps + 1);
        assert_eq!(controller(&harness).undo_label(), Some("Rename track"));
        assert_eq!(buttons(&harness).len(), before.len(), "{view:?} {zoom}");
        assert_eq!(harness.state().settings.saved().detail_tab, detail);
        assert!(
            !harness.ctx.egui_wants_keyboard_input(),
            "the keys are free"
        );

        // A group track has a name too.
        let at = name_at(&harness, bus);
        double_click(&mut harness, at);
        type_text(&mut harness, "Low");
        press_key(&mut harness, Key::Tab, Modifiers::NONE);
        frames(&mut harness, 2);
        assert_eq!(name(&harness, bus), "Low", "{view:?}: Tab keeps the name");
        assert_eq!(harness.state().view, view);

        // The name of the instrument keeps its click.
        let at = instrument_at(&harness, keys);
        double_click(&mut harness, at);
        assert!(!is_open(&harness), "{view:?}");
        assert_eq!(harness.state().selection.track(), Some(keys));
    }
}

/// B-6: Esc, the same name and an empty name change nothing and make no undo step.
#[test]
fn a_rename_without_a_new_name_makes_no_undo_step() {
    for view in VIEWS {
        let (mut harness, [_, bass, ..]) = bus_window(view);
        let steps = controller(&harness).history_depth();
        for (text, key) in [
            (Some("Other"), Key::Escape),
            (None, Key::Enter),
            (Some("Bass"), Key::Enter),
            (Some("  "), Key::Enter),
        ] {
            let at = name_at(&harness, bass);
            double_click(&mut harness, at);
            assert!(is_open(&harness), "{view:?}");
            if let Some(text) = text {
                type_text(&mut harness, text);
            }
            press_key(&mut harness, key, Modifiers::NONE);
            frames(&mut harness, 2);
            assert!(!is_open(&harness));
            assert_eq!(name(&harness, bass), "Bass");
            assert_eq!(controller(&harness).history_depth(), steps, "{view:?}");
        }
    }
}

/// B-6: a click on another control keeps the name, and the control gets the click.
/// The field also keeps the name when its view goes away.
#[test]
fn a_click_outside_keeps_the_name() {
    for view in VIEWS {
        let (mut harness, [_, bass, ..]) = bus_window(view);
        let at = name_at(&harness, bass);
        let area = view_rect(&harness);
        double_click(&mut harness, at);
        type_text(&mut harness, "Sub");
        // The mute button of the same header.
        let mutes = rects_of(&harness, "M");
        let near = mutes.iter().filter(|r| area.contains_rect(**r));
        let mute = near
            .min_by(|a, b| {
                let far = |r: &Rect| (r.center() - at).length();
                far(a).total_cmp(&far(b))
            })
            .expect("the mute button")
            .center();
        click_at(&mut harness, mute, Modifiers::NONE);
        frames(&mut harness, 2);
        assert_eq!(name(&harness, bass), "Sub", "{view:?}");
        let track = controller(&harness).project().track(bass).unwrap();
        assert!(track.channel.mute, "{view:?}: the button got the click");

        let at = name_at(&harness, bass);
        double_click(&mut harness, at);
        type_text(&mut harness, "Lower");
        let other = VIEWS.into_iter().find(|v| *v != view).unwrap();
        harness.state_mut().view = other;
        frames(&mut harness, 3);
        assert!(!is_open(&harness));
        assert_eq!(name(&harness, bass), "Lower", "{view:?}");
    }
}

/// B-6: the band over the strips of a group renames the group.
#[test]
fn a_double_click_on_the_band_renames_the_group() {
    let (mut harness, [bus, ..]) = bus_window(View::Mixer);
    let area = view_rect(&harness);
    let texts = texts_in(&harness, area);
    let band = texts.iter().find(|(text, _)| text == "Bus").unwrap().1;
    double_click(&mut harness, band.center());
    type_text(&mut harness, "Low end");
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(name(&harness, bus), "Low end");
}

/// B-6: a return track has no name that a person can change: the double-click on
/// its name shows its devices, as before.
#[test]
fn a_double_click_on_a_return_track_shows_its_devices() {
    let (mut harness, _, [reverb, _]) = super::mixer::small_mixer();
    let at = super::mixer::name_rect(&harness, ChannelTarget::Return(reverb)).center();
    harness.state_mut().show_detail(DetailTab::Clip);
    double_click(&mut harness, at);
    assert!(!is_open(&harness));
    let tab = harness.state().settings.saved().detail_tab;
    assert_eq!(tab, DetailTab::Devices);
}

/// B-7: the status bar tells the step that Ctrl+Z and Ctrl+Shift+Z take, no
/// button moves, and an error stays in the bar.
#[test]
fn the_status_bar_tells_what_undo_and_redo_did() {
    let (mut harness, [_, bass, keys, _]) = bus_window(View::Arrangement);
    let live = controller_mut(&mut harness);
    live.rename_track(bass, "Sub").unwrap();
    live.set_track_color(keys, Some(3)).unwrap();
    harness.state_mut().add_notice(Notice {
        kind: NoticeKind::Error,
        text: "Broken file.".into(),
    });
    frames(&mut harness, 3);
    let window = Rect::from_min_size(Pos2::ZERO, SIZE);
    let bar = window.with_min_y(harness.state().layout_rects.1.bottom());
    let before = control_rects(&harness, bar);
    let in_bar = |h: &Window, text: &str| texts_in(h, bar).iter().any(|(t, _)| t.starts_with(text));
    assert!(in_bar(&harness, "Error: Broken file.") || in_bar(&harness, "Broken file."));

    step(&mut harness, UNDO);
    assert!(in_bar(
        &harness,
        "Undo: Track color. Ctrl+Shift+Z does it again."
    ));
    assert!(
        texts_in(&harness, bar)
            .iter()
            .any(|(t, _)| t.contains("Broken file."))
    );
    assert_same_rects(&harness, bar, &before, "undo");
    step(&mut harness, UNDO);
    assert!(in_bar(&harness, "Undo: Rename track."));
    step(&mut harness, REDO);
    assert!(in_bar(
        &harness,
        "Redo: Rename track. Ctrl+Z takes it back."
    ));
    assert_same_rects(&harness, bar, &before, "redo");

    // A new error takes the place of the text.
    harness.state_mut().add_notice(Notice {
        kind: NoticeKind::Error,
        text: "No room.".into(),
    });
    frames(&mut harness, 2);
    assert!(!in_bar(&harness, "Redo:"));
    assert!(
        texts_in(&harness, bar)
            .iter()
            .any(|(t, _)| t.contains("No room."))
    );
}

/// B-7: the first sentence of the text has its full width also in a narrow window
/// with large texts, inside the bar and left of its buttons.
#[test]
fn the_text_of_undo_has_room_in_a_narrow_window() {
    for zoom in [1.0, 1.25, 1.5] {
        let (mut harness, [_, bass, ..]) = bus_window(View::Session);
        harness.state_mut().update_settings(|s| s.zoom = zoom);
        frames(&mut harness, 4);
        let button = rects_of(&harness, "Commands")[0];
        let live = controller_mut(&mut harness);
        live.rename_track(bass, "Sub").unwrap();
        step(&mut harness, UNDO);
        let window = Rect::from_min_size(Pos2::ZERO, SIZE);
        let texts = texts_in(&harness, window);
        let note = texts
            .iter()
            .find(|(t, _)| t.starts_with("Undo: Rename track."));
        let note = note.expect("the text").1;
        assert!(note.width() > 110.0, "{zoom}: {note:?}");
        assert!(note.right() < button.left(), "{zoom}: {note:?} {button:?}");
        assert_eq!(rects_of(&harness, "Commands")[0], button);
    }
}

/// B-7: more than one step in the window "History", and the end of a try, which
/// has no redo.
#[test]
fn the_text_of_undo_fits_the_step() {
    let mut c = offline_controller();
    for name in ["a", "b", "c"] {
        c.add_scene(name);
    }
    let mut text = |action| actions::step_history(&mut c, &action).unwrap();
    let steps = text(HistoryAction::Step(-2)).unwrap();
    assert_eq!(steps, "Undo: 2 steps. Ctrl+Shift+Z does them again.");
    let steps = text(HistoryAction::Step(1)).unwrap();
    assert_eq!(steps, "Redo: Add scene. Ctrl+Z takes it back.");
    assert_eq!(text(HistoryAction::Step(0)), None);
    let request = crate::controller::TryRequest {
        sound: TrySound::Default,
        place: Place::NewTrack,
        view: TryView::Window,
        name: "Synth".into(),
        chord: false,
    };
    c.try_sound(request).unwrap();
    let text = actions::step_history(&mut c, &HistoryAction::Undo).unwrap();
    let text = text.unwrap();
    assert!(
        text.starts_with("Undo: ") && !text.contains("Ctrl"),
        "{text}"
    );
}

/// B-7: a step that adds or removes a track selects a track: the one that came
/// back, or the one above the track that went away.
#[test]
fn undo_and_redo_select_the_track_of_the_step() {
    let (mut harness, [_, bass, keys, voice]) = bus_window(View::Arrangement);
    let selected = |h: &Window| h.state().selection.track();
    let at = name_at(&harness, bass);
    right_click(&mut harness, at);
    click_label(&mut harness, "Duplicate track");
    frames(&mut harness, 3);
    let copy = selected(&harness).unwrap();
    assert_eq!(name(&harness, copy), "Bass 2");
    step(&mut harness, UNDO);
    assert_eq!(selected(&harness), Some(bass));
    step(&mut harness, REDO);
    assert_eq!(selected(&harness), Some(copy));
    step(&mut harness, UNDO);

    // The track comes back while another track is selected.
    controller_mut(&mut harness).remove_track(keys).unwrap();
    let at = name_at(&harness, voice);
    click_at(&mut harness, at, Modifiers::NONE);
    step(&mut harness, UNDO);
    assert_eq!(selected(&harness), Some(keys));
    step(&mut harness, REDO);
    assert_eq!(selected(&harness), Some(bass));

    // Another step leaves the selection.
    controller_mut(&mut harness)
        .rename_track(voice, "Vox")
        .unwrap();
    step(&mut harness, UNDO);
    assert_eq!(selected(&harness), Some(bass));
}

/// B-7: undo of the removal of a track out of the view scrolls to it.
#[test]
fn undo_scrolls_to_the_track_that_comes_back() {
    let (mut harness, _) = bus_window(View::Arrangement);
    let live = controller_mut(&mut harness);
    let mut last = TrackId(0);
    for _ in 0..30 {
        last = live.add_track(NewTrack::Audio, None).unwrap();
    }
    frames(&mut harness, 3);
    controller_mut(&mut harness).remove_track(last).unwrap();
    let first = order(&harness)[0];
    harness.state_mut().arrangement.reveal_track(first);
    frames(&mut harness, 3);
    step(&mut harness, UNDO);
    let row = harness.state().arrangement.row_rect(last).unwrap();
    assert!(view_rect(&harness).contains(row.center()), "{row:?}");
    assert_eq!(harness.state().selection.track(), Some(last));
}

/// B-10: "Mixer row" is in the settings file, and a new window shows it.
#[test]
fn the_mixer_row_stays_after_a_restart() {
    let dir = sounder_test_dir::TestDir::new("mixer-row");
    let file = dir.join("settings.ron");
    let (mut harness, _) = bus_window(View::Session);
    let saved = harness.state().settings.saved().clone();
    harness.state_mut().settings = SettingsUi::new(saved, Some(file.clone()));
    let sliders = |h: &Window| {
        let nodes = h.query_all_by(|node| node.role() == egui::accesskit::Role::Slider);
        nodes
            .filter(|n| view_rect(h).contains(n.rect().center()))
            .count()
    };
    click_exact(&mut harness, "Mixer row");
    frames(&mut harness, 2);
    drop(harness);

    let saved = Settings::load(&file).unwrap();
    assert!(saved.session_mixer_row);
    let mut c = offline_controller();
    c.stop_autosave();
    for _ in 0..2 {
        c.add_track(NewTrack::Audio, None).unwrap();
    }
    let mut harness = open_window(c, saved, View::Session);
    assert!(harness.state().session.mixer_row);
    harness.state_mut().set_detail_hidden(true);
    frames(&mut harness, 4);
    let with = sliders(&harness);
    click_exact(&mut harness, "Mixer row");
    frames(&mut harness, 2);
    assert!(!harness.state().settings.saved().session_mixer_row);
    assert!(sliders(&harness) < with);
}
