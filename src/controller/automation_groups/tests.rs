use sounder_engine::{DeviceKind, TrackId};
use sounder_model::{ChainRef, RackOwner};

use super::*;
use crate::controller::{DeviceChoice, InstrumentChoice, NewTrack, offline_controller};

/// Make a controller with a track of the built-in synth.
fn synth_track() -> (Controller, TrackId) {
    let mut c = offline_controller();
    c.new_project();
    let synth = InstrumentChoice::Builtin(InstrumentKind::Synth2);
    let track = c.add_track(NewTrack::Midi(Some(synth)), None).unwrap();
    (c, track)
}

fn insert(c: &mut Controller, channel: ChannelTarget, kind: DeviceKind) -> DeviceId {
    c.insert_device(channel, None, &DeviceChoice::Builtin(kind))
        .unwrap()
}

fn param(groups: &[AutomationGroup], target: AutomationTarget) -> Option<&AutomationParam> {
    let mut params = groups.iter().flat_map(|group| &group.params);
    params.find(|param| param.target == target)
}

/// AU-1: the groups have the parts in their order, two equal devices get a
/// number, and a device in a rack chain follows its rack with its place.
#[test]
fn the_groups_have_all_parts_with_their_numbers_and_places() {
    let (mut c, track) = synth_track();
    let channel = ChannelTarget::Track(track);
    let first = insert(&mut c, channel, DeviceKind::Eq);
    let rack = insert(&mut c, channel, DeviceKind::AudioRack);
    let owner = RackOwner::Device(rack);
    if c.project().rack(owner).unwrap().chains.is_empty() {
        c.add_rack_chain(owner).unwrap();
    }
    let chain = ChainRef::Rack(rack, 0);
    let eq = DeviceChoice::Builtin(DeviceKind::Eq);
    let inner = c.insert_chain_device(chain, None, &eq).unwrap();
    c.rename_macro(owner, 1, "Dirt").unwrap();

    let groups = c.automation_groups(track);
    let parts: Vec<ChannelPart> = groups.iter().map(|g| g.part).collect();
    let devices = [first, rack, inner].map(ChannelPart::Device);
    assert_eq!(parts[..2], [ChannelPart::Mixer, ChannelPart::Instrument]);
    assert_eq!(parts[2..], devices);
    assert_eq!(groups[2].name, "EQ");
    assert_eq!(groups[4].name, "EQ 2");
    assert_eq!(groups[2].place, None);
    let place = groups[4].place.as_deref().unwrap();
    assert!(place.starts_with(&groups[3].name), "{place}");
    let dirt = param(&groups, AutomationTarget::Device(rack, 1)).unwrap();
    assert_eq!(dirt.name, "Dirt");
    // Each parameter of the list can really have a lane, with the same scale.
    for channel in [channel, ChannelTarget::Master] {
        for param in c.automation_groups(channel).iter().flat_map(|g| &g.params) {
            let info = c.target_info(channel, param.target);
            assert_eq!(info.map(|i| i.scale), Some(param.scale), "{param:?}");
        }
    }
    assert_eq!(
        c.automation_groups(ChannelTarget::Master)[0].params[3].name,
        "Crossfader"
    );
}

/// LN-1: the names for people have no ID. The second filter has its number, a
/// macro has the name of the user, and a gone target has a name too.
#[test]
fn the_names_of_targets_have_no_id() {
    let (mut c, track) = synth_track();
    let channel = ChannelTarget::Track(track);
    let owner = AutomationOwner::Track(track);
    let filter = DeviceChoice::Builtin(DeviceKind::Filter);
    let add = |c: &mut Controller| c.insert_device(channel, None, &filter).unwrap();
    let (first, second) = (add(&mut c), add(&mut c));
    let cutoff = sounder_dsp::effects::filter::CUTOFF;
    let name = |c: &Controller, id| {
        let target = AutomationTarget::Device(id, cutoff);
        c.target_info(channel, target).unwrap().name()
    };
    assert_eq!(name(&c, first), "Filter: Cutoff");
    assert_eq!(name(&c, second), "Filter 2: Cutoff");
    let label = c.target_label(channel, AutomationTarget::Volume);
    assert_eq!((label.part(), label.name()), ("Mixer", "Volume".into()));

    // The list of the search window and the single target have the same names.
    for group in c.automation_groups(channel) {
        for param in group.params {
            let single = c.target_info(channel, param.target).unwrap();
            let part = (group.part != ChannelPart::Mixer).then(|| group.name.clone());
            let label = TargetLabel {
                device: part,
                param: param.name,
            };
            assert_eq!(single.name(), label.name());
        }
    }

    let learn = LearnTarget::Device(second, cutoff);
    let name = c.project().channel_label(channel);
    let text = format!("Cutoff of Filter 2 on {owner} {name}");
    assert_eq!(c.control_name(learn), text);
    c.start_key_learn(learn);
    c.press_key("Q");
    let target = AutomationTarget::Device(second, cutoff);
    c.add_automation_lane(owner, target).unwrap();
    c.set_device_param(second, cutoff, 500.0).unwrap();
    let texts: Vec<String> = c.take_notices().into_iter().map(|n| n.text).collect();
    assert!(texts.iter().any(|t| t.contains(&text)), "{texts:?}");
    let off = "The automation of Filter 2: Cutoff on";
    assert!(texts.iter().any(|t| t.contains(off)), "{texts:?}");
    let pan = c.remove_automation_lane(owner, AutomationTarget::Pan);
    assert!(pan.unwrap_err().ends_with("has no lane for Pan."));

    c.remove_device(second).unwrap();
    let gone = c.target_label(channel, target).name();
    assert_eq!(gone, format!("Removed device: Parameter {}", cutoff + 1));
    assert_eq!(c.control_name(learn), "parameter of a removed device");
}

/// The window "Mappings" and the messages name a track, not only its number.
#[test]
fn the_names_of_mixer_controls_have_the_track_name() {
    let (mut c, track) = synth_track();
    c.rename_track(track, "Hook").unwrap();
    let ret = c.add_return("Echo");
    let hook = ChannelTarget::Track(track);
    for (control, text) in [
        (LearnTarget::Mute(hook), format!("mute of {track} Hook")),
        (LearnTarget::Volume(hook), format!("volume of {track} Hook")),
        (
            LearnTarget::Pan(ChannelTarget::Return(ret)),
            format!("pan of {ret} Echo"),
        ),
        (
            LearnTarget::Solo(ChannelTarget::Master),
            "solo of master".to_owned(),
        ),
        (
            LearnTarget::Send(track, ret),
            format!("send of track {track} Hook to {ret} Echo"),
        ),
        (
            LearnTarget::LaunchSlot(track, 2),
            format!("launch of slot 3 of track {track} Hook"),
        ),
        (
            LearnTarget::Mute(ChannelTarget::Track(TrackId(99))),
            "mute of 99".to_owned(),
        ),
    ] {
        assert_eq!(c.control_name(control), text);
    }
}

/// LN-1: a frozen track has no devices, but its original names a lane of them.
#[test]
fn the_original_of_a_frozen_track_names_its_lanes() {
    let (mut c, track) = synth_track();
    let channel = ChannelTarget::Track(track);
    let choice = DeviceChoice::Builtin(DeviceKind::Reverb);
    let reverb = c.insert_device(channel, None, &choice).unwrap();
    let mut original = c.project.track(track).unwrap().clone();
    let live = c.project.track_mut(track).unwrap();
    live.devices.clear();
    original.instrument = live.instrument.take();
    c.project.set_frozen_original(original);
    for (target, start) in [
        (AutomationTarget::Device(reverb, 0), "Reverb: "),
        (AutomationTarget::Instrument(0), "Synth"),
    ] {
        assert!(c.target_info(channel, target).is_none());
        let name = c.target_label(channel, target).name();
        assert!(name.starts_with(start), "{name}");
        assert!(!name.contains("Parameter"), "{name}");
    }
}

/// AU-1: a lane marks its parameter, at the track and at the master.
#[test]
fn a_lane_marks_its_parameter() {
    let (mut c, track) = synth_track();
    for channel in [ChannelTarget::Track(track), ChannelTarget::Master] {
        let owner = AutomationOwner::of_channel(channel);
        let volume = AutomationTarget::Volume;
        assert!(!c.has_automation_lane(channel, volume));
        c.add_automation_lane(owner, volume).unwrap();
        assert!(c.has_automation_lane(channel, volume));
        let groups = c.automation_groups(channel);
        assert!(param(&groups, volume).unwrap().has_lane);
        assert!(!param(&groups, AutomationTarget::Pan).unwrap().has_lane);
    }
}

/// AU-1: only a move of the user on this channel counts as "last moved".
#[test]
fn the_last_moved_parameter_is_from_the_user() {
    let (mut c, track) = synth_track();
    let channel = ChannelTarget::Track(track);
    assert_eq!(c.last_moved(channel), None);
    c.set_instrument_param(track, 0, 0.5).unwrap();
    let first = Some(AutomationTarget::Instrument(0));
    assert_eq!(c.last_moved(channel), first);
    assert_eq!(c.last_moved(ChannelTarget::Master), None);
    c.set_channel(channel, sounder_engine::ChannelParam::Mute(true))
        .unwrap();
    assert_eq!(c.last_moved(channel), first, "a mute does not count");
    c.agents.set_editing(true);
    c.set_instrument_param(track, 1, 0.5).unwrap();
    c.agents.set_editing(false);
    assert_eq!(c.last_moved(channel), first, "an agent does not count");
    let eq = insert(&mut c, channel, DeviceKind::Eq);
    c.set_device_param(eq, 0, 200.0).unwrap();
    assert_eq!(c.last_moved(channel), Some(AutomationTarget::Device(eq, 0)));
    c.remove_device(eq).unwrap();
    assert_eq!(c.last_moved(channel), None, "the device is gone");
    c.set_instrument_param(track, 0, 0.6).unwrap();
    c.new_project();
    assert_eq!(c.last_moved(channel), None, "a new project");
}

/// AU-4: a control gives its lane or the reason why it has none.
#[test]
fn a_control_gives_its_lane_or_the_reason() {
    let (mut c, track) = synth_track();
    let channel = ChannelTarget::Track(track);
    let place = c.automation_place(LearnTarget::Instrument(track, 0));
    assert_eq!(place, Some(Ok((channel, AutomationTarget::Instrument(0)))));
    assert_eq!(c.automation_place(LearnTarget::SceneUp), None);

    let mut latency = 0;
    for kind in DeviceKind::ALL {
        let changes = (0..sounder_engine::device_params(kind).len())
            .find(|index| param_changes_latency(kind, *index));
        let Some(index) = changes else { continue };
        let id = insert(&mut c, channel, kind);
        let reason = c.automation_place(LearnTarget::Device(id, index));
        assert!(reason.unwrap().unwrap_err().contains("latency"), "{kind:?}");
        let target = AutomationTarget::Device(id, index);
        assert!(param(&c.automation_groups(track), target).is_none());
        latency += 1;
    }
    assert!(latency > 0);

    let drums = InstrumentChoice::Builtin(InstrumentKind::Drums);
    let drums = c.add_track(NewTrack::Midi(Some(drums)), None).unwrap();
    let filter = DeviceChoice::Builtin(DeviceKind::Filter);
    let pad = c
        .insert_chain_device(ChainRef::Pad(drums, 0), None, &filter)
        .unwrap();
    let reason = c.automation_place(LearnTarget::Device(pad, 0));
    assert!(reason.unwrap().unwrap_err().contains("drum pad"));
    let groups = c.automation_groups(drums);
    assert!(groups.iter().all(|g| g.part != ChannelPart::Device(pad)));
    assert!(groups[1].params.iter().any(|p| p.section == "Pad 12"));
}

#[test]
fn the_section_of_a_pad_is_its_number() {
    assert_eq!(pad_section("Pad 12 Tune"), "Pad 12");
    assert_eq!(pad_section("Pad 3"), "Pad 3");
    assert_eq!(pad_section("Volume"), "");
}

/// AU-1: a plugin shows its favorites, else its first continuous parameters.
#[test]
fn the_usual_parameters_of_a_plugin_are_its_favorites() {
    let param = |id: u32, steps: &[&str]| sounder_model::PluginParam {
        id,
        name: format!("P{id}"),
        min: 0.0,
        max: 1.0,
        default: 0.0,
        stepped: !steps.is_empty(),
        steps: steps.iter().map(|s| (*s).to_owned()).collect(),
        unit: String::new(),
        module: String::new(),
    };
    let mut plugin = PluginRef {
        id: "org.example.test".into(),
        name: "Test".into(),
        vendor: String::new(),
        version: String::new(),
        params: vec![
            param(0, &["Off", "On"]),
            param(1, &[]),
            param(2, &[]),
            param(3, &[]),
            param(4, &[]),
        ],
        state: None,
        favorites: Vec::new(),
        isolated: false,
        format: Default::default(),
    };
    let indices = |plugin: &PluginRef| -> Vec<usize> {
        let marks = usual_marks(sounder_engine::plugin_params(plugin), &[], Some(plugin));
        marks.iter().map(|(index, _)| *index).collect()
    };
    assert_eq!(indices(&plugin), [1, 2, 3]);
    plugin.favorites = vec![4, 0];
    let mut favorites = indices(&plugin);
    favorites.sort_unstable();
    assert_eq!(favorites, [0, 4]);
}

/// RP-3: the list has no parameters of bands that do not run and of points
/// that the EQ does not have. A parameter with a control stays, and a
/// control on the number of bands keeps all bands.
#[test]
fn parts_that_are_not_there_are_not_in_the_list() {
    use sounder_dsp::effects::{distortion, eq};
    let (mut c, track) = synth_track();
    let channel = ChannelTarget::Track(track);
    let id = insert(&mut c, channel, DeviceKind::Distortion);
    let lfo = insert(&mut c, channel, DeviceKind::Lfo);
    let shown = |c: &Controller, id: DeviceId, index: usize| {
        param(
            &c.automation_groups(track),
            AutomationTarget::Device(id, index),
        )
        .is_some()
    };
    let all = distortion::PARAMS.len();
    let count = |c: &Controller| (0..all).filter(|index| shown(c, id, *index)).count();
    let band = distortion::BAND[0].all().len();
    assert_eq!(count(&c), all - 2 * (band + 1));
    assert!(shown(&c, id, distortion::BAND[1].drive));
    assert!(shown(&c, id, distortion::COUNT));
    assert!(!shown(&c, id, distortion::BAND[2].drive));
    let offered = |c: &Controller, index| {
        let groups = c.modulation_groups(lfo);
        param(&groups, AutomationTarget::Device(id, index)).is_some()
    };
    assert!(offered(&c, distortion::BAND[1].drive));
    assert!(!offered(&c, distortion::BAND[2].drive), "the modulators");

    // A lane and a MIDI controller keep their parameter in the list.
    let owner = AutomationOwner::of_channel(channel);
    let drive = AutomationTarget::Device(id, distortion::BAND[2].drive);
    c.add_automation_lane(owner, drive).unwrap();
    c.learn.map.push((
        sounder_model::MidiSource::Control(0, 20),
        LearnTarget::Device(id, distortion::BAND[3].mix),
    ));
    assert!(shown(&c, id, distortion::BAND[2].drive));
    assert!(shown(&c, id, distortion::BAND[3].mix));
    assert_eq!(count(&c), all - 2 * (band + 1) + 2);
    // The bands of the panel follow.
    c.set_device_param(id, distortion::COUNT, 2.0).unwrap();
    assert_eq!(count(&c), all - (band + 1) + 1);
    c.set_device_param(id, distortion::COUNT, 0.0).unwrap();
    assert_eq!(count(&c), all - 3 * (band + 1) + 2);
    // A lane can add bands while the song plays.
    let bands = AutomationTarget::Device(id, distortion::COUNT);
    c.add_automation_lane(owner, bands).unwrap();
    assert_eq!(count(&c), all);

    c.set_eq_start_points(3);
    let id = insert(&mut c, channel, DeviceKind::Eq);
    assert!(shown(&c, id, eq::POINT[2].gain));
    assert!(!shown(&c, id, eq::POINT[3].gain));
    assert!(!shown(&c, id, eq::POINT[3].state));
    let point = c.add_eq_point(id, 500.0, 0.0).unwrap();
    assert!(shown(&c, id, eq::POINT[point].gain));
}

/// RP-3: a macro keeps its parameter in the list and still moves it.
#[test]
fn a_macro_on_a_band_that_does_not_run_stays() {
    use sounder_dsp::effects::distortion::BAND;
    let (mut c, track) = synth_track();
    let rack = insert(&mut c, ChannelTarget::Track(track), DeviceKind::AudioRack);
    let owner = RackOwner::Device(rack);
    if c.project().rack(owner).unwrap().chains.is_empty() {
        c.add_rack_chain(owner).unwrap();
    }
    let choice = DeviceChoice::Builtin(DeviceKind::Distortion);
    let id = c
        .insert_chain_device(ChainRef::Rack(rack, 0), None, &choice)
        .unwrap();
    let target = AutomationTarget::Device(id, BAND[3].shape);
    assert!(param(&c.automation_groups(track), target).is_none());
    let source = sounder_model::MacroTarget::Device(id, BAND[3].shape);
    c.map_macro(owner, 0, source).unwrap();
    assert!(param(&c.automation_groups(track), target).is_some());
    c.set_device_param(rack, 0, 1.0).unwrap();
    let params = &c.project().device(id).unwrap().params;
    assert_eq!(params[BAND[3].shape], 1.0);
}
