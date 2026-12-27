use sounder_dsp::param::defaults;
use sounder_engine::{DeviceKind, TrackId, device_params};

use super::*;
use crate::controller::{DeviceChoice, NewTrack, offline_controller};

fn device(c: &mut Controller, track: TrackId, kind: DeviceKind) -> DeviceId {
    c.insert_device(
        ChannelTarget::Track(track),
        None,
        &DeviceChoice::Builtin(kind),
    )
    .unwrap()
}

/// Give the choice of a MIDI track with the built-in synth.
fn midi_synth() -> NewTrack {
    use crate::controller::InstrumentChoice;
    NewTrack::Midi(Some(InstrumentChoice::Builtin(
        sounder_engine::InstrumentKind::Synth2,
    )))
}

/// Make a controller with an audio track with a filter and an LFO.
fn with_lfo() -> (Controller, TrackId, DeviceId, DeviceId) {
    let mut c = offline_controller();
    c.new_project();
    let track = c.add_track(NewTrack::Audio, None).unwrap();
    let filter = device(&mut c, track, DeviceKind::Filter);
    let lfo = device(&mut c, track, DeviceKind::Lfo);
    (c, track, filter, lfo)
}

#[test]
fn a_target_is_one_undo_step_and_a_drag_of_its_amount_is_one_more() {
    let (mut c, _, filter, lfo) = with_lfo();
    let cutoff = AutomationTarget::Device(filter, 0);
    let steps = c.history_labels().0.len();
    c.set_modulation(lfo, cutoff, Some(0.5)).unwrap();
    for amount in [0.4, 0.3, -0.2] {
        c.set_modulation(lfo, cutoff, Some(amount)).unwrap();
    }
    assert_eq!(c.history_labels().0.len(), steps + 2);
    let model = c.project().device(lfo).unwrap();
    assert_eq!(model.modulation[0].amount, -0.2);
    c.undo().unwrap();
    assert_eq!(c.project().device(lfo).unwrap().modulation[0].amount, 0.5);
    c.undo().unwrap();
    assert!(c.project().device(lfo).unwrap().modulation.is_empty());
}

#[test]
fn targets_must_be_knobs_of_the_same_channel() {
    let (mut c, _, filter, lfo) = with_lfo();
    let other = c.add_track(NewTrack::Audio, None).unwrap();
    let eq = device(&mut c, other, DeviceKind::Eq);
    assert!(
        c.set_modulation(lfo, AutomationTarget::Device(eq, 0), Some(0.5))
            .is_err()
    );
    assert!(
        c.set_modulation(lfo, AutomationTarget::Mute, Some(0.5))
            .is_err()
    );
    assert!(
        c.set_modulation(lfo, AutomationTarget::Volume, Some(f32::NAN))
            .is_err()
    );
    assert!(
        c.set_modulation(filter, AutomationTarget::Volume, Some(0.5))
            .is_err()
    );
    let offers = |c: &Controller, target| {
        let groups = c.modulation_groups(lfo);
        let mut params = groups.iter().flat_map(|g| &g.params);
        params.any(|p| p.target == target)
    };
    assert!(offers(&c, AutomationTarget::Volume));
    assert!(!offers(&c, AutomationTarget::Mute));
    c.set_modulation(lfo, AutomationTarget::Volume, Some(0.5))
        .unwrap();
    assert!(!offers(&c, AutomationTarget::Volume));
}

#[test]
fn the_map_mode_connects_the_clicked_knob_and_ends() {
    let (mut c, track, filter, lfo) = with_lfo();
    assert!(c.map_modulation(LearnTarget::Device(filter, 0)).is_err());
    c.set_modulation_mapping(Some(lfo));
    assert_eq!(c.modulation_mapping(), Some(lfo));
    c.map_modulation(LearnTarget::Device(filter, 0)).unwrap();
    assert_eq!(c.modulation_mapping(), None);
    let views = c.modulations_on(LearnTarget::Device(filter, 0));
    assert_eq!(views.len(), 1);
    assert_eq!((views[0].source, views[0].amount), (lfo, MAP_AMOUNT));
    c.set_modulation_mapping(Some(lfo));
    c.map_modulation(LearnTarget::Volume(ChannelTarget::Track(track)))
        .unwrap();
    assert_eq!(c.project().device(lfo).unwrap().modulation.len(), 2);
    // An EQ is not a modulator: no map mode.
    c.set_modulation_mapping(Some(filter));
    assert_eq!(c.modulation_mapping(), None);
}

/// M-4: the LFO and its target are one undo step. The LFO goes after the
/// device of the knob and after the other modulators.
#[test]
fn a_new_lfo_on_a_knob_is_one_undo_step() {
    let mut c = offline_controller();
    c.new_project();
    let track = c.add_track(midi_synth(), None).unwrap();
    let channel = ChannelTarget::Track(track);
    let arp = device(&mut c, track, DeviceKind::Arpeggiator);
    let filter = device(&mut c, track, DeviceKind::Filter);
    let eq = device(&mut c, track, DeviceKind::Eq);
    let chain = |c: &Controller| -> Vec<DeviceId> {
        let devices = c.project().devices(channel).unwrap();
        devices.iter().map(|d| d.id).collect()
    };
    let steps = c.history_labels().0.len();
    let next = c.project().next_device_id();
    let lfo = c.add_lfo_on(LearnTarget::Device(filter, 0)).unwrap();
    assert_eq!(lfo, next);
    assert_eq!(chain(&c), [arp, filter, lfo, eq]);
    let views = c.modulations_on(LearnTarget::Device(filter, 0));
    assert_eq!((views[0].source, views[0].amount), (lfo, MAP_AMOUNT));
    assert_eq!(c.history_labels().0.len(), steps + 1);
    c.undo().unwrap();
    assert_eq!(chain(&c), [arp, filter, eq]);
    c.redo().unwrap();
    assert_eq!(c.modulations_on(LearnTarget::Device(filter, 0)).len(), 1);

    let second = c.add_lfo_on(LearnTarget::Instrument(track, 0)).unwrap();
    assert_eq!(chain(&c), [arp, filter, lfo, second, eq]);
    assert_eq!(c.device_label(lfo), "LFO 1");
    assert_eq!(c.device_label(second), "LFO 2");
    // The mute is not a knob, and an arpeggiator is before the instrument: no
    // device and no undo step.
    let steps = c.history_labels().0.len();
    let error = c.add_lfo_on(LearnTarget::Device(arp, 0)).unwrap_err();
    assert!(error.contains("notes"), "{error}");
    assert!(c.add_lfo_on(LearnTarget::Mute(channel)).is_err());
    assert_eq!(c.history_labels().0.len(), steps);
}

/// M-7: equal devices of a chain get numbers in the order of the chain.
#[test]
fn equal_devices_have_numbers_in_their_names() {
    let (mut c, track, filter, lfo) = with_lfo();
    let other = device(&mut c, track, DeviceKind::Filter);
    assert_eq!(c.device_label(filter), "Filter");
    assert_eq!(c.device_label(other), "Filter 2");
    assert_eq!(
        c.modulation_target_name(lfo, AutomationTarget::Device(other, 0)),
        Some(format!(
            "Filter 2: {}",
            device_params(DeviceKind::Filter)[0].name
        ))
    );
}

/// RP-9: the number of a modulator stays when another one moves or goes away.
#[test]
fn modulators_keep_their_names() {
    let (mut c, track, _, first) = with_lfo();
    let channel = ChannelTarget::Track(track);
    assert_eq!(c.device_label(first), "LFO 1", "alone in the chain");
    let second = device(&mut c, track, DeviceKind::Lfo);
    let steps = device(&mut c, track, DeviceKind::StepModulator);
    let names = |c: &Controller, ids: &[DeviceId]| -> Vec<String> {
        ids.iter().map(|id| c.device_label(*id)).collect()
    };
    let all = [first, second, steps];
    let expected = ["LFO 1", "LFO 2", "Step modulator 1"];
    assert_eq!(names(&c, &all), expected);
    c.move_device(second, 0).unwrap();
    assert_eq!(names(&c, &all), expected, "after a move");
    c.remove_device(first).unwrap();
    assert_eq!(names(&c, &all[1..]), expected[1..], "after a removal");
    let place = AutomationTarget::Device(second, 0);
    assert!(
        c.target_label(channel, place).name().starts_with("LFO 2: "),
        "the lane"
    );

    // The next LFO takes the free number, and an undo gives the names back.
    let next = device(&mut c, track, DeviceKind::Lfo);
    assert_eq!(c.device_label(next), "LFO 1");
    c.undo().unwrap();
    c.undo().unwrap();
    assert_eq!(names(&c, &all), expected, "after the undo of the removal");

    // A copy gets a new name in its channel. In another channel it keeps its name.
    let copy = c.duplicate_device(second).unwrap();
    assert_eq!(c.device_label(copy), "LFO 3");
    assert_eq!(names(&c, &all), expected);
    let twin = c.duplicate_track(track).unwrap();
    let labels = |c: &Controller, track| -> Vec<String> {
        let ids: Vec<DeviceId> = c.modulators(ChannelTarget::Track(track)).collect();
        names(c, &ids)
    };
    assert_eq!(labels(&c, twin), labels(&c, track));
    let other = c.add_track(NewTrack::Audio, None).unwrap();
    device(&mut c, other, DeviceKind::RandomModulator);
    let away = c
        .move_device_to(copy, ChannelTarget::Track(other), None, true)
        .unwrap();
    assert_eq!(c.device_label(away), "LFO 3", "its number is free there");
    let away = c
        .move_device_to(first, ChannelTarget::Track(other), None, true)
        .unwrap();
    assert_eq!(c.device_label(away), "LFO 1", "only its color is taken");

    // A cut and a paste, and a move into a rack chain and out of it, keep the name.
    c.cut_device(second).unwrap();
    let second = c.paste_device(channel, None).unwrap();
    assert_eq!(c.device_label(second), "LFO 2");
    let rack = c.group_into_rack(second).unwrap();
    assert_eq!(c.device_label(second), "LFO 2", "in a rack");
    let chain = sounder_model::ChainRef::Rack(rack, 0);
    let nested = c
        .insert_chain_device(chain, None, &DeviceChoice::Builtin(DeviceKind::Lfo))
        .unwrap();
    assert_eq!(c.device_label(nested), "LFO 4", "one count for the channel");
    let out = c
        .move_device_to_chain(
            second,
            sounder_model::ChainRef::Channel(channel),
            Some(0),
            false,
        )
        .unwrap();
    assert_eq!(c.device_label(out), "LFO 2");
}

/// M-6: the targets are in groups, and a group names its device.
#[test]
fn the_target_choices_are_in_groups() {
    let mut c = offline_controller();
    c.new_project();
    let track = c.add_track(midi_synth(), None).unwrap();
    device(&mut c, track, DeviceKind::Filter);
    let second = device(&mut c, track, DeviceKind::Filter);
    let lfo = device(&mut c, track, DeviceKind::Lfo);
    let groups = c.modulation_groups(lfo);
    let instrument = c.project().track(track).unwrap().instrument.as_ref();
    let names: Vec<&str> = groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Mixer",
            instrument.unwrap().name(),
            "Filter",
            "Filter 2",
            "LFO 1"
        ]
    );
    let first = |group: usize| {
        (
            groups[group].params[0].target,
            &*groups[group].params[0].name,
        )
    };
    assert_eq!(first(0), (AutomationTarget::Volume, "Volume"));
    let cutoff = device_params(DeviceKind::Filter)[0].name;
    assert_eq!(first(3), (AutomationTarget::Device(second, 0), cutoff));
}

#[test]
fn modulation_keeps_the_knob_values_and_the_saved_mark() {
    let (mut c, _, filter, lfo) = with_lfo();
    c.set_modulation(lfo, AutomationTarget::Device(filter, 0), Some(0.5))
        .unwrap();
    c.set_project_file(None);
    let knob = c.project().device(filter).unwrap().params.clone();
    for _ in 0..20 {
        c.tick();
    }
    assert_eq!(c.project().device(filter).unwrap().params, knob);
    assert!(!c.is_dirty(), "the modulation does not change the project");
    let params = defaults(device_params(DeviceKind::Filter));
    assert_eq!(knob, params);
}
