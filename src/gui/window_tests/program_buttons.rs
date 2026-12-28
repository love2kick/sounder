//! MIDI learn and computer keys of the program buttons: play, stop, record and others.

use sounder_model::{LearnTarget, MidiSource, ProgramButton};

use super::*;

type Window = Harness<'static, SounderApp>;

/// A button of a device that sends 127 and 0.
const PAD: MidiSource = MidiSource::Control(0, 20);

/// The buttons of the window with their label and their first program button.
const BUTTONS: [(&str, ProgramButton); 8] = [
    ("⏮", ProgramButton::ToStart),
    ("▶ Play", ProgramButton::Play),
    ("■ Stop", ProgramButton::Stop),
    ("Tap", ProgramButton::TapTempo),
    ("Metronome", ProgramButton::Metronome),
    ("Loop", ProgramButton::Loop),
    ("●", ProgramButton::Record),
    ("History", ProgramButton::Undo),
];

fn right_click(harness: &mut Window, label: &str) {
    // The arm buttons of the tracks have the label "●" too: the transport bar is the top one.
    let rects = rects_of(harness, label);
    let top = rects.into_iter().min_by(|a, b| a.top().total_cmp(&b.top()));
    let at = top.unwrap_or_else(|| panic!("no {label}")).center();
    let events = ui_driver::click_events(at, PointerButton::Secondary, Modifiers::NONE, 1);
    play(harness, events);
    frames(harness, 2);
}

/// Press and release a button of the MIDI device.
fn press(harness: &mut Window, source: MidiSource) {
    for value in [127, 0] {
        controller_mut(harness).receive_for_tests(source, value);
        frames(harness, 2);
    }
}

/// Connect `source` to `button`, without the menu.
fn connect(harness: &mut Window, source: MidiSource, button: ProgramButton) {
    controller_mut(harness).start_learn(LearnTarget::Program(button));
    press(harness, source);
    assert_eq!(controller(harness).learn_waiting(), None);
}

#[test]
fn each_button_has_midi_learn_and_a_key_in_its_menu() {
    let mut harness = window();
    frames(&mut harness, 2);
    for (label, button) in BUTTONS {
        let target = LearnTarget::Program(button);
        right_click(&mut harness, label);
        click_exact(&mut harness, "MIDI learn");
        assert_eq!(
            controller(&harness).learn_waiting(),
            Some(target),
            "{label}"
        );
        assert!(shows_text(&harness, "MIDI learn: press a button"));
        press(&mut harness, PAD);
        assert_eq!(controller(&harness).midi_source(target), Some(PAD));

        right_click(&mut harness, label);
        click_exact(&mut harness, "Map computer key");
        press_key(&mut harness, Key::F9, Modifiers::NONE);
        frames(&mut harness, 1);
        assert_eq!(
            controller(&harness).mapped_key(target),
            Some("F9"),
            "{label}"
        );
        right_click(&mut harness, label);
        click_exact(&mut harness, "Remove key mapping (F9)");
        right_click(&mut harness, label);
        click_exact(&mut harness, "Remove the MIDI connection");
        assert!(controller(&harness).learned().is_empty(), "{label}");
        assert!(controller(&harness).key_mappings().is_empty(), "{label}");
    }
}

#[test]
fn a_press_acts_one_time() {
    let mut harness = window();
    // Without an engine, a play waits: the state stays as the presses set it.
    controller_mut(&mut harness).wait_for_output();
    connect(&mut harness, PAD, ProgramButton::PlayStop);
    assert!(
        !controller(&harness).wants_play(),
        "the learn press runs nothing"
    );
    for plays in [true, false, true, false] {
        press(&mut harness, PAD);
        assert_eq!(controller(&harness).wants_play(), plays);
    }
    // The same with the computer key and with a note.
    controller_mut(&mut harness).start_key_learn(LearnTarget::Program(ProgramButton::Metronome));
    press_key(&mut harness, Key::F9, Modifiers::NONE);
    let metronome = |h: &Window| controller(h).settings().metronome;
    let before = metronome(&harness);
    press_key(&mut harness, Key::F9, Modifiers::NONE);
    assert_eq!(metronome(&harness), !before);
    connect(&mut harness, MidiSource::Note(0, 36), ProgramButton::Loop);
    let on = controller(&harness).settings().loop_enabled;
    press(&mut harness, MidiSource::Note(0, 36));
    assert_eq!(controller(&harness).settings().loop_enabled, !on);
}

/// The window runs the press as a click on the button: "Play" starts at the start marker, and
/// "Play" and "Stop" act only in their direction.
#[test]
fn play_and_stop_do_what_their_buttons_do() {
    let (mut harness, [a, _]) = midi_window();
    controller_mut(&mut harness).wait_for_output();
    harness
        .state_mut()
        .update_settings(|s| s.space_starts_at = crate::settings::SpaceStart::Marker);
    let (start, stop) = (MidiSource::Machine(2), MidiSource::Machine(1));
    connect(&mut harness, start, ProgramButton::Play);
    connect(&mut harness, stop, ProgramButton::Stop);
    let point = row_point(&harness, a, 2.0 * BAR);
    click_at(&mut harness, point, Modifiers::NONE);
    std::thread::sleep(Duration::from_millis(60));
    controller_mut(&mut harness).receive_for_tests(start, 127);
    frames(&mut harness, 2);
    assert!(controller(&harness).wants_play());
    assert_eq!(controller(&harness).settings().position, 2.0 * BAR);
    std::thread::sleep(Duration::from_millis(60));
    controller_mut(&mut harness).receive_for_tests(start, 127);
    frames(&mut harness, 2);
    assert!(
        controller(&harness).wants_play(),
        "a second Play stops nothing"
    );
    controller_mut(&mut harness).receive_for_tests(stop, 127);
    frames(&mut harness, 2);
    assert!(!controller(&harness).wants_play());
}

#[test]
fn undo_and_the_track_buttons_work() {
    let (mut harness, [a, b]) = midi_window();
    let selected = |h: &Window| h.state().selected_channel();
    connect(&mut harness, PAD, ProgramButton::NextTrack);
    harness.state_mut().select_track(a);
    press(&mut harness, PAD);
    assert_eq!(selected(&harness), Some(ChannelTarget::Track(b)));
    press(&mut harness, PAD);
    assert_eq!(selected(&harness), Some(ChannelTarget::Track(b)), "the end");
    connect(&mut harness, PAD, ProgramButton::PreviousTrack);
    press(&mut harness, PAD);
    assert_eq!(selected(&harness), Some(ChannelTarget::Track(a)));

    controller_mut(&mut harness).add_scene("new");
    let depth = controller(&harness).history_depth();
    connect(&mut harness, PAD, ProgramButton::Undo);
    assert_eq!(controller(&harness).history_depth(), depth);
    press(&mut harness, PAD);
    assert_eq!(controller(&harness).history_depth(), depth - 1);
}

/// The window "Mappings" maps each button, and its cells keep their places.
#[test]
fn the_mappings_window_maps_all_buttons_and_the_settings_keep_them() {
    let mut harness = window();
    press_key(&mut harness, Key::M, Modifiers::COMMAND | Modifiers::SHIFT);
    frames(&mut harness, 3);
    let removes = rects_of(&harness, "✕");
    assert!(removes.len() >= 2 * ProgramButton::ALL.len());
    // The first row is "Play".
    click_exact(&mut harness, "MIDI learn");
    assert!(shows_text(&harness, "Press a button…"));
    assert_eq!(rects_of(&harness, "✕"), removes);
    press(&mut harness, MidiSource::Machine(3));
    assert!(shows_text(&harness, "MMC Deferred play"));
    click_exact(&mut harness, "Map key");
    press_key(&mut harness, Key::F9, Modifiers::NONE);
    frames(&mut harness, 2);
    assert_eq!(rects_of(&harness, "✕"), removes);
    let target = LearnTarget::Program(ProgramButton::Play);
    let saved = harness.state().settings.saved().clone();
    assert_eq!(saved.program_midi[0].source, MidiSource::Machine(3));
    assert_eq!(saved.program_keys[0].key, "F9");
    assert_eq!(saved.program_keys[0].target, target);
    controller_mut(&mut harness).new_project();
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).mapped_key(target), Some("F9"));
    let row = rects_of(&harness, "F9")[0];
    let in_row = |rect: &&Rect| rect.y_range().contains(row.center().y);
    let marks: Vec<Rect> = removes.iter().filter(in_row).copied().collect();
    assert_eq!(marks.len(), 2, "one for MIDI, one for the key");
    for at in marks {
        click_at(&mut harness, at.center(), Modifiers::NONE);
    }
    frames(&mut harness, 2);
    assert!(harness.state().settings.saved().program_midi.is_empty());
    assert!(harness.state().settings.saved().program_keys.is_empty());
}

/// The mappings of the program buttons are settings: an agent in the window cannot change them.
#[test]
fn an_agent_cannot_map_a_program_button_in_the_window() {
    let mut harness = window();
    press_key(&mut harness, Key::M, Modifiers::COMMAND | Modifiers::SHIFT);
    frames(&mut harness, 3);
    let click = |label: &str| serde_json::json!({"target": {"label": label}});
    agent_call(&mut harness, "ui_click", click("MIDI learn"));
    frames(&mut harness, 2);
    assert_eq!(controller(&harness).learn_waiting(), None);
    assert!(shows_text(&harness, "Agents cannot change the settings"));
}
