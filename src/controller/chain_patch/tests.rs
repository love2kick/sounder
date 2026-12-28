//! Tests of a Sounder Patch in a chain of an instrument rack.

use std::path::PathBuf;
use std::time::Duration;

use sounder_engine::{ChannelTarget, DeviceKind};
use sounder_model::{AutomationOwner, ChainRef, LearnTarget, MacroTarget};
use sounder_patch::{Patch, PatchKind};
use sounder_test_dir::TestDir;

use super::*;
use crate::browser::BrowserItem;
use crate::controller::browser::Place;
use crate::controller::{DeviceChoice, InstrumentChoice, NewTrack, offline_controller};
use crate::presets;

/// Give a controller with an instrument rack that has a Sounder Patch in its
/// second chain, the track and the ID of the patch.
fn with_patch() -> (Controller, TrackId, DeviceId) {
    let mut c = offline_controller();
    let rack = NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Rack)));
    let track = c.add_track(rack, None).unwrap();
    c.add_rack_chain(RackOwner::Instrument(track)).unwrap();
    c.set_chain_instrument(track, 1, Some(InstrumentKind::Patch))
        .unwrap();
    let id = id_of(&c, track, 1).unwrap();
    (c, track, id)
}

/// Give the ID of the instrument in chain `chain` of the rack of `track`.
fn id_of(c: &Controller, track: TrackId, chain: usize) -> Option<DeviceId> {
    let rack = c.project().rack(RackOwner::Instrument(track)).unwrap();
    rack.chains[chain].instrument.as_ref().unwrap().id
}

/// Write a short WAV file with the name `name` in `folder`.
fn wav(folder: &TestDir, name: &str) -> PathBuf {
    std::fs::create_dir_all(folder).unwrap();
    let path = folder.join(name);
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&path, spec).unwrap();
    (0..4_800).for_each(|_| writer.write_sample(8_000_i16).unwrap());
    writer.finalize().unwrap();
    path
}

/// Give the factory patch that reads sample 1.
fn granular() -> Patch {
    let all = sounder_patch::factory::all();
    all.into_iter()
        .find(|p| p.kind == PatchKind::Instrument && read_slots(&p.graph)[0])
        .expect("a factory instrument reads a sample")
}

/// A chain takes a Sounder Patch, an edit of its patch is one undo step, and
/// another instrument in the chain removes what belongs to the patch.
#[test]
fn a_chain_takes_an_edited_patch_and_gives_it_back() {
    let (mut c, track, id) = with_patch();
    let owner = PatchOwner::Device(id);
    assert_eq!(c.patch_owner(Owner::Chain(id)), Some(owner));
    assert_eq!(c.device_label(id), "Sounder Patch (Chain 2)");
    let edited = Patch {
        voices: 3,
        ..granular()
    };
    c.set_patch(owner, edited.clone(), "Test patch").unwrap();
    assert_eq!(c.patch(owner).unwrap(), edited);
    c.undo().unwrap();
    assert_ne!(c.patch(owner).unwrap(), edited);
    let target = AutomationTarget::Device(id, 0);
    c.add_automation_lane(AutomationOwner::Track(track), target)
        .unwrap();
    c.set_chain_instrument(track, 1, Some(InstrumentKind::Synth))
        .unwrap();
    assert!(c.patch(owner).is_err());
    let lanes = c.project().lanes(AutomationOwner::Track(track)).unwrap();
    assert!(lanes.is_empty(), "{lanes:?}");
    c.undo().unwrap();
    assert!(c.patch(owner).is_ok());
    assert!(c.set_device_param(DeviceId(9_999), 0, 0.5).is_err());
}

/// The knobs of the patch take a value, a macro, an LFO, an automation lane and a
/// MIDI control, and the lists for people have the names of its knobs.
#[test]
fn the_knobs_take_macros_modulators_automation_and_midi() {
    let (mut c, track, id) = with_patch();
    c.set_chain_instrument_param(track, 1, 0, 0.7).unwrap();
    assert_eq!(c.device_param_values(id).unwrap()[0], 0.7);
    c.set_device_param(id, 1, 0.2).unwrap();
    assert_eq!(c.device_param_values(id).unwrap()[1], 0.2);
    assert!(c.set_device_param(id, 9_999, 0.2).is_err());
    let rack = RackOwner::Instrument(track);
    let target = MacroTarget::ChainInstrument(1, 0);
    c.map_macro(rack, 0, target).unwrap();
    assert_eq!(c.project().rack(rack).unwrap().maps.len(), 1);
    let control = LearnTarget::Device(id, 0);
    let lfo = c.add_lfo_on(control).unwrap();
    assert_eq!(c.modulations_on(control).len(), 1);
    let channel = ChannelTarget::Track(track);
    let automation = AutomationTarget::Device(id, 0);
    assert!(c.target_info(channel, automation).is_some());
    let label = c.target_label(channel, automation);
    let name = c.patch(PatchOwner::Device(id)).unwrap().knob_name(0);
    assert_eq!(label.param, name);
    let groups = c.automation_groups(channel);
    let group = groups
        .iter()
        .find(|g| g.name == "Sounder Patch (Chain 2)")
        .unwrap();
    assert_eq!(group.params[0].name, name);
    assert!(group.place.as_ref().unwrap().contains("Chain 2"));
    c.remove_device(lfo).unwrap();
    assert!(c.modulations_on(control).is_empty());
}

/// The patch takes samples in its slots next to the sample of a chain sampler,
/// from a file, a drop and a clip. "✕" and a removed chain free the sample.
#[test]
fn the_patch_has_its_own_samples() {
    let folder = TestDir::new("chain-patch-samples");
    let (first, second) = (wav(&folder, "one.wav"), wav(&folder, "two.wav"));
    let (mut c, track, id) = with_patch();
    let owner = PatchOwner::Device(id);
    let place = Place::RackChain(ChainRef::InstrumentRack(track, 1), None);
    let item = BrowserItem::Sample(second.clone());
    // The Init patch reads no sample: the drop tells it.
    assert!(c.plan_item_drop(&item, place).is_err());
    assert!(c.use_item(&item, place).is_err());
    c.set_patch(owner, granular(), "Granular").unwrap();
    c.set_chain_instrument(track, 0, Some(InstrumentKind::Sampler))
        .unwrap();
    c.load_chain_sample(track, 0, first.clone()).unwrap();
    let plan = c.plan_item_drop(&item, place).unwrap();
    assert!(plan.doing.contains("sample 1 of"), "{plan:?}");
    c.use_item(&item, place).unwrap();
    assert!(c.wait_for_imports(Duration::from_secs(20)));
    let file = |c: &Controller| c.patch_sample(owner, 0).and_then(|s| s.file.clone());
    assert_eq!(file(&c), Some(second));
    assert!(c.load_patch_sample(owner, SAMPLES, first.clone()).is_err());
    let files = |c: &Controller| {
        let instrument = c.project().track(track).unwrap().instrument.as_ref();
        instrument.unwrap().samples.iter().flatten().count()
    };
    assert_eq!(files(&c), 2);
    c.clear_patch_sample(owner, 0).unwrap();
    assert_eq!((file(&c), files(&c)), (None, 1));
    c.undo().unwrap();
    assert_eq!(files(&c), 2);
    c.remove_rack_chain(RackOwner::Instrument(track), 1)
        .unwrap();
    assert_eq!(files(&c), 1);
    // An effect patch has no samples.
    let effect = c
        .insert_device(
            ChannelTarget::Track(track),
            None,
            &DeviceChoice::Builtin(DeviceKind::Patch),
        )
        .unwrap();
    assert!(
        c.load_patch_sample(PatchOwner::Device(effect), 0, first)
            .is_err()
    );
}

/// A preset of the patch loads from a file and from the browser onto the
/// chain, A/B swaps two states and Mutate moves the knobs.
#[test]
fn presets_compare_and_mutate_work_in_a_chain() {
    let (mut c, track, id) = with_patch();
    let owner = Owner::Chain(id);
    let edited = Patch {
        voices: 5,
        ..granular()
    };
    c.set_patch(PatchOwner::Device(id), edited.clone(), "Test patch")
        .unwrap();
    c.set_device_param(id, 0, 0.9).unwrap();
    let device = c.preset_id(owner).unwrap();
    // The presets are the ones of a patch on a track.
    let patch = NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Patch)));
    let other = c.add_track(patch, None).unwrap();
    assert_eq!(c.preset_id(Owner::Instrument(other)), Some(device.clone()));
    let preset = sounder_model::PluginPreset {
        plugin_id: device.clone(),
        name: "Five".into(),
        state: Some(c.preset_state(owner).unwrap()),
        rack: None,
        tags: Vec::new(),
    };
    let root = TestDir::new("chain-patch-preset");
    let path = presets::save(&root, &preset).unwrap();
    c.set_chain_instrument(track, 0, Some(InstrumentKind::Patch))
        .unwrap();
    let first = id_of(&c, track, 0).unwrap();
    let item = BrowserItem::Preset {
        device,
        path: path.clone(),
    };
    let place = Place::RackChain(ChainRef::InstrumentRack(track, 0), None);
    assert!(c.plan_item_drop(&item, place).is_ok());
    c.use_item(&item, place).unwrap();
    let place = Place::Replace(Owner::Chain(first));
    assert!(c.plan_item_drop(&item, place).is_ok());
    assert_eq!(c.patch(PatchOwner::Device(first)).unwrap().voices, 5);
    assert_eq!(c.device_param_values(first).unwrap()[0], 0.9);
    assert_eq!(c.preset_name(Owner::Chain(first)), Some("Five"));
    // B starts as a copy of A.
    c.compare_select(owner, true).unwrap();
    c.set_device_param(id, 0, 0.1).unwrap();
    c.compare_select(owner, false).unwrap();
    assert_eq!(c.device_param_values(id).unwrap()[0], 0.9);
    let before = c.device_param_values(id).unwrap().to_vec();
    assert!(c.mutate(owner, 0.5, 7).unwrap() > 0);
    assert_ne!(c.device_param_values(id).unwrap(), before);
    c.undo().unwrap();
    assert_eq!(c.device_param_values(id).unwrap(), before);
}

/// The copies of a rack have a patch with its own ID: an edit of one does not
/// change the other.
#[test]
fn copies_of_the_rack_have_patches_of_their_own() {
    let (mut c, track, id) = with_patch();
    let copy = c.duplicate_track(track).unwrap();
    let other = c
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth))),
            None,
        )
        .unwrap();
    c.copy_instrument(track, other).unwrap();
    let mut ids = vec![id];
    ids.extend([copy, other].map(|t| id_of(&c, t, 1).unwrap()));
    ids.sort_unstable_by_key(|id| id.0);
    ids.dedup();
    assert_eq!(ids.len(), 3);
    let second = id_of(&c, copy, 1).unwrap();
    c.set_patch(PatchOwner::Device(second), granular(), "Granular")
        .unwrap();
    assert_ne!(
        c.patch(PatchOwner::Device(id)).unwrap(),
        c.patch(PatchOwner::Device(second)).unwrap()
    );
}

/// A saved project opens with the patch, its values and its sample file.
#[test]
fn a_saved_project_keeps_the_patch_and_its_sample() {
    let folder = TestDir::new("chain-patch-save");
    let sample = wav(&folder, "grain.wav");
    let (mut c, track, id) = with_patch();
    let owner = PatchOwner::Device(id);
    c.set_patch(owner, granular(), "Granular").unwrap();
    c.set_device_param(id, 2, 0.35).unwrap();
    c.load_patch_sample(owner, 0, sample.clone()).unwrap();
    assert!(c.wait_for_imports(Duration::from_secs(20)));
    let path = c.save_project(Some(folder.join("rack.sounder"))).unwrap();
    let mut opened = offline_controller();
    opened.open_project(&path).unwrap();
    opened.start_waiting_imports(48_000);
    assert!(opened.wait_for_imports(Duration::from_secs(20)));
    let id = id_of(&opened, track, 1).unwrap();
    let owner = PatchOwner::Device(id);
    assert_eq!(opened.patch(owner).unwrap(), granular());
    assert_eq!(opened.device_param_values(id).unwrap()[2], 0.35);
    let loaded = opened.patch_sample(owner, 0).unwrap();
    assert_eq!(loaded.file.as_deref(), Some(sample.as_path()));
    assert_eq!(loaded.buffer.frames(), 4_800);
}
