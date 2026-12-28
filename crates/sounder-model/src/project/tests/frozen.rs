//! The originals of the frozen tracks follow the changes of the project.

use super::*;
use crate::project::{MidiInputRoute, Monitor};
use crate::routing::{AudioInput, Sidechain, Tap};

/// Make a project with the scenes "one" and "two" and a frozen track that has a clip in each.
fn frozen_project() -> (Project, TrackId) {
    let mut project = Project::new();
    let track = project.add_track("Keys");
    for name in ["one", "two"] {
        let scene = project.add_scene(name);
        project.set_slot(track, scene, Some(slot(name)));
    }
    let original = project.track(track).unwrap().clone();
    project.set_frozen_original(original);
    (project, track)
}

/// Give the clip names of a track.
fn names(track: &TrackModel) -> Vec<&str> {
    (track.slots.iter())
        .map(|slot| slot.as_ref().map_or("-", |s| s.name.as_str()))
        .collect()
}

/// Check the clips of the frozen track and of its original.
fn check(project: &Project, track: TrackId, wish: &[&str]) {
    assert_eq!(names(project.track(track).unwrap()), wish);
    assert_eq!(names(project.frozen_original(track).unwrap()), wish);
}

#[test]
fn the_original_of_a_frozen_track_follows_each_change_of_the_scenes() {
    let (mut project, track) = frozen_project();
    project.insert_scene(0, SceneModel::new("top"));
    check(&project, track, &["-", "one", "two"]);
    project.move_scene(0, 2);
    check(&project, track, &["one", "two", "-"]);
    project.duplicate_scene(1);
    check(&project, track, &["one", "two", "two", "-"]);
    project.remove_scene(0);
    check(&project, track, &["two", "two", "-"]);
    project.add_scene("end");
    check(&project, track, &["two", "two", "-", "-"]);
    project.copy_slot(track, 0, 3);
    check(&project, track, &["two", "two", "-", "two"]);
}

#[test]
fn a_duplicate_of_the_last_scene_after_an_unfreeze_does_not_stop_the_program() {
    let (mut project, track) = frozen_project();
    project.insert_scene(0, SceneModel::new("top"));
    let original = project.take_frozen_original(track).unwrap();
    project.replace_track(original);
    assert_eq!(project.duplicate_scene(2), Some(3));
    assert_eq!(
        names(project.track(track).unwrap()),
        ["-", "one", "two", "two"]
    );
}

#[test]
fn a_removed_track_is_no_source_of_another_track_or_original() {
    let mut project = Project::new();
    let source = project.add_midi_track("Source", None);
    let player = project.add_midi_track("Player", None);
    let other = project.add_midi_track("Other", None);
    project.set_midi_input_track(player, Some(source)).unwrap();
    project.track_mut(player).unwrap().monitor = Monitor::In;
    let kept = MidiInputRoute {
        channel: Some(3),
        ..MidiInputRoute::default()
    };
    project.track_mut(other).unwrap().midi_input = kept.clone();
    let mut original = project.track(player).unwrap().clone();
    original.routing.audio_input = Some(AudioInput {
        track: source,
        tap: Tap::PreFx,
    });
    let mut device = super::super::devices::new_device(DeviceId(9), DeviceKind::Compressor, vec![]);
    device.sidechain = Some(Sidechain {
        track: source,
        tap: Tap::PreFx,
    });
    original.devices.push(device);
    project.set_frozen_original(original);
    let gone = project.track(source).unwrap().clone();
    project.set_frozen_original(gone);

    project.remove_track(source);
    let input = |track: &TrackModel| track.midi_input.clone();
    assert_eq!(
        input(project.track(player).unwrap()),
        MidiInputRoute::default()
    );
    assert_eq!(project.track(player).unwrap().monitor, Monitor::In);
    assert_eq!(input(project.track(other).unwrap()), kept);
    let original = project.frozen_original(player).unwrap();
    assert_eq!(input(original), MidiInputRoute::default());
    assert_eq!(original.routing.audio_input, None);
    assert_eq!(original.devices[0].sidechain, None);
    assert!(project.frozen_original(source).is_none());
}

#[test]
fn a_move_that_keeps_the_place_of_a_device_is_known_before() {
    let mut project = Project::new();
    let track = ChannelTarget::Track(project.add_midi_track("Keys", None));
    let mut add = |kind| project.add_device(track, kind, Vec::new()).unwrap();
    let [arp, eq, delay] =
        [DeviceKind::Arpeggiator, DeviceKind::Eq, DeviceKind::Delay].map(&mut add);
    for device in [arp, eq, delay] {
        for position in 0..5 {
            let keeps = project.move_device_keeps(device, position).unwrap();
            let mut moved = project.clone();
            moved.move_device(device, position);
            let order = |project: &Project| -> Vec<DeviceId> {
                project
                    .devices(track)
                    .unwrap()
                    .iter()
                    .map(|d| d.id)
                    .collect()
            };
            assert_eq!(
                keeps,
                order(&moved) == order(&project),
                "{device} to {position}"
            );
        }
    }
    assert_eq!(project.move_device_keeps(DeviceId(99), 0), None);
}
