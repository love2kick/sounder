//! MIDI learn on the controls of all panels (phase 237).

use super::*;
use crate::controller::DeviceChoice;
use sounder_model::DeviceKind;

mod connected;
mod exceptions;
mod hosted;
mod walk;

use walk::walk;

type Window = Harness<'static, SounderApp>;

/// Fail with all controls that a walk found without MIDI learn.
fn assert_none(missing: &[String]) {
    assert!(
        missing.is_empty(),
        "These controls have no MIDI learn. Give it to them, or add them with a reason to \
         exceptions.rs:\n{}",
        missing.join("\n")
    );
}

/// Walk over the panels of the devices of `kinds`.
fn walk_devices(kinds: &[DeviceKind]) {
    let mut missing = Vec::new();
    for kind in kinds {
        let mut harness = walk::large_window();
        let new = if kind.is_midi() {
            NewTrack::Midi(None)
        } else {
            NewTrack::Audio
        };
        let track = controller_mut(&mut harness).add_track(new, None).unwrap();
        let target = ChannelTarget::Track(track);
        let id = controller_mut(&mut harness)
            .insert_device(target, None, &DeviceChoice::Builtin(*kind))
            .unwrap();
        harness.state_mut().devices.select_device(target, id);
        frames(&mut harness, 6);
        let (without, found) = walk(&mut harness, &format!("{kind:?}"));
        missing.extend(without);
        // A new effect patch has no knob.
        assert!(!found.is_empty() || *kind == DeviceKind::Patch, "{kind:?}");
    }
    assert_none(&missing);
}

/// Give one of `parts` parts of the built-in devices: the tests run at the same time.
fn part(number: usize) -> Vec<DeviceKind> {
    let kinds = DeviceKind::ALL.into_iter().enumerate();
    kinds
        .filter(|(n, kind)| n % PARTS == number && *kind != DeviceKind::Plugin)
        .map(|(_, kind)| kind)
        .collect()
}

const PARTS: usize = 4;

#[test]
fn each_control_of_the_effects_has_midi_learn_1() {
    walk_devices(&part(0));
}

#[test]
fn each_control_of_the_effects_has_midi_learn_2() {
    walk_devices(&part(1));
}

#[test]
fn each_control_of_the_effects_has_midi_learn_3() {
    walk_devices(&part(2));
}

#[test]
fn each_control_of_the_effects_has_midi_learn_4() {
    walk_devices(&part(3));
}

#[test]
fn each_control_of_the_built_in_instruments_has_midi_learn() {
    let mut missing = Vec::new();
    for kind in InstrumentKind::ALL {
        if matches!(kind, InstrumentKind::Plugin | InstrumentKind::Synth2) {
            continue;
        }
        let mut harness = walk::large_window();
        builtin_track(&mut harness, kind);
        missing.extend(walk(&mut harness, &format!("{kind:?}")).0);
    }
    assert_none(&missing);
}

#[test]
fn each_control_of_the_synth_has_midi_learn() {
    let mut harness = walk::large_window();
    let track = builtin_track(&mut harness, InstrumentKind::Synth2);
    let mut missing = Vec::new();
    for page in 0..=synth_panel::ROUTE_PAGE {
        synth_panel::set_page(&harness.ctx, track, page);
        frames(&mut harness, 6);
        missing.extend(walk(&mut harness, &format!("Synth2 page {page}")).0);
    }
    assert_none(&missing);
}

/// Walk over `pages` pages of the Sounder synth `id`.
fn walk_synth(id: &str, pages: usize) {
    let mut harness = walk::large_window();
    let track = plugin_track(&mut harness, id);
    let mut missing = Vec::new();
    for page in 0..pages {
        synth_ui::set_plugin_page(&harness.ctx, track, page);
        frames(&mut harness, 6);
        missing.extend(walk(&mut harness, &format!("{id} page {page}")).0);
    }
    assert_none(&missing);
}

#[test]
fn each_control_of_sketch_and_mono_has_midi_learn() {
    walk_synth(sounder_sketch::ID, 1);
    walk_synth(sounder_mono::ID, 2);
}

#[test]
fn each_control_of_mdrc_has_midi_learn() {
    walk_synth(sounder_mdrc::ID, 3);
}

#[test]
fn each_control_of_supernova_has_midi_learn() {
    walk_synth(sounder_supernova::ID, 10);
}

#[test]
fn each_control_of_fm6_has_midi_learn() {
    walk_synth(sounder_fm6::ID, 6);
}

#[test]
fn each_control_of_workstation_has_midi_learn() {
    walk_synth(sounder_workstation::ID, 9);
}
