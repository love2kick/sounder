use sounder_engine::ChannelTarget;

use super::*;
use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

/// Give a controller with `count` audio tracks.
fn controller_with_tracks(count: usize) -> (Controller, Vec<TrackId>) {
    let mut controller = offline_controller();
    let tracks = (0..count)
        .map(|_| controller.add_track(NewTrack::Audio, None).unwrap())
        .collect();
    (controller, tracks)
}

/// Review of phase 163: Synth v2 got its inserts (format 20) after the
/// racks (format 6). The chain of an older file, or of an older rack preset,
/// has a shorter list: a write to a new parameter stays in the model and in the file.
#[test]
fn a_short_list_of_an_older_file_keeps_each_new_parameter() {
    use crate::controller::mods::ModOwner;
    use crate::controller::project::transport_file;
    use sounder_dsp::synth2::{INSERT_TYPE, insert_param};
    use sounder_model::ProjectFile;
    let (mut c, _) = controller_with_tracks(0);
    let rack = NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Rack)));
    let track = c.add_track(rack, None).unwrap();
    let owner = RackOwner::Instrument(track);
    let eq = DeviceChoice::Builtin(DeviceKind::Eq);
    let device = c
        .insert_chain_device(ChainRef::InstrumentRack(track, 0), None, &eq)
        .unwrap();
    let all = instrument_params(InstrumentKind::Synth2);
    let (first, last) = (insert_param(0, INSERT_TYPE), all.len() - 1);
    let eq_last = c.project().device(device).unwrap().params.len() - 1;
    let value = |i: usize| all[i].max;
    let shorten = |c: &mut Controller| {
        let chain = &mut c.project.rack_mut(owner).unwrap().chains[0];
        chain.instrument.as_mut().unwrap().params.truncate(first);
        c.project.device_mut(device).unwrap().params.truncate(1);
    };
    let saved = |c: &Controller| {
        let (mut file, _) = ProjectFile::new(c.project(), transport_file(&c.settings), None);
        file.version = 19;
        let text = file.to_text().unwrap();
        let project = ProjectFile::from_text(&text).unwrap().into_project(None);
        let project = project.project;
        let chain = &project.rack(owner).unwrap().chains[0];
        (
            chain.instrument.as_ref().unwrap().params.clone(),
            project.device(device).unwrap().params.clone(),
        )
    };
    let mut expected = sounder_dsp::param::defaults(all);
    expected[last] = value(last);

    // The chain panel, then the voice route, then the wavetables.
    shorten(&mut c);
    assert_eq!(saved(&c).0.len(), first, "the file has the short list");
    c.set_chain_instrument_param(track, 0, last, value(last))
        .unwrap();
    assert_eq!(saved(&c).0, expected);
    let place = ModOwner::Chain(track, 0);
    shorten(&mut c);
    c.set_route(place, Default::default(), &[(last, value(last))])
        .unwrap();
    assert_eq!(saved(&c).0, expected);
    shorten(&mut c);
    c.set_waves(place, Default::default(), &[(last, value(last))])
        .unwrap();
    assert_eq!(saved(&c).0, expected);

    // A macro reaches the instrument and a device of the chain.
    shorten(&mut c);
    for target in [
        MacroTarget::ChainInstrument(0, last),
        MacroTarget::Device(device, eq_last),
    ] {
        c.map_macro(owner, 0, target).unwrap();
    }
    c.set_instrument_param(track, 0, 1.0).unwrap();
    let (instrument, device_params) = saved(&c);
    assert_eq!(instrument, expected);
    let infos = sounder_engine::device_params(DeviceKind::Eq);
    let mut eq_expected = sounder_dsp::param::defaults(infos);
    // The short list has the first value of a new EQ.
    eq_expected[0] = sounder_dsp::effects::eq::start_values(5)[0];
    eq_expected[eq_last] = infos[eq_last].max;
    assert_eq!(device_params, eq_expected);
}

#[test]
fn macros_get_names_and_undo_gives_the_old_name() {
    let (mut controller, tracks) = controller_with_tracks(1);
    let rack = controller
        .insert_device(
            ChannelTarget::Track(tracks[0]),
            None,
            &DeviceChoice::Builtin(DeviceKind::AudioRack),
        )
        .unwrap();
    let owner = RackOwner::Device(rack);
    controller.rename_macro(owner, 2, " Brightness ").unwrap();
    let names = |c: &Controller| c.project().rack(owner).unwrap().macro_name(2);
    assert_eq!(names(&controller), "Brightness");
    assert_eq!(
        controller.project().rack(owner).unwrap().macro_names.len(),
        3
    );
    controller.rename_macro(owner, 2, "").unwrap();
    assert_eq!(names(&controller), "Macro 3");
    assert!(
        controller
            .project()
            .rack(owner)
            .unwrap()
            .macro_names
            .is_empty()
    );
    controller.undo().unwrap();
    assert_eq!(names(&controller), "Brightness");
    assert!(controller.rename_macro(owner, 8, "x").is_err());
}

#[test]
fn devices_move_into_a_rack_and_out_of_it() {
    let (mut controller, tracks) = controller_with_tracks(1);
    let target = ChannelTarget::Track(tracks[0]);
    let builtin = |kind| DeviceChoice::Builtin(kind);
    let eq = controller
        .insert_device(target, None, &builtin(DeviceKind::Eq))
        .unwrap();
    let rack = controller
        .insert_device(target, None, &builtin(DeviceKind::AudioRack))
        .unwrap();
    controller.add_rack_chain(RackOwner::Device(rack)).unwrap();
    // Into the rack: the device leaves the track chain.
    let moved = controller
        .move_device_to_chain(eq, ChainRef::Rack(rack, 0), None, false)
        .unwrap();
    let chain = |c: &Controller| c.project().chain(ChainRef::Rack(rack, 0)).unwrap().to_vec();
    assert_eq!(chain(&controller).len(), 1);
    assert_eq!(controller.project().devices(target).unwrap().len(), 1);
    // A rack cannot go into its own chain.
    assert!(
        controller
            .move_device_to_chain(rack, ChainRef::Rack(rack, 0), None, false)
            .is_err()
    );
    // Out of the rack, before the rack.
    controller
        .move_device_to_chain(moved, ChainRef::Channel(target), Some(0), false)
        .unwrap();
    assert!(chain(&controller).is_empty());
    let kinds: Vec<_> = controller
        .project()
        .devices(target)
        .unwrap()
        .iter()
        .map(|d| d.kind)
        .collect();
    assert_eq!(kinds, [DeviceKind::Eq, DeviceKind::AudioRack]);
    // A copy keeps the device in its place.
    let first = controller.project().devices(target).unwrap()[0].id;
    controller
        .move_device_to_chain(first, ChainRef::Rack(rack, 0), None, true)
        .unwrap();
    assert_eq!(chain(&controller).len(), 1);
    assert_eq!(controller.project().devices(target).unwrap().len(), 2);
    controller.undo().unwrap();
    assert!(chain(&controller).is_empty());
}

#[test]
fn audio_rack_chains_devices_and_undo() {
    let (mut controller, tracks) = controller_with_tracks(1);
    let target = ChannelTarget::Track(tracks[0]);
    let rack = controller
        .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::AudioRack))
        .unwrap();
    let owner = RackOwner::Device(rack);
    assert_eq!(controller.add_rack_chain(owner).unwrap(), 0);
    assert_eq!(controller.add_rack_chain(owner).unwrap(), 1);
    let eq = controller
        .insert_chain_device(
            ChainRef::Rack(rack, 1),
            None,
            &DeviceChoice::Builtin(DeviceKind::Eq),
        )
        .unwrap();
    assert_eq!(
        controller.project().device_place(eq),
        Some((ChainRef::Rack(rack, 1), 0))
    );
    assert_eq!(controller.project().device_channel(eq), Some(target));
    assert_eq!(controller.rack_of_device(eq), Some(owner));
    // A MIDI effect does not go into an audio rack.
    assert!(
        controller
            .insert_chain_device(
                ChainRef::Rack(rack, 0),
                None,
                &DeviceChoice::Builtin(DeviceKind::Chord),
            )
            .is_err()
    );
    // The macro sets the mapped parameter in the model.
    controller
        .map_macro(owner, 0, MacroTarget::Device(eq, 0))
        .unwrap();
    controller.set_device_param(rack, 0, 1.0).unwrap();
    let info = model_params(controller.project().device(eq).unwrap())[0];
    assert_eq!(controller.project().device(eq).unwrap().params[0], info.max);
    controller
        .change_rack_chain(owner, 1, ChainChange::Mute(true))
        .unwrap();
    assert!(controller.project().rack(owner).unwrap().chains[1].mute);
    // Removing the chain removes the device and the mapping.
    controller.remove_rack_chain(owner, 1).unwrap();
    assert!(controller.project().device(eq).is_none());
    assert!(controller.project().rack(owner).unwrap().maps.is_empty());
    controller.undo().unwrap();
    assert!(controller.project().device(eq).is_some());
    assert_eq!(controller.project().rack(owner).unwrap().maps.len(), 1);
}

#[test]
fn duplicate_rack_copies_chains_with_new_ids() {
    let (mut controller, tracks) = controller_with_tracks(1);
    let target = ChannelTarget::Track(tracks[0]);
    let eq = controller
        .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::Eq))
        .unwrap();
    let rack = controller.group_into_rack(eq).unwrap();
    controller
        .map_macro(RackOwner::Device(rack), 0, MacroTarget::Device(eq, 1))
        .unwrap();
    let copy = controller.duplicate_device(rack).unwrap();
    let copied = controller.project().rack(RackOwner::Device(copy)).unwrap();
    let inner = copied.chains[0].devices[0].id;
    assert_ne!(inner, eq);
    assert_eq!(copied.maps[0].target, MacroTarget::Device(inner, 1));
    // A device in a chain can be duplicated in its chain.
    let second = controller.duplicate_device(inner).unwrap();
    assert_eq!(
        controller.project().device_place(second),
        Some((ChainRef::Rack(copy, 0), 1))
    );
}

#[test]
fn group_into_rack_keeps_the_device() {
    let (mut controller, tracks) = controller_with_tracks(1);
    let target = ChannelTarget::Track(tracks[0]);
    let eq = controller
        .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::Eq))
        .unwrap();
    controller.set_device_param(eq, 0, 100.0).unwrap();
    let rack = controller.group_into_rack(eq).unwrap();
    let devices = controller.project().devices(target).unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].kind, DeviceKind::AudioRack);
    let chain = &devices[0].rack.as_ref().unwrap().chains[0];
    assert_eq!(chain.devices[0].params[0], 100.0);
    assert_eq!(devices[0].id, rack);
}

#[test]
fn instrument_rack_chains_and_drum_pad_chains() {
    let (mut controller, _) = controller_with_tracks(0);
    let track = controller
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Rack))),
            None,
        )
        .unwrap();
    let owner = RackOwner::Instrument(track);
    assert_eq!(controller.project().rack(owner).unwrap().chains.len(), 1);
    controller.add_rack_chain(owner).unwrap();
    controller
        .set_chain_instrument_param(track, 1, 0, 2.0)
        .unwrap();
    let chain = &controller.project().rack(owner).unwrap().chains[1];
    assert_eq!(chain.instrument.as_ref().unwrap().params[0], 2.0);
    controller
        .change_rack_chain(owner, 1, ChainChange::Keys(Zone { low: 70, high: 60 }))
        .unwrap();
    let chain = &controller.project().rack(owner).unwrap().chains[1];
    assert_eq!(chain.keys, Zone { low: 60, high: 70 });
    assert!(
        controller
            .set_chain_instrument(track, 0, Some(InstrumentKind::Drums))
            .is_err()
    );

    let drums = controller
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Drums))),
            None,
        )
        .unwrap();
    let id = controller
        .insert_chain_device(
            ChainRef::Pad(drums, 2),
            None,
            &DeviceChoice::Builtin(DeviceKind::Reverb),
        )
        .unwrap();
    let instrument = controller
        .project()
        .track(drums)
        .unwrap()
        .instrument
        .clone()
        .unwrap();
    assert_eq!(instrument.pad_chain(2)[0].id, id);
    use sounder_dsp::drums::{OUTPUT, pad_param};
    assert_eq!(instrument.params[pad_param(2, OUTPUT)], 1.0);
    controller.set_device_param(id, 0, 0.5).unwrap();
    controller.remove_device(id).unwrap();
    assert!(
        controller
            .project()
            .track(drums)
            .unwrap()
            .instrument
            .as_ref()
            .unwrap()
            .pad_chain(2)
            .is_empty()
    );
}
