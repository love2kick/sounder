use sounder_model::MidiSource;

use super::*;
use crate::controller::offline_controller;

fn program(button: ProgramButton) -> LearnTarget {
    LearnTarget::Program(button)
}

/// Map the key `key` to `button`, press it and run it without a window.
fn press(c: &mut Controller, button: ProgramButton) {
    if c.mapped_key(program(button)).is_none() {
        c.start_key_learn(program(button));
        c.press_key("F9");
    }
    c.press_key("F9");
    c.run_program_presses();
}

#[test]
fn each_button_does_its_work_without_a_window() {
    let mut c = offline_controller();
    press(&mut c, ProgramButton::Loop);
    assert!(c.settings().loop_enabled);
    press(&mut c, ProgramButton::Loop);
    assert!(!c.settings().loop_enabled);
    let on = c.settings().metronome;
    press(&mut c, ProgramButton::Metronome);
    assert_eq!(c.settings().metronome, !on);
    c.locate_bar(5);
    press(&mut c, ProgramButton::ToStart);
    assert_eq!(c.settings().position, 0.0);
    c.add_scene("");
    let depth = c.history_depth();
    press(&mut c, ProgramButton::Undo);
    assert_eq!(c.history_depth(), depth - 1);
    c.locate_bar(5);
    c.set_playing_for_tests(true);
    press(&mut c, ProgramButton::Play);
    assert_eq!(c.settings().position, 4.0 * 3_840.0, "it plays already");
}

#[test]
fn the_settings_keep_the_program_mappings_and_the_project_the_others() {
    let mut c = offline_controller();
    c.learn.map = vec![
        (MidiSource::Machine(2), program(ProgramButton::Play)),
        (MidiSource::Control(0, 20), LearnTarget::SceneDown),
    ];
    c.start_key_learn(program(ProgramButton::Record));
    c.press_key("F9");
    c.start_key_learn(LearnTarget::SceneUp);
    c.press_key("Q");
    let map = c.midi_map();
    assert_eq!(map, [MidiMapping::control(0, 20, LearnTarget::SceneDown)]);
    assert_eq!(c.key_map().len(), 1);
    let (midi, keys): (Vec<_>, Vec<_>) = (c.program_midi().collect(), c.program_keys().collect());
    assert_eq!(midi[0].source, MidiSource::Machine(2));
    assert_eq!(keys[0].key, "F9");

    // A new project keeps them, and the next start gets them from the settings.
    c.new_project();
    assert_eq!(c.learned().len(), 1);
    assert_eq!(c.key_mappings().len(), 1);
    let mut next = offline_controller();
    // Only program buttons come from the settings.
    let both = [midi[0], map[0]];
    next.set_program_mappings(&both, &keys);
    assert_eq!(next.program_midi().collect::<Vec<_>>(), midi);
    assert_eq!(next.learned().len(), 1);
    assert_eq!(next.mapped_key(program(ProgramButton::Record)), Some("F9"));
}

#[test]
fn an_agent_removes_no_key_of_a_program_button() {
    let mut c = offline_controller();
    c.start_key_learn(program(ProgramButton::Play));
    c.press_key("Q");
    let before = c.begin_agent_edit();
    assert_eq!(c.unmap_key("Q"), 0);
    c.end_agent_edit(&before);
    assert_eq!(c.key_mappings().len(), 1);
    assert_eq!(c.unmap_key("Q"), 1);
}
