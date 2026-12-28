//! Window tests of phase 239: the lists of the MIDI input ports in the Settings and in the MIDI
//! window. The ports are the ports of the test.

use std::sync::Arc;

use sounder_io::midi::{MidiPort, PortKind};

use super::settings::Tab;
use super::settings_tabs::{open_tab, test_dir};
use super::*;
use crate::midi_io::test_system::{TestMidi, test_port};
use crate::settings::{Settings, Theme};

const SWITCH: &str = "Connect a new MIDI device by itself";

fn keys() -> MidiPort {
    test_port("24:0", "Keys 49", PortKind::Hardware)
}

fn ports() -> [MidiPort; 3] {
    [
        keys(),
        test_port("28:0", "Pads", PortKind::Hardware),
        test_port("14:0", "Midi Through", PortKind::System),
    ]
}

/// Give the window ports of a test. It looks for new ports as the program does.
pub(super) fn plug_in(harness: &mut Harness<'static, SounderApp>, ports: &[MidiPort]) -> TestMidi {
    let midi = TestMidi::default();
    midi.set_inputs(ports);
    let program = controller_mut(harness);
    program.set_midi_system(Arc::new(midi.clone()));
    program.watch_midi_ports();
    wait(harness, |h| controller(h).midi_ports_revision() > 0);
    midi
}

/// The keyboard, the pads and the system port of the pictures.
pub(super) fn plug_in_keyboard(harness: &mut Harness<'static, SounderApp>) -> TestMidi {
    plug_in(harness, &ports())
}

fn wait(
    harness: &mut Harness<'static, SounderApp>,
    done: impl FnMut(&mut Harness<'static, SounderApp>) -> bool,
) {
    wait_for(harness, "the change of the MIDI ports", done);
}

fn is_open(harness: &Harness<'static, SounderApp>, id: &str) -> bool {
    let ports = controller(harness).midi_input_ports();
    ports.iter().any(|p| p.id == id)
}

fn lights(harness: &Harness<'static, SounderApp>, on: bool) -> usize {
    let name = if on {
        "MIDI comes in"
    } else {
        "No MIDI comes in"
    };
    rects_of(harness, name).len()
}

#[test]
fn the_settings_show_devices_first_and_keep_a_closed_port() {
    let dir = test_dir("midi-ports");
    let file = dir.join("settings.ron");
    let mut harness = window();
    let saved = harness.state().settings.saved().clone();
    harness.state_mut().settings = SettingsUi::new(saved, Some(file.clone()));
    let _midi = plug_in(&mut harness, &ports());
    wait(&mut harness, |h| is_open(h, "24:0") && is_open(h, "28:0"));
    assert!(!is_open(&harness, "14:0"));
    open_tab(&mut harness, Tab::Midi);
    let top = |h: &Harness<'static, SounderApp>, name: &str| rects_of(h, name)[0].top();
    let system = top(&harness, "System: Midi Through 14:0");
    assert!(top(&harness, "Keys 49 24:0") < system && top(&harness, "Pads 28:0") < system);

    click_exact(&mut harness, "Keys 49 24:0");
    frames(&mut harness, 3);
    assert!(!is_open(&harness, "24:0"));
    let saved = Settings::load(&file).unwrap();
    assert_eq!(saved.midi_choices.closed, ["Keys 49"]);
    click_exact(&mut harness, "Keys 49 24:0");
    wait(&mut harness, |h| is_open(h, "24:0"));
    frames(&mut harness, 2);
    let saved = Settings::load(&file).unwrap();
    assert!(saved.midi_choices.closed.is_empty());
    assert_eq!(saved.midi_inputs, ["24:0"]);

    click_exact(&mut harness, SWITCH);
    frames(&mut harness, 3);
    assert!(!Settings::load(&file).unwrap().midi_choices.connect_new);
    assert!(is_open(&harness, "28:0"), "an open port stays open");
}

#[test]
fn a_new_keyboard_shows_in_the_open_settings_and_in_the_status_bar() {
    let mut harness = window();
    let midi = plug_in(&mut harness, &[]);
    open_tab(&mut harness, Tab::Midi);
    assert!(shows_text(&harness, "No MIDI input ports."));
    midi.set_inputs(&[keys()]);
    wait(&mut harness, |h| {
        shows_text(h, "MIDI input connected: Keys 49")
    });
    assert!(!rects_of(&harness, "Keys 49 24:0").is_empty());
    assert!(harness.state().toasts.shown().is_none(), "a quiet message");
}

#[test]
fn a_light_moves_nothing_in_all_themes() {
    for (theme, zoom) in [
        (Theme::Dark, 1.0),
        (Theme::Light, 1.0),
        (Theme::HighContrast, 1.25),
    ] {
        let mut harness = window_with(|s| {
            s.theme = theme;
            s.zoom = zoom;
        });
        let midi = plug_in(&mut harness, &ports());
        wait(&mut harness, |h| is_open(h, "24:0"));
        open_tab(&mut harness, Tab::Midi);
        frames(&mut harness, 2);
        assert_eq!((lights(&harness, true), lights(&harness, false)), (0, 3));
        let before = rects_of(&harness, "Keys 49 24:0");
        // The light goes out by real time: send the note again before each frame.
        wait(&mut harness, |h| {
            midi.send("24:0", &[0xB0, 1, 64]);
            lights(h, true) == 1
        });
        assert_eq!(rects_of(&harness, "Keys 49 24:0"), before);
        wait(&mut harness, |h| lights(h, true) == 0);
    }
}

#[test]
fn the_midi_window_opens_and_closes_a_port() {
    let mut harness = window();
    let _midi = plug_in(&mut harness, &ports());
    wait(&mut harness, |h| is_open(h, "24:0"));
    harness.state_mut().windows.midi = true;
    frames(&mut harness, 3);
    click_exact(&mut harness, "System: Midi Through 14:0");
    wait(&mut harness, |h| is_open(h, "14:0"));
    click_exact(&mut harness, "Keys 49 24:0");
    wait(&mut harness, |h| !is_open(h, "24:0"));
    let saved = harness.state().settings.saved();
    assert_eq!(saved.midi_choices.opened, ["Midi Through"]);
    assert_eq!(saved.midi_choices.closed, ["Keys 49"]);
}

#[test]
fn defaults_forget_the_choices() {
    let mut harness = window();
    let _midi = plug_in(&mut harness, &ports());
    wait(&mut harness, |h| is_open(h, "24:0"));
    open_tab(&mut harness, Tab::Midi);
    click_exact(&mut harness, "Keys 49 24:0");
    click_exact(&mut harness, "System: Midi Through 14:0");
    wait(&mut harness, |h| !is_open(h, "24:0") && is_open(h, "14:0"));
    click_exact(&mut harness, "Defaults");
    wait(&mut harness, |h| is_open(h, "24:0") && !is_open(h, "14:0"));
}
