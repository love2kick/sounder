use sounder_engine::{ChannelTarget, DeviceKind};
use sounder_model::AutomationTarget;

use super::*;
use crate::controller::{DeviceChoice, offline_controller};

fn synth() -> NewTrack {
    NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth2)))
}

fn order(controller: &Controller) -> Vec<TrackId> {
    controller.project().tracks().iter().map(|t| t.id).collect()
}

#[test]
fn add_track_inserts_after_a_track_and_names_by_kind() {
    let mut controller = offline_controller();
    let a = controller.add_track(NewTrack::Audio, None).unwrap();
    let b = controller.add_track(synth(), None).unwrap();
    let c = controller.add_track(NewTrack::Audio, Some(a)).unwrap();
    let d = controller.add_track(NewTrack::Midi(None), Some(c)).unwrap();
    assert_eq!(order(&controller), [a, c, d, b]);
    let name = |id| controller.project().track(id).unwrap().name.clone();
    assert_eq!((name(a), name(c)), ("Audio 1".into(), "Audio 2".into()));
    assert_eq!(name(b), "Synth 1");
    assert_eq!(name(d), "MIDI 1");
    let midi = controller.project().track(d).unwrap();
    assert!(midi.is_midi() && midi.instrument.is_none());
    // The new MIDI track has the keys, and no track is armed.
    assert_eq!(controller.keys_track(), Some(d));
    assert_eq!(controller.armed_track(), None);
    assert!(
        controller
            .add_track(NewTrack::Audio, Some(TrackId(99)))
            .is_err()
    );
}

#[test]
fn each_track_change_is_one_undo_step() {
    let mut controller = offline_controller();
    let a = controller.add_track(synth(), None).unwrap();
    let copy = controller.duplicate_track(a).unwrap();
    assert_eq!(controller.project().track(copy).unwrap().name, "Synth 2");
    controller.rename_track(copy, "  Lead ").unwrap();
    controller.rename_track(copy, "Lead").unwrap();
    controller.set_track_color(copy, Some(4)).unwrap();
    controller.set_instrument(copy, None).unwrap();
    let track = controller.project().track(copy).unwrap();
    assert_eq!(track.name, "Lead");
    assert_eq!(track.color, Some(4));
    assert!(track.instrument.is_none());

    assert_eq!(controller.undo().unwrap(), "Remove instrument");
    assert!(
        controller
            .project()
            .track(copy)
            .unwrap()
            .instrument
            .is_some()
    );
    assert_eq!(controller.undo().unwrap(), "Track color");
    assert_eq!(controller.undo().unwrap(), "Rename track");
    assert_eq!(controller.project().track(copy).unwrap().name, "Synth 2");
    assert_eq!(controller.undo().unwrap(), "Duplicate track");
    assert_eq!(order(&controller), [a]);
    controller.redo().unwrap();
    assert_eq!(order(&controller), [a, copy]);
}

#[test]
fn copy_instrument_gives_the_same_sound_and_new_rack_ids() {
    let mut controller = offline_controller();
    let rack = NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Rack)));
    let from = controller.add_track(rack, None).unwrap();
    let eq = controller
        .insert_chain_device(
            sounder_model::ChainRef::InstrumentRack(from, 0),
            None,
            &DeviceChoice::Builtin(DeviceKind::Eq),
        )
        .unwrap();
    controller
        .set_chain_instrument_param(from, 0, 0, 2.0)
        .unwrap();
    let to = controller.add_track(synth(), None).unwrap();
    let audio = controller.add_track(NewTrack::Audio, None).unwrap();
    assert!(controller.copy_instrument(from, audio).is_err());
    assert!(controller.copy_instrument(from, from).is_err());
    controller.copy_instrument(from, to).unwrap();
    let instrument =
        |c: &Controller, id| c.project().track(id).unwrap().instrument.clone().unwrap();
    let (a, b) = (instrument(&controller, from), instrument(&controller, to));
    assert_eq!(b.kind, InstrumentKind::Rack);
    let rack_of = |i: &sounder_model::InstrumentModel| i.rack.clone().unwrap();
    let played = |i: &sounder_model::InstrumentModel| rack_of(i).chains[0].instrument.clone();
    let (mut old, mut new) = (played(&a).unwrap(), played(&b).unwrap());
    let ids = (old.id.take().unwrap(), new.id.take().unwrap());
    assert_ne!(ids.0, ids.1, "the copy has its own ID");
    assert_eq!(new, old);
    let copied = rack_of(&b).chains[0].devices[0].id;
    assert_eq!(rack_of(&a).chains[0].devices[0].id, eq);
    assert_ne!(copied, eq);
    controller.undo().unwrap();
    assert_eq!(instrument(&controller, to).kind, InstrumentKind::Synth2);
}

#[test]
fn convert_synth_keeps_the_settings_and_moves_lanes_and_mappings() {
    use sounder_dsp::synth as classic;
    let mut controller = offline_controller();
    let old = NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth)));
    let track = controller.add_track(old, None).unwrap();
    controller
        .set_instrument_param(track, classic::CUTOFF, 700.0)
        .unwrap();
    controller
        .add_automation_lane(
            sounder_model::AutomationOwner::Track(track),
            AutomationTarget::Instrument(classic::RESONANCE),
        )
        .unwrap();
    let learned = LearnTarget::Instrument(track, classic::CUTOFF);
    controller
        .learn
        .map
        .push((sounder_model::MidiSource::Control(0, 20), learned));
    controller.convert_synth(track).unwrap();

    let model = controller.project().track(track).unwrap();
    let instrument = model.instrument.as_ref().unwrap();
    assert_eq!(instrument.kind, InstrumentKind::Synth2);
    assert_eq!(instrument.params[synth2::FILTER1 + synth2::CUTOFF], 700.0);
    assert_eq!(
        model.automation[0].target,
        AutomationTarget::Instrument(synth2::FILTER1 + synth2::RESONANCE)
    );
    assert_eq!(
        controller.learned()[0].1,
        LearnTarget::Instrument(track, synth2::FILTER1 + synth2::CUTOFF)
    );
    assert!(
        controller.convert_synth(track).is_err(),
        "only a classic synth"
    );
    assert_eq!(controller.undo().unwrap(), "Convert to the new synth");
    let instrument = controller
        .project()
        .track(track)
        .unwrap()
        .instrument
        .clone();
    assert_eq!(instrument.unwrap().kind, InstrumentKind::Synth);
}

#[test]
fn set_instrument_needs_midi_track_and_drops_its_automation() {
    let mut controller = offline_controller();
    let audio = controller.add_track(NewTrack::Audio, None).unwrap();
    assert!(controller.set_instrument(audio, None).is_err());
    assert!(controller.rename_track(audio, " ").is_err());
    let midi = controller.add_track(synth(), None).unwrap();
    controller
        .add_automation_lane(
            sounder_model::AutomationOwner::Track(midi),
            AutomationTarget::Instrument(0),
        )
        .unwrap();
    let cutoff = synth2::FILTER1 + synth2::CUTOFF;
    controller
        .set_instrument_param(midi, cutoff, 900.0)
        .unwrap();
    let undo = controller.undo_label().map(str::to_owned);
    // The same kind keeps the values and the automation: no change, no undo step.
    controller
        .set_instrument(
            midi,
            Some(InstrumentChoice::Builtin(InstrumentKind::Synth2)),
        )
        .unwrap();
    let track = controller.project().track(midi).unwrap();
    assert_eq!(track.instrument.as_ref().unwrap().params[cutoff], 900.0);
    assert_eq!(track.automation.len(), 1);
    assert_eq!(controller.undo_label().map(str::to_owned), undo);
    controller
        .set_instrument(
            midi,
            Some(InstrumentChoice::Builtin(InstrumentKind::Sampler)),
        )
        .unwrap();
    let track = controller.project().track(midi).unwrap();
    assert_eq!(
        track.instrument.as_ref().unwrap().kind,
        InstrumentKind::Sampler
    );
    assert!(track.automation.is_empty());
}

#[test]
fn remove_track_removes_its_learn_connections() {
    let mut controller = offline_controller();
    let a = controller.add_track(synth(), None).unwrap();
    let b = controller.add_track(synth(), None).unwrap();
    let device = controller
        .insert_device(
            ChannelTarget::Track(a),
            None,
            &DeviceChoice::Builtin(DeviceKind::Eq),
        )
        .unwrap();
    controller.learn.map = vec![
        (
            sounder_model::MidiSource::Control(0, 1),
            LearnTarget::Volume(ChannelTarget::Track(a)),
        ),
        (
            sounder_model::MidiSource::Control(0, 2),
            LearnTarget::Instrument(a, 0),
        ),
        (
            sounder_model::MidiSource::Control(0, 3),
            LearnTarget::Device(device, 0),
        ),
        (
            sounder_model::MidiSource::Control(0, 4),
            LearnTarget::Volume(ChannelTarget::Track(b)),
        ),
    ];
    controller.remove_track(a).unwrap();
    assert_eq!(
        controller.learn.map,
        [(
            sounder_model::MidiSource::Control(0, 4),
            LearnTarget::Volume(ChannelTarget::Track(b))
        )]
    );
}

/// D197: the input goes back to the default in the step of the removal.
#[test]
fn remove_track_resets_the_midi_input_from_it_in_one_step() {
    let mut c = offline_controller();
    let source = c.add_track(synth(), None).unwrap();
    let player = c.add_track(synth(), None).unwrap();
    let route = sounder_model::MidiInputRoute {
        track: Some(source),
        ..Default::default()
    };
    c.set_midi_input(player, route.clone()).unwrap();
    let steps = c.history_depth();
    let input = |c: &Controller| c.project().track(player).unwrap().midi_input.clone();
    c.remove_track(source).unwrap();
    assert_eq!(input(&c), sounder_model::MidiInputRoute::default());
    assert_eq!(c.history_depth(), steps + 1);
    c.undo().unwrap();
    assert_eq!(input(&c), route);
}
