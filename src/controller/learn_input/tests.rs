use sounder_engine::MidiMessage;
use sounder_model::{LearnTarget, MidiMapping, MidiSource, ProgramButton};

use super::*;
use crate::controller::offline_controller;

const PORT: u8 = 1;

/// A message at `ms` milliseconds.
fn event(ms: u64, source: MidiSource, value: u8) -> ControlEvent {
    ControlEvent {
        time: ms * 1_000_000,
        port: PORT,
        source,
        value,
    }
}

fn connected(source: MidiSource, target: LearnTarget) -> Controller {
    let mut c = offline_controller();
    for _ in 0..8 {
        c.add_scene("");
    }
    c.learn.map = vec![(source, target)];
    c
}

/// Give the number of scenes that the messages of `events` moved the selection down.
fn steps(source: MidiSource, events: &[(u64, u8)]) -> usize {
    let mut c = connected(source, LearnTarget::SceneDown);
    let events = events.iter().map(|&(ms, value)| event(ms, source, value));
    c.apply_controls(events.collect());
    c.selected_scene()
}

#[test]
fn a_press_acts_one_time_for_each_kind_of_button() {
    // A controller with 127 and 0, also from two ports of one device.
    let control = MidiSource::Control(0, 20);
    assert_eq!(steps(control, &[(0, 127), (90, 0), (200, 127)]), 2);
    assert_eq!(steps(control, &[(0, 127), (0, 127), (90, 0), (90, 0)]), 1);
    // A note, also a soft one.
    let note = MidiSource::Note(9, 36);
    assert_eq!(steps(note, &[(0, 12), (90, 0), (200, 100), (290, 0)]), 2);
    assert_eq!(steps(note, &[(0, 90), (0, 90), (90, 0), (90, 0)]), 1);
    // A transport message has no release. The same message at the same time is one press.
    for source in [MidiSource::Machine(2), MidiSource::Start] {
        assert_eq!(steps(source, &[(0, 127), (1, 127), (300, 127)]), 2);
    }
}

#[test]
fn a_button_that_sends_only_127_acts_at_each_press() {
    let control = MidiSource::Control(0, 20);
    assert_eq!(steps(control, &[(0, 127), (200, 127), (400, 127)]), 3);
    let released = [(0, 127), (90, 0), (200, 127), (290, 0)];
    assert_eq!(steps(control, &released), 2);
    // Two ports of one device send each press two times.
    let doubled = [(0, 127), (1, 127), (200, 127), (201, 127)];
    assert_eq!(steps(control, &doubled), 2);
    // Only the maximum counts again, and a note has a release.
    assert_eq!(steps(control, &[(0, 100), (200, 100)]), 1);
    assert_eq!(steps(MidiSource::Note(0, 60), &[(0, 127), (200, 127)]), 1);
}

#[test]
fn a_knob_in_the_upper_half_acts_one_time() {
    let control = MidiSource::Control(0, 20);
    let moved = [(0, 60), (100, 70), (200, 90), (300, 127)];
    assert_eq!(steps(control, &moved), 1);
    // The end of a knob, or the coarse part of a 14-bit pair, repeats 127.
    let end = [(0, 60), (100, 127), (200, 127), (300, 127)];
    assert_eq!(steps(control, &end), 1);
    // The next way up is a new press.
    let again = [(0, 60), (100, 127), (200, 20), (300, 127), (400, 127)];
    assert_eq!(steps(control, &again), 2);
}

#[test]
fn a_repeated_127_runs_a_program_button() {
    let source = MidiSource::Control(0, 20);
    let play = LearnTarget::Program(ProgramButton::Play);
    let mut c = connected(source, play);
    c.set_surface_waker(std::sync::Arc::new(|| {}));
    c.apply_controls((0..3).map(|i| event(i * 200, source, 127)).collect());
    assert_eq!(c.take_program_presses(), [ProgramButton::Play; 3]);
    // The press that connects a button does not run it, the next one does.
    c.start_learn(LearnTarget::Program(ProgramButton::Stop));
    c.apply_controls(vec![event(800, source, 127)]);
    assert!(c.take_program_presses().is_empty());
    c.apply_controls(vec![event(1000, source, 127)]);
    assert_eq!(c.take_program_presses(), [ProgramButton::Stop]);
}

#[test]
fn a_note_connects_only_to_a_button() {
    let note = MidiSource::Note(0, 60);
    let mut c = offline_controller();
    let volume = LearnTarget::Volume(sounder_model::ChannelTarget::Master);
    c.start_learn(volume);
    c.apply_controls(vec![event(0, note, 90)]);
    assert_eq!(c.learn_waiting(), Some(volume), "a knob needs a controller");
    c.start_learn(LearnTarget::SceneUp);
    c.apply_controls(vec![event(0, note, 0)]);
    assert!(c.learn_waiting().is_some(), "the end of a note is no press");
    c.apply_controls(vec![event(0, note, 90)]);
    assert_eq!(c.learned(), [(note, LearnTarget::SceneUp)]);
}

#[test]
fn the_press_that_connects_a_program_button_does_not_run_it() {
    let mut c = offline_controller();
    c.add_scene("");
    let depth = c.history_depth();
    let source = MidiSource::Control(0, 20);
    c.start_learn(LearnTarget::Program(ProgramButton::Undo));
    c.apply_controls(vec![event(0, source, 127), event(90, source, 0)]);
    c.run_program_presses();
    assert_eq!(c.history_depth(), depth);
    c.apply_controls(vec![event(200, source, 127), event(290, source, 0)]);
    c.run_program_presses();
    assert_eq!(c.history_depth(), depth - 1);
}

#[test]
fn the_project_goes_before_the_program_for_the_same_source() {
    let source = MidiSource::Note(0, 60);
    let play = LearnTarget::Program(ProgramButton::Play);
    let mut c = connected(source, play);
    c.start_learn(LearnTarget::SceneDown);
    c.apply_controls(vec![event(0, source, 90), event(90, source, 0)]);
    assert_eq!(c.learned().len(), 2, "the program button keeps its source");
    assert_eq!(
        c.program_button_waits(ProgramButton::Play),
        Some(LearnTarget::SceneDown)
    );
    c.apply_controls(vec![event(200, source, 90)]);
    assert!(c.take_program_presses().is_empty());
    assert_eq!(c.selected_scene(), 2);
    // Another project has no such connection: the button plays again.
    c.new_project();
    c.apply_controls(vec![event(400, source, 90)]);
    assert_eq!(c.take_program_presses(), [ProgramButton::Play]);
    // A new program button takes the source of the project away.
    c.set_midi_map(&[MidiMapping {
        source,
        target: LearnTarget::SceneUp,
    }]);
    c.start_learn(LearnTarget::Program(ProgramButton::Stop));
    c.apply_controls(vec![event(600, source, 0), event(700, source, 90)]);
    let stop = LearnTarget::Program(ProgramButton::Stop);
    assert_eq!(c.learned(), [(source, stop)]);
}

#[test]
fn a_start_message_is_a_button_or_the_clock_but_not_both() {
    let mut c = connected(
        MidiSource::Start,
        LearnTarget::Program(ProgramButton::PlayStop),
    );
    // The window is there: it takes the presses.
    c.set_surface_waker(std::sync::Arc::new(|| {}));
    c.use_clock_button(0, PORT, MidiMessage::Start);
    assert_eq!(c.take_program_presses(), [ProgramButton::PlayStop]);
    c.use_clock_button(9, PORT, MidiMessage::Clock);
    assert!(c.take_program_presses().is_empty());
    // No port is open, so no port is the clock.
    c.set_clock_follow(Some("Keys".into()));
    assert!(!c.clock_ports()(PORT));
}
