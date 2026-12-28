use super::*;
use crate::automation::{AutomationLane, AutomationOwner, AutomationTarget};
use crate::device::{DeviceId, DeviceKind};
use crate::session::SlotModel;
use crate::timeline::{ClipId, TimelineClip, TimelineContent};
use sounder_core::time::TempoTimeline;

mod frozen;

#[test]
fn a_channel_label_is_the_name_without_a_number() {
    let mut project = Project::new();
    let bass = project.add_track("Bass");
    let reverb = project.add_return("Reverb");
    assert_eq!(project.channel_label(ChannelTarget::Track(bass)), "Bass");
    assert_eq!(
        project.channel_label(ChannelTarget::Return(reverb)),
        "Reverb"
    );
    assert_eq!(project.channel_label(ChannelTarget::Master), "Master");
    project.remove_track(bass);
    assert_eq!(project.channel_label(ChannelTarget::Track(bass)), "");
}

#[test]
fn ids_increase_and_are_not_used_again() {
    let mut project = Project::new();
    let a = project.add_track("a");
    let b = project.add_track("b");
    project.remove_track(b);
    let c = project.add_track("c");
    assert_eq!((a, b, c), (TrackId(1), TrackId(2), TrackId(3)));
    assert_eq!(project.add_return("A"), ReturnId(1));
}

#[test]
fn midi_effects_stay_before_audio_effects() {
    let mut project = Project::new();
    let audio = project.add_track("audio");
    let midi = project.add_midi_track("keys", None);
    let target = ChannelTarget::Track(midi);
    let eq = project
        .add_device(target, DeviceKind::Eq, Vec::new())
        .unwrap();
    let arp = project
        .add_device(target, DeviceKind::Arpeggiator, Vec::new())
        .unwrap();
    let chord = project
        .add_device(target, DeviceKind::Chord, Vec::new())
        .unwrap();
    let order = |project: &Project| -> Vec<DeviceId> {
        project
            .devices(target)
            .unwrap()
            .iter()
            .map(|d| d.id)
            .collect()
    };
    assert_eq!(order(&project), [arp, chord, eq]);
    project.move_device(eq, 0);
    project.move_device(arp, 5);
    assert_eq!(order(&project), [chord, arp, eq]);
    assert!(
        project
            .add_device(ChannelTarget::Track(audio), DeviceKind::Chord, Vec::new())
            .is_none()
    );
    assert!(
        project
            .add_device(ChannelTarget::Master, DeviceKind::Scale, Vec::new())
            .is_none()
    );
}

fn slot(name: &str) -> SlotModel {
    use std::sync::Arc;

    use sounder_core::buffer::AudioBuffer;

    use crate::clip::{ClipParams, ClipSource};

    SlotModel {
        color: None,
        name: name.into(),
        file: None,
        clip: crate::SlotClip::Audio(
            crate::ClipModel {
                source: ClipSource::Memory(Arc::new(AudioBuffer::new(48_000, vec![vec![0.0]]))),
                sample_rate: 48_000,
                params: ClipParams::full(1, 0.0, 48_000.0),
            }
            .into(),
        ),
        mode: crate::LaunchMode::Trigger,
        envelopes: Vec::new(),
        launch: crate::ClipLaunch::default(),
        line: None,
    }
}

/// A MIDI clip without notes at `start` of `length` ticks.
fn midi_content(start: f64, length: f64) -> TimelineContent {
    TimelineContent::Midi(crate::MidiArrangementClip {
        clip: std::sync::Arc::new(crate::MidiClip::new(Vec::new(), length, false)),
        start,
        length,
        offset: 0.0,
    })
}

/// A project with an audio track with a clip and an EQ, a MIDI track, a
/// return and one scene.
fn edit_project() -> (Project, TrackId, TrackId, ClipId, DeviceId) {
    let mut project = Project::new();
    let audio = project.add_track("audio");
    let midi = project.add_midi_track("keys", None);
    project.add_return("A");
    project.add_scene("one");
    let clip = project
        .add_clip(audio, "clip", None, midi_content(0.0, 3_840.0))
        .unwrap();
    let eq = project
        .add_device(ChannelTarget::Track(audio), DeviceKind::Eq, vec![0.0])
        .unwrap();
    (project, audio, midi, clip, eq)
}

#[test]
fn each_change_gives_a_new_revision() {
    type Change = fn(&mut Project, TrackId, TrackId, ClipId, DeviceId);
    let changes: Vec<(&str, Change)> = vec![
        ("set_slot", |p, a, _, _, _| {
            p.set_slot(a, 0, Some(slot("s")));
        }),
        ("add_clip", |p, a, _, _, _| {
            p.add_clip(a, "new", None, midi_content(0.0, 960.0));
        }),
        ("change_clip", |p, _, _, clip, _| {
            p.change_clip(clip, |c| c.name = "renamed".into());
        }),
        ("set_audio_input", |p, a, m, _, _| {
            let input = crate::routing::AudioInput {
                track: m,
                tap: crate::routing::Tap::PostFx,
            };
            p.set_audio_input(a, Some(input)).unwrap();
        }),
        ("set_output", |p, a, m, _, _| {
            p.set_output(a, Some(m)).ok();
        }),
        ("set_sidechain", |p, _, m, _, eq| {
            let source = crate::routing::Sidechain {
                track: m,
                tap: crate::routing::Tap::PostFx,
            };
            p.set_sidechain(eq, Some(source)).ok();
        }),
        ("set_instrument", |p, _, m, _, _| {
            p.set_instrument(m, None);
        }),
        ("add_device", |p, a, _, _, _| {
            p.add_device(ChannelTarget::Track(a), DeviceKind::Utility, vec![0.0]);
        }),
        ("insert_device", |p, a, _, _, _| {
            let target = ChannelTarget::Track(a);
            p.insert_device(target, Some(0), DeviceKind::Utility, vec![0.0], None);
        }),
        ("insert_device_model", |p, a, _, _, eq| {
            let mut model = p.device(eq).unwrap().clone();
            model.id = DeviceId(0);
            p.insert_device_model(ChainRef::Channel(ChannelTarget::Track(a)), None, model);
        }),
        ("group_device", |p, _, _, _, eq| {
            p.group_device(eq, DeviceKind::AudioRack, Vec::new());
        }),
        ("set_send", |p, a, _, _, _| {
            let ret = p.returns()[0].id;
            p.set_send(a, ret, 0.5, false);
        }),
        ("add_group", |p, a, _, _, _| {
            p.add_group("group", 0, &[a]);
        }),
    ];
    for (name, change) in changes {
        let (mut project, audio, midi, clip, eq) = edit_project();
        let before = project.revision();
        change(&mut project, audio, midi, clip, eq);
        assert_ne!(project.revision(), before, "{name} keeps the revision");
    }
}

#[test]
fn devices_add_move_and_remove() {
    let mut project = Project::new();
    let track = project.add_track("a");
    let ret = project.add_return("A");
    let target = ChannelTarget::Track(track);
    let eq = project
        .add_device(target, DeviceKind::Eq, vec![0.0])
        .unwrap();
    let comp = project
        .add_device(target, DeviceKind::Compressor, vec![])
        .unwrap();
    let verb = project
        .add_device(ChannelTarget::Return(ret), DeviceKind::Reverb, vec![])
        .unwrap();
    let limit = project
        .add_device(ChannelTarget::Master, DeviceKind::Utility, vec![])
        .unwrap();
    assert_eq!(
        (eq, comp, verb, limit),
        (DeviceId(1), DeviceId(2), DeviceId(3), DeviceId(4))
    );
    assert!(
        project
            .add_device(ChannelTarget::Track(TrackId(9)), DeviceKind::Eq, vec![])
            .is_none()
    );

    assert_eq!(
        project.device_location(verb),
        Some((ChannelTarget::Return(ret), 0))
    );
    assert_eq!(
        project.device_location(limit),
        Some((ChannelTarget::Master, 0))
    );
    assert!(project.move_device(comp, 0));
    let order: Vec<DeviceId> = project
        .devices(target)
        .unwrap()
        .iter()
        .map(|d| d.id)
        .collect();
    assert_eq!(order, [comp, eq]);

    project.device_mut(eq).unwrap().bypass = true;
    assert!(project.device(eq).unwrap().bypass);
    assert_eq!(
        project.remove_device(eq).map(|d| d.kind),
        Some(DeviceKind::Eq)
    );
    assert!(project.device(eq).is_none());
    assert!(!project.move_device(eq, 0));
}

#[test]
fn scenes_give_each_track_a_slot() {
    let mut project = Project::new();
    let a = project.add_track("a");
    assert_eq!(project.add_scene("one"), 0);
    let b = project.add_track("b");
    assert_eq!(project.add_scene("two"), 1);
    assert_eq!(project.track(a).unwrap().slots.len(), 2);
    assert_eq!(project.track(b).unwrap().slots.len(), 2);
}

#[test]
fn set_slot_and_remove_scene() {
    let mut project = Project::new();
    let track = project.add_track("a");
    project.add_scene("one");
    project.add_scene("two");
    assert!(
        project
            .set_slot(track, 1, Some(slot("loop")))
            .unwrap()
            .is_none()
    );
    assert_eq!(project.slot(track, 1).unwrap().name, "loop");
    assert!(project.set_slot(track, 5, Some(slot("x"))).is_none());

    project.remove_scene(0).unwrap();
    assert_eq!(project.scenes().len(), 1);
    assert_eq!(project.slot(track, 0).unwrap().name, "loop");
    assert!(project.remove_scene(3).is_none());
}

#[test]
fn insert_duplicate_and_move_scenes_keep_slots_in_rows() {
    let mut project = Project::new();
    let track = project.add_track("a");
    project.add_scene("one");
    project.add_scene("two");
    project.set_slot(track, 0, Some(slot("x"))).unwrap();

    assert!(project.insert_scene(0, SceneModel::new("top")));
    assert!(!project.insert_scene(9, SceneModel::new("bad")));
    assert_eq!(project.slot(track, 1).unwrap().name, "x");
    assert!(project.slot(track, 0).is_none());

    assert_eq!(project.duplicate_scene(1), Some(2));
    assert_eq!(project.scenes()[2].name, "one");
    assert_eq!(project.slot(track, 2).unwrap().name, "x");
    assert_eq!(project.scenes().len(), 4);

    assert!(project.move_scene(0, 3));
    let names: Vec<_> = project.scenes().iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["one", "one", "two", "top"]);
    assert_eq!(project.slot(track, 0).unwrap().name, "x");
    assert!(project.slot(track, 3).is_none());
    assert!(!project.move_scene(0, 4));
    assert_eq!(project.track(track).unwrap().slots.len(), 4);
}

#[test]
fn midi_track_has_instrument() {
    let mut project = Project::new();
    let audio = project.add_track("a");
    let midi = project.add_midi_track("synth", Some(synth()));
    assert!(!project.track(audio).unwrap().is_midi());
    assert!(project.track(midi).unwrap().is_midi());
    assert!(!project.track(midi).unwrap().armed);
}

fn synth() -> crate::InstrumentModel {
    crate::InstrumentModel {
        kind: crate::InstrumentKind::Synth,
        params: vec![0.0; 3],
        samples: Vec::new(),
        plugin: None,
        rack: None,
        pad_chains: Vec::new(),
        zones: Vec::new(),
        mods: Default::default(),
        waves: Default::default(),
        route: Default::default(),
        patch: None,
        compare: None,
    }
}

#[test]
fn set_instrument_replaces_and_removes_instrument_and_its_lanes() {
    let mut project = Project::new();
    let audio = project.add_track("a");
    let midi = project.add_midi_track("m", Some(synth()));
    let track = project.track_mut(midi).unwrap();
    track.automation = vec![
        AutomationLane::new(AutomationTarget::Instrument(0)),
        AutomationLane::new(AutomationTarget::Volume),
    ];
    assert!(project.set_instrument(audio, None).is_none());
    let old = project.set_instrument(midi, None).unwrap();
    assert!(old.is_some());
    let track = project.track(midi).unwrap();
    assert!(track.is_midi() && track.instrument.is_none());
    assert_eq!(track.automation.len(), 1);
    assert_eq!(track.automation[0].target, AutomationTarget::Volume);
    assert!(matches!(
        project.set_instrument(midi, Some(synth())),
        Some(None)
    ));
}

#[test]
fn groups_tell_what_they_hold_and_what_feeds_a_track() {
    let mut project = Project::new();
    let ids: Vec<TrackId> = (0..5).map(|n| project.add_track(n.to_string())).collect();
    let [outer, inner, bus, member, free] = ids[..] else {
        unreachable!()
    };
    for group in [outer, inner] {
        project.track_mut(group).unwrap().routing.group = true;
    }
    for (id, output) in [(inner, outer), (bus, inner), (member, bus)] {
        project.set_output(id, Some(output)).unwrap();
    }
    // The block of a group ends after its tracks, the block of another track after it.
    assert_eq!(project.block_end(outer), Some(4));
    assert_eq!(project.block_end(member), Some(4));
    assert_eq!(project.block_end(bus), Some(3));
    assert_eq!(project.block_end(TrackId(99)), None);
    // The bus is no group: the group around it holds its tracks.
    assert_eq!(project.group_of(member), Some(inner));
    assert_eq!(project.group_of(inner), Some(outer));
    assert_eq!(project.group_of(outer), None);
    assert!(project.is_inside(member, outer) && !project.is_inside(free, outer));
    assert!(project.takes_signal_of(outer, member));
    assert!(!project.takes_signal_of(member, outer) && !project.takes_signal_of(free, outer));
    let input = crate::routing::AudioInput {
        track: outer,
        tap: Default::default(),
    };
    project.set_audio_input(free, Some(input)).unwrap();
    assert!(project.takes_signal_of(free, outer));
    assert!(project.set_output(free, Some(outer)).is_err());
}

#[test]
fn move_tracks_keeps_the_order_of_the_block() {
    let mut project = Project::new();
    let ids: Vec<TrackId> = (0..5).map(|n| project.add_track(n.to_string())).collect();
    let order = |project: &Project| -> Vec<usize> {
        let place = |t: &TrackModel| ids.iter().position(|id| *id == t.id).unwrap();
        project.tracks().iter().map(place).collect()
    };
    project.move_tracks(&[ids[3], ids[1]], 0);
    assert_eq!(order(&project), [1, 3, 0, 2, 4]);
    project.move_tracks(&[ids[1], ids[3]], 4);
    assert_eq!(order(&project), [0, 2, 1, 3, 4]);
    project.move_tracks(&[ids[0]], 99);
    assert_eq!(order(&project), [2, 1, 3, 4, 0]);
    // A place inside the block changes nothing.
    project.move_tracks(&[ids[1], ids[3]], 2);
    assert_eq!(order(&project), [2, 1, 3, 4, 0]);
}

#[test]
fn move_track_changes_order() {
    let mut project = Project::new();
    let a = project.add_track("a");
    let b = project.add_track("b");
    let c = project.add_track("c");
    assert!(project.move_track(c, 0));
    assert!(project.move_track(a, 99));
    let order: Vec<_> = project.tracks().iter().map(|t| t.id).collect();
    assert_eq!(order, [c, b, a]);
    assert!(!project.move_track(TrackId(9), 0));
    assert_eq!(project.track_index(b), Some(1));
}

#[test]
fn duplicate_track_gets_new_ids_and_follows_devices() {
    let mut project = Project::new();
    let a = project.add_track("a");
    project.add_track("b");
    let target = ChannelTarget::Track(a);
    let eq = project.add_device(target, DeviceKind::Eq, vec![]).unwrap();
    project.track_mut(a).unwrap().automation =
        vec![AutomationLane::new(AutomationTarget::Device(eq, 2))];
    project.track_mut(a).unwrap().armed = true;
    project.add_scene("s");
    let mut with_lane = slot("x");
    with_lane.envelopes = vec![AutomationLane::new(AutomationTarget::Device(eq, 1))];
    project.set_slot(a, 0, Some(with_lane));

    let copy = project.duplicate_track(a).unwrap();
    assert_eq!(project.track_index(copy), Some(1));
    let track = project.track(copy).unwrap();
    assert!(!track.armed);
    assert_eq!(track.name, "a 2");
    let new_eq = track.devices[0].id;
    assert_ne!(new_eq, eq);
    assert_eq!(
        track.automation[0].target,
        AutomationTarget::Device(new_eq, 2)
    );
    let envelope = &project.slot(copy, 0).unwrap().envelopes[0];
    assert_eq!(envelope.target, AutomationTarget::Device(new_eq, 1));
    // The original keeps its device.
    assert_eq!(project.device_location(eq), Some((target, 0)));
    assert!(project.duplicate_track(TrackId(9)).is_none());
}

#[test]
fn a_copy_of_a_track_gets_the_next_free_number() {
    let mut project = Project::new();
    let bass = project.add_track("Bass");
    let name = |project: &Project, id| project.track(id).unwrap().name.clone();
    let second = project.duplicate_track(bass).unwrap();
    assert_eq!(name(&project, second), "Bass 2");
    let third = project.duplicate_track(second).unwrap();
    assert_eq!(name(&project, third), "Bass 3");
    let fourth = project.duplicate_track(bass).unwrap();
    assert_eq!(name(&project, fourth), "Bass 4");
    assert_eq!(name(&project, bass), "Bass");
    // A number without a space is a part of the name.
    let drums = project.add_track("909");
    let copy = project.duplicate_track(drums).unwrap();
    assert_eq!(name(&project, copy), "909 2");
}

#[test]
fn a_duplicated_track_keeps_its_modulation_on_its_own_devices() {
    let mut project = Project::new();
    let a = project.add_track("a");
    let target = ChannelTarget::Track(a);
    let filter = project
        .add_device(target, DeviceKind::Filter, vec![])
        .unwrap();
    let lfo = project.add_device(target, DeviceKind::Lfo, vec![]).unwrap();
    project
        .set_modulation(lfo, AutomationTarget::Device(filter, 0), Some(0.5))
        .unwrap();
    project
        .set_modulation(lfo, AutomationTarget::Volume, Some(0.2))
        .unwrap();

    let copy = project.duplicate_track(a).unwrap();
    let track = project.track(copy).unwrap();
    let (new_filter, new_lfo) = (&track.devices[0], &track.devices[1]);
    let targets: Vec<_> = new_lfo.modulation.iter().map(|m| m.target).collect();
    assert_eq!(
        targets,
        [
            AutomationTarget::Device(new_filter.id, 0),
            AutomationTarget::Volume
        ]
    );
    // The original still moves its own filter.
    let original = &project.track(a).unwrap().devices[1].modulation[0];
    assert_eq!(original.target, AutomationTarget::Device(filter, 0));
}

#[test]
fn a_duplicated_track_keeps_its_modulation_on_a_device_in_a_rack() {
    let mut project = Project::new();
    let a = project.add_track("a");
    let target = ChannelTarget::Track(a);
    let filter = project
        .add_device(target, DeviceKind::Filter, vec![])
        .unwrap();
    project
        .group_device(filter, DeviceKind::AudioRack, vec![])
        .unwrap();
    let lfo = project.add_device(target, DeviceKind::Lfo, vec![]).unwrap();
    project
        .set_modulation(lfo, AutomationTarget::Device(filter, 0), Some(0.5))
        .unwrap();

    let copy = project.duplicate_track(a).unwrap();
    let track = project.track(copy).unwrap();
    let rack = track.devices[0].rack.as_ref().unwrap();
    let new_filter = rack.chains[0].devices[0].id;
    assert_ne!(new_filter, filter);
    assert_eq!(
        track.devices[1].modulation[0].target,
        AutomationTarget::Device(new_filter, 0)
    );
}

#[test]
fn insert_device_at_position() {
    let mut project = Project::new();
    let target = ChannelTarget::Track(project.add_track("a"));
    let a = project.add_device(target, DeviceKind::Eq, vec![]).unwrap();
    let b = project
        .insert_device(target, Some(0), DeviceKind::Delay, vec![], None)
        .unwrap();
    let c = project
        .insert_device(target, None, DeviceKind::Reverb, vec![], None)
        .unwrap();
    let order: Vec<_> = project
        .devices(target)
        .unwrap()
        .iter()
        .map(|d| d.id)
        .collect();
    assert_eq!(order, [b, a, c]);
    assert!(
        project
            .insert_device(
                ChannelTarget::Track(TrackId(9)),
                None,
                DeviceKind::Eq,
                vec![],
                None
            )
            .is_none()
    );
}

#[test]
fn slot_clip_loop_flag() {
    use std::sync::Arc;

    let mut clip = crate::SlotClip::Midi(Arc::new(crate::MidiClip::new(Vec::new(), 960.0, false)));
    assert!(!clip.looped());
    clip.set_looped(true);
    assert!(clip.looped());
    assert!(clip.audio().is_none());
    assert!(clip.midi().is_some());
}

#[test]
fn set_send_adds_or_changes_send() {
    let mut project = Project::new();
    let track = project.add_track("a");
    let ret = project.add_return("A");
    project.set_send(track, ret, 0.5, false).unwrap();
    project.set_send(track, ret, 0.25, true).unwrap();
    let sends = &project.track(track).unwrap().sends;
    assert_eq!(sends.len(), 1);
    assert_eq!((sends[0].level, sends[0].pre_fader), (0.25, true));
}

#[test]
fn send_to_missing_return_is_rejected() {
    let mut project = Project::new();
    let track = project.add_track("a");
    assert!(project.set_send(track, ReturnId(9), 1.0, false).is_none());
}

#[test]
fn remove_return_removes_sends() {
    let mut project = Project::new();
    let track = project.add_track("a");
    let ret = project.add_return("A");
    project.set_send(track, ret, 0.5, false);
    project.remove_return(ret).unwrap();
    assert!(project.track(track).unwrap().sends.is_empty());
    assert!(!project.has_channel(ChannelTarget::Return(ret)));
}

fn audio_content(frames: usize, start: f64) -> TimelineContent {
    use std::sync::Arc;

    use sounder_core::buffer::AudioBuffer;

    use crate::clip::{ClipParams, ClipSource};

    TimelineContent::Audio(crate::AudioTimelineClip::new(crate::ClipModel {
        source: ClipSource::Memory(Arc::new(AudioBuffer::new(48_000, vec![vec![0.0; frames]]))),
        sample_rate: 48_000,
        params: ClipParams {
            fade_in: 0,
            fade_out: 0,
            ..ClipParams::full(frames as u64, start, 48_000.0)
        },
    }))
}

#[test]
fn clips_get_ids_and_stay_sorted() {
    let mut project = Project::new();
    let track = project.add_track("a");
    let late = project
        .add_clip(track, "late", None, audio_content(100, 960.0))
        .unwrap();
    let early = project
        .add_clip(track, "early", None, audio_content(100, 0.0))
        .unwrap();
    assert_eq!((late, early), (ClipId(1), ClipId(2)));
    let order: Vec<ClipId> = project
        .track(track)
        .unwrap()
        .clips
        .iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(order, [early, late]);
    project
        .change_clip(early, |clip| clip.set_start(2_000.0))
        .unwrap();
    let order: Vec<ClipId> = project
        .track(track)
        .unwrap()
        .clips
        .iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(order, [late, early]);
    assert_eq!(project.clip(late).unwrap().0, track);
    assert!(
        project
            .add_clip(TrackId(9), "x", None, audio_content(1, 0.0))
            .is_none()
    );
}

#[test]
fn inserted_clip_raises_next_id() {
    let mut project = Project::new();
    let track = project.add_track("a");
    let mut clip = TimelineClip {
        color: None,
        id: ClipId(10),
        name: "x".into(),
        file: None,
        content: audio_content(10, 0.0),
        envelopes: Vec::new(),
    };
    assert!(project.insert_clip(track, clip.clone()));
    assert!(!project.insert_clip(track, clip.clone()));
    clip.id = project.new_clip_id();
    assert_eq!(clip.id, ClipId(11));
}

#[test]
fn clear_range_cuts_clips() {
    let map = TempoTimeline::constant(48_000.0, 120.0, TimeSignature::default());
    // At 120 BPM, 48000 frames are 1920 ticks.
    let mut project = Project::new();
    let track = project.add_track("a");
    let long = project
        .add_clip(track, "long", None, audio_content(48_000, 0.0))
        .unwrap();
    let inside = project
        .add_clip(track, "in", None, audio_content(2_500, 800.0))
        .unwrap();
    project.clear_range(track, 500.0, 1_000.0, &map);
    assert!(project.clip(inside).is_none());
    let clips = &project.track(track).unwrap().clips;
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[0].id, long);
    assert_eq!(clips[0].end(120.0), 500.0);
    assert_eq!(clips[1].start(), 1_000.0);
    assert_eq!(clips[1].end(120.0), 1_920.0);
}

#[test]
fn clear_range_leaves_no_stub() {
    let map = TempoTimeline::constant(48_000.0, 120.0, TimeSignature::default());
    // D40: a part shorter than MIN_CLIP_TICKS grew to 60 ticks inside the range.
    let mut project = Project::new();
    let track = project.add_track("a");
    // 96000 frames at 120 BPM are 3840 ticks.
    project
        .add_clip(track, "a", None, audio_content(96_000, 0.0))
        .unwrap();
    project.clear_range(track, 30.0, 3_000.0, &map);
    let clips = &project.track(track).unwrap().clips;
    let parts: Vec<(f64, f64)> = clips.iter().map(|c| (c.start(), c.end(120.0))).collect();
    assert_eq!(parts, [(3_000.0, 3_840.0)]);
    project.clear_range(track, 3_000.0, 3_800.0, &map);
    assert!(project.track(track).unwrap().clips.is_empty());
}

#[test]
fn remove_clip_gives_track() {
    let mut project = Project::new();
    let track = project.add_track("a");
    let id = project
        .add_clip(track, "a", None, audio_content(10, 0.0))
        .unwrap();
    assert_eq!(
        project.remove_clip(id).map(|(t, c)| (t, c.id)),
        Some((track, id))
    );
    assert!(project.remove_clip(id).is_none());
}

#[test]
fn channel_mut_finds_each_kind() {
    let mut project = Project::new();
    let track = project.add_track("a");
    let ret = project.add_return("A");
    project
        .channel_mut(ChannelTarget::Track(track))
        .unwrap()
        .mute = true;
    project.channel_mut(ChannelTarget::Return(ret)).unwrap().pan = -1.0;
    project.channel_mut(ChannelTarget::Master).unwrap().volume = 0.5;
    assert!(project.track(track).unwrap().channel.mute);
    assert_eq!(project.return_track(ret).unwrap().channel.pan, -1.0);
    assert_eq!(project.master().volume, 0.5);
    assert!(
        project
            .channel_mut(ChannelTarget::Track(TrackId(9)))
            .is_none()
    );
}

#[test]
fn removed_device_and_return_take_their_lanes() {
    use crate::automation::{AutomationLane, AutomationTarget};

    let mut project = Project::new();
    let track = project.add_track("a");
    let ret = project.add_return("FX");
    let device = project
        .add_device(ChannelTarget::Track(track), DeviceKind::Eq, vec![0.0])
        .unwrap();
    project.track_mut(track).unwrap().automation = vec![
        AutomationLane::new(AutomationTarget::Volume),
        AutomationLane::new(AutomationTarget::Device(device, 0)),
        AutomationLane::new(AutomationTarget::Send(ret)),
    ];
    project.remove_device(device);
    project.remove_return(ret);
    let lanes = project.lanes(AutomationOwner::Track(track)).unwrap();
    assert_eq!(lanes.len(), 1);
    assert_eq!(lanes[0].target, AutomationTarget::Volume);
}
