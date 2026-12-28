use std::sync::Arc;
use std::time::{Duration, Instant};

use sounder_io::midi::PortKind;
use sounder_model::{MidiInputRoute, Monitor};

use super::*;
use crate::controller::{InstrumentChoice, NewTrack, Notice, offline_controller};
use crate::midi_io::test_system::{TestMidi, test_port};
use crate::settings::SurfaceKind;

fn keys() -> MidiPort {
    test_port("24:0", "Keys", PortKind::Hardware)
}

fn through() -> MidiPort {
    test_port("14:0", "Midi Through", PortKind::System)
}

/// Give a controller with the ports of a test. It looks for new ports with `choices`.
fn watching(ports: &[MidiPort], ids: &[&str], choices: &MidiChoices) -> (Controller, TestMidi) {
    let midi = TestMidi::default();
    midi.set_inputs(ports);
    let mut c = offline_controller();
    c.stop_autosave();
    c.set_midi_system(Arc::new(midi.clone()));
    let ids: Vec<String> = ids.iter().map(|id| (*id).to_owned()).collect();
    c.use_midi_choices(&ids, choices);
    c.watch_midi_ports();
    wait(&mut c, |c| c.ports.lists.is_some());
    (c, midi)
}

/// Run ticks until `done`.
fn wait(c: &mut Controller, done: impl Fn(&Controller) -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        c.tick();
        if done(c) && !c.midi.is_opening() {
            return;
        }
        assert!(Instant::now() < end, "no change of the ports");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn open_ids(c: &Controller) -> Vec<String> {
    c.midi_input_ports().into_iter().map(|p| p.id).collect()
}

/// Change the ports and wait until the controller has the new list.
fn plug(c: &mut Controller, midi: &TestMidi, ports: &[MidiPort]) {
    midi.set_inputs(ports);
    let revision = c.midi_ports_revision();
    wait(c, |c| c.midi_ports_revision() > revision);
}

#[test]
fn a_keyboard_connects_goes_and_comes_back() {
    let (mut c, midi) = watching(&[through()], &[], &MidiChoices::default());
    assert!(open_ids(&c).is_empty(), "the system port stays closed");
    plug(&mut c, &midi, &[keys(), through()]);
    assert_eq!(open_ids(&c), ["24:0"]);
    assert_eq!(c.take_midi_news(), ["MIDI input connected: Keys 24:0."]);
    plug(&mut c, &midi, &[through()]);
    assert!(open_ids(&c).is_empty());
    assert_eq!(
        c.take_midi_news(),
        ["MIDI input not there any more: Keys 24:0."]
    );
    // The same number again: the old connection is dead, so a new one opens.
    plug(&mut c, &midi, &[keys(), through()]);
    assert!(midi.send("24:0", &[0x90, 60, 100]));
    assert_eq!(midi.calls(), ["24:0", "24:0"]);
}

#[test]
fn a_port_closed_by_hand_stays_closed() {
    let (mut c, midi) = watching(&[keys()], &[], &MidiChoices::default());
    assert_eq!(open_ids(&c), ["24:0"]);
    c.choose_midi_input(&keys(), false).unwrap();
    plug(&mut c, &midi, &[]);
    let other_number = test_port("28:0", "Keys", PortKind::Hardware);
    plug(&mut c, &midi, std::slice::from_ref(&other_number));
    assert!(open_ids(&c).is_empty());
    // The next start keeps it.
    let choices = c.midi_choices().1.clone();
    let (mut c, _midi) = watching(std::slice::from_ref(&other_number), &[], &choices);
    assert!(open_ids(&c).is_empty());
    c.choose_midi_input(&other_number, true).unwrap();
    wait(&mut c, |c| open_ids(c) == ["28:0"]);
    assert!(c.midi_choices().1.closed.is_empty());
}

#[test]
fn a_port_closed_by_a_command_rests_until_the_device_comes_back() {
    let (mut c, midi) = watching(&[keys()], &[], &MidiChoices::default());
    c.close_midi_input("24:0");
    assert!(
        c.midi_choices().1.closed.is_empty(),
        "no choice of the person"
    );
    plug(&mut c, &midi, &[keys(), through()]);
    assert!(open_ids(&c).is_empty());
    plug(&mut c, &midi, &[through()]);
    plug(&mut c, &midi, &[keys(), through()]);
    assert_eq!(open_ids(&c), ["24:0"]);
}

#[test]
fn without_the_switch_only_the_chosen_ports_open() {
    let choices = MidiChoices {
        connect_new: false,
        ..MidiChoices::default()
    };
    let (mut c, _midi) = watching(&[keys(), through()], &["14:0"], &choices);
    assert_eq!(open_ids(&c), ["14:0"], "the old choice of the settings");
    let on = MidiChoices {
        connect_new: true,
        ..c.midi_choices().1.clone()
    };
    c.change_midi_choices(&["14:0".into()], &on);
    wait(&mut c, |c| open_ids(c).len() == 2);
    // The default choices close the port that the person opened.
    c.change_midi_choices(&[], &MidiChoices::default());
    assert_eq!(open_ids(&c), ["24:0"]);
}

#[test]
fn nothing_opens_without_the_search() {
    let midi = TestMidi::default();
    midi.set_inputs(&[keys()]);
    let mut c = offline_controller();
    c.set_midi_system(Arc::new(midi.clone()));
    for _ in 0..20 {
        c.tick();
    }
    assert!(midi.calls().is_empty());
    c.choose_midi_input(&keys(), true).unwrap();
    assert_eq!(open_ids(&c), ["24:0"]);
    assert_eq!(c.midi_choices().0, ["24:0"]);
}

#[test]
fn a_port_that_hangs_stops_neither_the_window_nor_the_other_ports() {
    let midi = TestMidi::default();
    let pads = test_port("28:0", "Pads", PortKind::Hardware);
    midi.set_inputs(&[keys(), pads]);
    let hold = midi.hang("24:0");
    let mut c = offline_controller();
    c.set_midi_system(Arc::new(midi.clone()));
    c.watch_midi_ports();
    let start = Instant::now();
    while open_ids(&c) != ["28:0"] {
        c.tick();
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(c.midi_input_is_on("24:0"), "it opens");
    // The person closes it before the driver answers.
    c.choose_midi_input(&keys(), false).unwrap();
    drop(hold);
    std::thread::sleep(Duration::from_millis(50));
    wait(&mut c, |_| true);
    assert_eq!(open_ids(&c), ["28:0"]);
}

#[test]
fn a_port_that_does_not_open_gets_one_try() {
    let midi = TestMidi::default();
    midi.set_inputs(&[keys()]);
    midi.break_port("24:0");
    let mut c = offline_controller();
    c.set_midi_system(Arc::new(midi.clone()));
    c.watch_midi_ports();
    wait(&mut c, |c| !c.ports.news.is_empty());
    assert!(c.take_midi_news()[0].contains("does not open"));
    plug(&mut c, &midi, &[keys(), through()]);
    assert_eq!(midi.calls(), ["24:0"]);
    // The person tries it: now it is an error.
    c.take_notices();
    c.choose_midi_input(&keys(), true).unwrap();
    wait(&mut c, |c| !c.notices.is_empty());
    assert_eq!(c.take_notices()[0].kind, NoticeKind::Error);
}

#[test]
fn a_control_surface_keeps_its_port() {
    let surface = SurfaceSetting {
        kind: SurfaceKind::default(),
        input: "24:0".into(),
        output: "24:0".into(),
    };
    let (mut c, _midi) = watching(&[keys()], &[], &MidiChoices::default());
    assert_eq!(open_ids(&c), ["24:0"]);
    c.keep_surface_inputs(&[surface]);
    assert!(open_ids(&c).is_empty(), "a fader must not play notes");
    c.connect_ports();
    wait(&mut c, |_| true);
    assert!(open_ids(&c).is_empty());
}

#[test]
fn a_new_port_of_an_unknown_kind_only_tells() {
    let (mut c, midi) = watching(&[], &[], &MidiChoices::default());
    plug(
        &mut c,
        &midi,
        &[test_port("30:0", "Bus", PortKind::Unknown)],
    );
    assert!(open_ids(&c).is_empty());
    assert!(c.take_midi_news()[0].starts_with("New MIDI input: Bus"));
}

#[test]
fn a_lost_device_ends_its_notes() {
    let (mut c, midi) = watching(&[keys()], &[], &MidiChoices::default());
    let (producer, mut queue) = rtrb::RingBuffer::new(16);
    c.midi.set_input_queue(producer);
    assert!(midi.send("24:0", &[0x90, 60, 100]));
    plug(&mut c, &midi, &[]);
    let pitches: Vec<_> = std::iter::from_fn(|| queue.pop().ok())
        .map(|timed| (timed.port, timed.message.to_bytes().as_slice()[0]))
        .collect();
    assert_eq!(pitches, [(0, 0x90), (0, 0x80)]);
}

#[test]
fn the_check_of_the_project_ports_waits_for_the_first_ports() {
    let midi = TestMidi::default();
    midi.set_inputs(&[keys()]);
    let mut c = offline_controller();
    c.stop_autosave();
    let track = c.add_track(NewTrack::Midi(None), None).unwrap();
    let route = |port: &str| MidiInputRoute {
        port: Some(port.into()),
        ..MidiInputRoute::default()
    };
    c.set_midi_input(track, route("Keys 24:0")).unwrap();
    c.set_midi_system(Arc::new(midi));
    c.watch_midi_ports();
    assert!(c.routes_wait_for_ports());
    c.take_notices();
    wait(&mut c, |c| !open_ids(c).is_empty());
    c.tick();
    assert!(c.take_notices().is_empty(), "the port opened by itself");
    c.set_midi_input(track, route("Gone")).unwrap();
    assert!(!c.routes_wait_for_ports());
}

/// Play a note from the keyboard and give the hints.
fn hints(c: &mut Controller, midi: &TestMidi) -> Vec<Notice> {
    c.tick();
    c.take_notices();
    assert!(midi.send("24:0", &[0x90, 60, 100]));
    c.tick();
    c.take_notices()
}

#[test]
fn a_note_without_a_track_gives_one_hint() {
    let (mut c, midi) = watching(&[keys()], &[], &MidiChoices::default());
    let hint = hints(&mut c, &midi);
    assert_eq!(hint.len(), 1);
    assert!(hint[0].text.contains("Add a MIDI track"), "{hint:?}");
    assert!(hints(&mut c, &midi).is_empty(), "one time");
}

#[test]
fn a_note_that_a_track_plays_gives_no_hint() {
    let (mut c, midi) = watching(&[keys()], &[], &MidiChoices::default());
    let instrument = InstrumentChoice::Builtin(sounder_engine::InstrumentKind::Synth2);
    let track = c.add_track(NewTrack::Midi(Some(instrument)), None).unwrap();
    c.set_keys_track(track).unwrap();
    assert!(hints(&mut c, &midi).is_empty());
    c.set_monitor(track, Monitor::Off).unwrap();
    let hint = hints(&mut c, &midi);
    assert!(hint[0].text.contains("Click a MIDI track"), "{hint:?}");
}
