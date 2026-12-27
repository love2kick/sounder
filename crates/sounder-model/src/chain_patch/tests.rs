//! Tests of the Sounder Patch in a rack chain in the project model.

use std::sync::Arc;

use sounder_core::buffer::AudioBuffer;

use super::*;
use crate::project_file::{FORMAT_VERSION, ProjectFile, TransportFile};
use crate::rack::{RackChain, RackModel};
use crate::{ChannelTarget, DeviceKind, ModulationTarget, RackOwner};

/// Give the transport of a test file.
fn transport() -> TransportFile {
    TransportFile {
        tempo: 120.0,
        numerator: 4,
        denominator: 4,
        loop_start: 0.0,
        loop_end: 3_840.0,
        loop_enabled: false,
        metronome: false,
        launch_quantization: crate::Quantization::Bar,
    }
}

/// Give a chain instrument that is the patch `id` with a sample in slot 1.
fn patch(id: u32) -> ChainInstrument {
    ChainInstrument {
        kind: InstrumentKind::Patch,
        params: vec![0.25; 16],
        plugin: None,
        id: Some(DeviceId(id)),
        sample: None,
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: Some(Box::new(sounder_patch::factory::subtractive())),
        patch_samples: vec![None, Some(2)],
        compare: None,
    }
}

/// Give a project with a rack track whose only chain has the patch 50, a lane
/// of the patch and an LFO on the track that moves the patch.
fn project() -> (Project, TrackId) {
    let mut project = Project::new();
    let mut chain = RackChain::new("Patch");
    chain.instrument = Some(patch(50));
    let track = project.add_midi_track(
        "rack",
        Some(InstrumentModel {
            kind: InstrumentKind::Rack,
            params: vec![0.0; 10],
            samples: Vec::new(),
            plugin: None,
            rack: Some(Box::new(RackModel {
                chains: vec![chain],
                ..RackModel::default()
            })),
            pad_chains: Vec::new(),
            zones: Vec::new(),
            mods: Default::default(),
            waves: Default::default(),
            route: Default::default(),
            patch: None,
            compare: None,
        }),
    );
    let lfo = project
        .add_device(ChannelTarget::Track(track), DeviceKind::Lfo, vec![])
        .unwrap();
    let target = AutomationTarget::Device(DeviceId(50), 3);
    project.device_mut(lfo).unwrap().modulation = vec![ModulationTarget::new(target, 0.5)];
    let model = project.track_mut(track).unwrap();
    model.automation.push(AutomationLane::new(target));
    (project, track)
}

/// Give the ID of the patch in the first chain of a track.
fn id_of(project: &Project, track: TrackId) -> DeviceId {
    let rack = project.rack(RackOwner::Instrument(track)).unwrap();
    rack.chain_patch_id(0).unwrap()
}

#[test]
fn a_chain_patch_is_found_by_its_id() {
    let (mut project, track) = project();
    let id = DeviceId(50);
    assert!(project.chain_patch(id).unwrap().is_patch());
    assert!(project.chain_patch(DeviceId(51)).is_none());
    assert_eq!(project.chain_patch_track(id), Some(track));
    assert_eq!(
        project.device_channel(id),
        Some(ChannelTarget::Track(track))
    );
    assert!(project.track(track).unwrap().chain_patch(id).is_some());
    // A plugin in a chain has an ID too, but it is not a patch.
    project.chain_patch_mut(id).unwrap().kind = InstrumentKind::Plugin;
    assert!(project.chain_patch(id).is_none());
}

#[test]
fn the_sample_slots_name_samples_of_the_track_instrument() {
    let (mut project, track) = project();
    let id = DeviceId(50);
    let buffer = Arc::new(AudioBuffer::new(48_000, vec![vec![0.5; 8]]));
    let instrument = project.track_mut(track).unwrap().instrument.as_mut();
    let instrument = instrument.unwrap();
    // Index 2 is in slot 1 and index 0 has audio: 1 is the first free index.
    instrument.set_sample(0, Some(SamplerSample::new(Arc::clone(&buffer), None)));
    instrument.set_sample(2, Some(SamplerSample::new(buffer, None)));
    assert_eq!(instrument.free_sample(), 1);
    assert!(project.chain_patch_sample(id, 1).is_some());
    assert!(project.chain_patch_sample(id, 0).is_none());
    let patch = project.chain_patch_mut(id).unwrap();
    patch.set_patch_sample(7, Some(1));
    assert_eq!(patch.used_samples().collect::<Vec<_>>(), [2, 1]);
    patch.set_patch_sample(7, None);
    assert_eq!(patch.patch_samples, [None, Some(2)]);
}

#[test]
fn the_lanes_and_the_modulators_follow_the_patch_into_a_copy() {
    let (mut project, track) = project();
    let copy = project.duplicate_track(track).unwrap();
    let id = id_of(&project, copy);
    assert_ne!(id, DeviceId(50));
    let target = AutomationTarget::Device(id, 3);
    let model = project.track(copy).unwrap();
    assert_eq!(model.automation[0].target, target);
    assert_eq!(model.devices[0].modulation[0].target, target);
    // The original keeps its ID.
    assert_eq!(id_of(&project, track), DeviceId(50));
    // A copy of the instrument gets one more ID.
    let instrument = project.instrument_copy(track).unwrap();
    let new = instrument.rack.unwrap().chain_patch_id(0).unwrap();
    assert!(new != id && new != DeviceId(50));
}

#[test]
fn another_rack_removes_the_lanes_of_the_patch() {
    let (mut project, track) = project();
    let owner = RackOwner::Instrument(track);
    let rack = project.rack(owner).unwrap().clone();
    assert!(project.replace_rack(owner, rack));
    assert_ne!(id_of(&project, track), DeviceId(50));
    assert!(project.track(track).unwrap().automation.is_empty());
}

#[test]
fn a_chain_patch_round_trips_and_an_old_chain_has_none() {
    let (project, track) = project();
    let (file, _) = ProjectFile::new(&project, transport(), None);
    let text = file.to_text().unwrap();
    let read = |text: &str| {
        let file = ProjectFile::from_text(text).unwrap();
        file.into_project(None).project
    };
    let owner = RackOwner::Instrument(track);
    assert_eq!(read(&text).rack(owner), project.rack(owner));

    // A chain of an older file: no patch, no slots.
    let mut old = project.clone();
    let chain = old.chain_patch_mut(DeviceId(50)).unwrap();
    chain.kind = InstrumentKind::Synth;
    chain.patch = None;
    chain.patch_samples.clear();
    let (file, _) = ProjectFile::new(&old, transport(), None);
    let text = file.to_text().unwrap();
    assert!(!text.contains("patch"), "nothing new without a patch");
    let earlier = text.replace(&format!("version: {FORMAT_VERSION}"), "version: 46");
    assert_ne!(earlier, text);
    let loaded = read(&earlier);
    let chain = loaded.chain_instrument(DeviceId(50)).unwrap();
    assert_eq!((&chain.patch, chain.patch_samples.len()), (&None, 0));
}
