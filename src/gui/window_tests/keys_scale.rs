//! Window tests of "Keys in scale" (phase 160): the switch and its reason, the notes of
//! the keys, the pads of a drum machine, the keys of the Session, and the settings file.

use sounder_core::midi::Scale;
use sounder_model::ProjectScale;

use super::add_instrument::bus_window;
use super::mixer::Window;
use super::*;
use crate::controller::{InstrumentChoice, NewTrack};
use crate::gui::shortcuts::system_keys;
use crate::settings::Settings;

const A_MINOR: ProjectScale = ProjectScale {
    root: 9,
    scale: Scale::Minor,
};

/// Make a window whose keys play the track "Bass" of a project in A minor.
fn minor_window(view: View) -> (Window, TrackId) {
    let (mut harness, [_, bass, ..]) = bus_window(view);
    controller_mut(&mut harness).set_project_scale(Some(A_MINOR));
    harness.input_mut().focused = true;
    harness.state_mut().selection.put_track(Some(bass));
    controller_mut(&mut harness).set_keys_track(bass).unwrap();
    frames(&mut harness, 2);
    (harness, bass)
}

fn key(harness: &mut Window, key: Key, pressed: bool) {
    harness.event(Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    harness.step();
}

/// Give the notes that sound while `k` is down.
fn note_of(harness: &mut Window, k: Key) -> Vec<u8> {
    key(harness, k, true);
    let held = harness.state().keyboard.held_notes();
    key(harness, k, false);
    assert!(harness.state().keyboard.held_notes().is_empty());
    held
}

fn toggle(harness: &mut Window) {
    press_key(harness, Key::K, Modifiers::COMMAND | Modifiers::ALT);
    frames(harness, 2);
}

fn in_scale(harness: &Window) -> bool {
    harness.state().settings.saved().keys_in_scale
}

/// Open the menu of the keys in the status bar.
fn open_menu(harness: &mut Window) {
    let label = labels_with(harness, "Keys: ").remove(0);
    let at = rects_of(harness, &label)[0].center();
    right_click(harness, at);
    frames(harness, 2);
}

/// B-4: off at the start. The shortcut turns the switch on, and the status bar tells the scale.
#[test]
fn the_keys_play_the_scale_of_the_project() {
    let (mut harness, bass) = minor_window(View::Arrangement);
    assert!(!in_scale(&harness), "D4: off at the first start");
    let piano = format!("Keys: C3 · vel 100 → {bass} Bass");
    let minor = format!("Keys: A minor · C3 · vel 100 → {bass} Bass");
    assert!(shows_text(&harness, &piano));
    assert_eq!(note_of(&mut harness, Key::S), [50]);
    toggle(&mut harness);
    assert!(in_scale(&harness) && shows_text(&harness, &minor));
    assert_eq!(note_of(&mut harness, Key::S), [59]);
    assert_eq!(note_of(&mut harness, Key::W), [71]);
    // The keys follow the project scale at once.
    let c_major = ProjectScale {
        root: 0,
        scale: Scale::Major,
    };
    controller_mut(&mut harness).set_project_scale(Some(c_major));
    frames(&mut harness, 2);
    assert_eq!(note_of(&mut harness, Key::S), [50]);
    assert!(shows_text(&harness, "Keys: C major · C3"));
    toggle(&mut harness);
    assert!(!in_scale(&harness) && shows_text(&harness, &piano));
}

/// B-4: a key that is down keeps its note through the switch, the scale and the
/// octave, and its release ends this note.
#[test]
fn a_held_key_ends_its_own_note() {
    let (mut harness, _) = minor_window(View::Arrangement);
    key(&mut harness, Key::S, true);
    toggle(&mut harness);
    key(&mut harness, Key::X, true);
    controller_mut(&mut harness).set_project_scale(None);
    frames(&mut harness, 2);
    assert_eq!(harness.state().keyboard.held_notes(), [50]);
    key(&mut harness, Key::S, false);
    assert!(harness.state().keyboard.held_notes().is_empty());
}

/// B-4: the menu of the keys has the switch. Without a project scale it is grey, and the
/// shortcut tells the reason.
#[test]
fn the_switch_needs_a_project_scale() {
    let (mut harness, _) = minor_window(View::Session);
    open_menu(&mut harness);
    click_label(&mut harness, "Keys in scale");
    frames(&mut harness, 2);
    assert!(in_scale(&harness));

    controller_mut(&mut harness).set_project_scale(None);
    frames(&mut harness, 2);
    assert!(shows_text(&harness, "Keys: C3 · vel 100"));
    open_menu(&mut harness);
    let at = {
        let label = system_keys("Keys in scale Ctrl+Alt+K");
        let node = harness.get_by_label(&label);
        assert!(node.accesskit_node().is_disabled());
        node.rect().center()
    };
    hover(&mut harness, at);
    wait_for(&mut harness, "the reason", |h| {
        shows_text(h, "The project has no scale")
    });
    click_at(&mut harness, at, Modifiers::NONE);
    press_key(&mut harness, Key::Escape, Modifiers::NONE);
    toggle(&mut harness);
    assert!(in_scale(&harness), "the grey switch keeps its state");
    assert!(shows_text(&harness, "The project has no scale"));
    let chromatic = ProjectScale {
        root: 0,
        scale: Scale::Chromatic,
    };
    let live = controller_mut(&mut harness);
    live.set_project_scale(Some(chromatic));
    assert!(live.keys_scale().is_err(), "all notes: the keys of a piano");
}

/// B-4: the command list and the MIDI window have the switch too.
#[test]
fn the_command_list_and_the_midi_window_have_the_switch() {
    let (mut harness, _) = minor_window(View::Arrangement);
    press_key(&mut harness, Key::P, Modifiers::COMMAND | Modifiers::SHIFT);
    frames(&mut harness, 2);
    type_text(&mut harness, "keys in scale");
    press_key(&mut harness, Key::Enter, Modifiers::NONE);
    frames(&mut harness, 2);
    assert!(in_scale(&harness));
    harness.state_mut().windows.midi = true;
    frames(&mut harness, 3);
    assert!(shows_text(&harness, "Note of the A key: A3"));
    click_label(&mut harness, "Keys in scale");
    frames(&mut harness, 2);
    assert!(!in_scale(&harness));
    assert!(shows_text(&harness, "Note of the A key: C3"));
}

/// B-4: the keys of a drum machine play its pads as before, also if it is only armed.
#[test]
fn the_pads_of_a_drum_machine_stay_on_their_keys() {
    let (mut harness, bass) = minor_window(View::Arrangement);
    toggle(&mut harness);
    let drums = Some(InstrumentChoice::Builtin(InstrumentKind::Drums));
    let live = controller_mut(&mut harness);
    let drums = live.add_track(NewTrack::Midi(drums), None).unwrap();
    frames(&mut harness, 3);
    assert_eq!(controller(&harness).keys_track(), Some(drums));
    assert!(shows_text(&harness, "Keys: C3 · vel 100"));
    assert_eq!(note_of(&mut harness, Key::S), [50]);
    controller_mut(&mut harness).set_keys_track(bass).unwrap();
    assert_eq!(note_of(&mut harness, Key::S), [59]);
    let live = controller_mut(&mut harness);
    live.set_armed(drums, true).unwrap();
    frames(&mut harness, 1);
    assert_eq!(note_of(&mut harness, Key::S), [50]);
}

/// B-4: R is a note of the upper row. Without the scale it records into the
/// clip of the cell (the click made one).
#[test]
fn r_is_a_note_in_the_scale_and_the_record_key_without_it() {
    let (mut harness, bass) = minor_window(View::Session);
    controller_mut(&mut harness).add_scene("1");
    frames(&mut harness, 3);
    let cell = harness.state().session.slot_rect((bass, 0)).unwrap();
    click_at(&mut harness, cell.center(), Modifiers::NONE);
    toggle(&mut harness);
    assert_eq!(note_of(&mut harness, Key::R), [74]);
    assert_eq!(controller(&harness).clip_overdub(), None);
    toggle(&mut harness);
    press_key(&mut harness, Key::R, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).clip_overdub(), Some((bass, 0)));
}

/// B-4: the letters of a try play the scale too.
#[test]
fn a_try_plays_the_scale() {
    let (mut harness, _) = minor_window(View::Arrangement);
    toggle(&mut harness);
    press_key(&mut harness, Key::I, Modifiers::COMMAND | Modifiers::ALT);
    frames(&mut harness, 2);
    type_text(&mut harness, "supernova");
    press_key(&mut harness, Key::ArrowDown, Modifiers::NONE);
    press_key(&mut harness, Key::ArrowUp, Modifiers::NONE);
    press_key(&mut harness, Key::Space, Modifiers::NONE);
    frames(&mut harness, 6);
    assert!(shows_text(&harness, "A to L: play notes"));
    assert_eq!(note_of(&mut harness, Key::S), [59]);
    assert_eq!(note_of(&mut harness, Key::Q), [69]);
}

/// The strip of the device panel shows the notes of all keys in the same room, and
/// nothing goes over another text in each theme and with a larger interface.
#[test]
fn the_controls_stay_in_their_places() {
    for (theme, zoom) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.25),
        (Theme::HighContrast, 1.0),
    ] {
        let (mut harness, _) = minor_window(View::Arrangement);
        settings::apply_theme(&harness.ctx, theme);
        harness.ctx.set_zoom_factor(zoom);
        harness.state_mut().show_detail(DetailTab::Devices);
        frames(&mut harness, 5);
        let places = |h: &Window| -> Vec<Rect> {
            let nodes = h.query_all_by(|n| n.role() == egui::accesskit::Role::Button);
            let bar = rects_of(h, &labels_with(h, "Keys: ")[0])[0];
            let rects = nodes.map(|n| n.rect());
            rects
                .filter(|r| !bar.y_range().contains(r.center().y))
                .collect()
        };
        let before = places(&harness);
        let label = |h: &Window, name: &str| {
            let area = h.ctx.content_rect();
            let mut texts = texts_in(h, area).into_iter();
            texts.any(|(text, _)| text == name)
        };
        assert!(label(&harness, "C4") && !label(&harness, "C6"));
        toggle(&mut harness);
        assert_eq!(places(&harness), before);
        assert!(label(&harness, "C6"), "the strip has the upper row");
        let texts = texts_in(&harness, harness.ctx.content_rect());
        assert_eq!(overlaps(&texts), [], "{theme:?} {zoom}");
    }
}

/// B-4: the switch is in the settings file, and a new window has it.
#[test]
fn the_switch_stays_after_a_restart() {
    let dir = sounder_test_dir::TestDir::new("keys");
    let file = dir.join("settings.ron");
    let (mut harness, _) = minor_window(View::Arrangement);
    let saved = harness.state().settings.saved().clone();
    harness.state_mut().settings = SettingsUi::new(saved, Some(file.clone()));
    toggle(&mut harness);
    drop(harness);
    let saved = Settings::load(&file).unwrap();
    let mut c = offline_controller();
    c.stop_autosave();
    let synth = InstrumentChoice::Builtin(InstrumentKind::Synth2);
    c.add_track(NewTrack::Midi(Some(synth)), None).unwrap();
    c.set_project_scale(Some(A_MINOR));
    let mut harness = open_window(c, saved, View::Arrangement);
    frames(&mut harness, 3);
    assert!(shows_text(&harness, "Keys: A minor · C3"));
}
