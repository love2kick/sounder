use sounder_engine::TrackId;
use sounder_model::AutomationOwner;

use super::*;
use crate::controller::{NewTrack, offline_controller};

#[test]
fn insert_and_replace_keep_positions_and_undo() {
    let mut controller = offline_controller();
    let track = controller.add_track(NewTrack::Audio, None).unwrap();
    let target = ChannelTarget::Track(track);
    let builtin = |kind| DeviceChoice::Builtin(kind);
    let eq = controller
        .insert_device(target, None, &builtin(DeviceKind::Eq))
        .unwrap();
    let delay = controller
        .insert_device(target, Some(0), &builtin(DeviceKind::Delay))
        .unwrap();
    controller
        .add_automation_lane(
            AutomationOwner::Track(track),
            AutomationTarget::Device(eq, 0),
        )
        .unwrap();
    let reverb = controller
        .replace_device(eq, &builtin(DeviceKind::Reverb))
        .unwrap();
    let chain: Vec<_> = controller
        .project()
        .devices(target)
        .unwrap()
        .iter()
        .map(|d| (d.id, d.kind))
        .collect();
    assert_eq!(
        chain,
        [(delay, DeviceKind::Delay), (reverb, DeviceKind::Reverb)]
    );
    assert!(
        controller
            .project()
            .track(track)
            .unwrap()
            .automation
            .is_empty()
    );

    assert_eq!(controller.undo().unwrap(), "Replace device");
    assert_eq!(
        controller.project().device(eq).unwrap().kind,
        DeviceKind::Eq
    );
    assert!(
        controller
            .replace_device(reverb, &builtin(DeviceKind::Eq))
            .is_err()
    );
    assert!(
        controller
            .insert_device(
                ChannelTarget::Track(TrackId(99)),
                None,
                &builtin(DeviceKind::Eq)
            )
            .is_err()
    );
}

#[test]
fn midi_effects_need_a_midi_track() {
    let mut controller = offline_controller();
    let audio = controller.add_track(NewTrack::Audio, None).unwrap();
    let midi = controller.add_track(NewTrack::Midi(None), None).unwrap();
    let eq = controller
        .insert_device(
            ChannelTarget::Track(audio),
            None,
            &DeviceChoice::Builtin(DeviceKind::Eq),
        )
        .unwrap();
    let undo = controller.undo_label().map(str::to_owned);
    let arp = DeviceChoice::Builtin(DeviceKind::Arpeggiator);
    assert!(
        controller
            .insert_device(ChannelTarget::Track(audio), None, &arp)
            .is_err()
    );
    assert!(
        controller
            .insert_device(ChannelTarget::Master, None, &arp)
            .is_err()
    );
    assert!(controller.replace_device(eq, &arp).is_err());
    assert!(
        controller.project().device(eq).is_some(),
        "a failed replace keeps the device"
    );
    assert_eq!(
        controller.undo_label().map(str::to_owned),
        undo,
        "no new undo step"
    );
    let target = ChannelTarget::Track(midi);
    let filter = controller
        .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::Filter))
        .unwrap();
    let chord = controller
        .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::Chord))
        .unwrap();
    let order: Vec<_> = controller
        .project()
        .devices(target)
        .unwrap()
        .iter()
        .map(|d| d.id)
        .collect();
    assert_eq!(order, [chord, filter], "the MIDI effect goes first");
}

fn chain(controller: &Controller, target: ChannelTarget) -> Vec<(DeviceId, DeviceKind)> {
    controller
        .project()
        .devices(target)
        .unwrap()
        .iter()
        .map(|d| (d.id, d.kind))
        .collect()
}

#[test]
fn duplicate_copy_and_paste_keep_values_and_bypass() {
    let mut controller = offline_controller();
    let a = controller.add_track(NewTrack::Audio, None).unwrap();
    let b = controller.add_track(NewTrack::Audio, None).unwrap();
    let (ta, tb) = (ChannelTarget::Track(a), ChannelTarget::Track(b));
    let eq = controller
        .insert_device(ta, None, &DeviceChoice::Builtin(DeviceKind::Eq))
        .unwrap();
    let reverb = controller
        .insert_device(ta, None, &DeviceChoice::Builtin(DeviceKind::Reverb))
        .unwrap();
    controller.set_device_param(eq, 1, 6.0).unwrap();
    controller.set_device_bypass(eq, true).unwrap();

    let copy = controller.duplicate_device(eq).unwrap();
    assert_eq!(
        chain(&controller, ta),
        [
            (eq, DeviceKind::Eq),
            (copy, DeviceKind::Eq),
            (reverb, DeviceKind::Reverb)
        ]
    );
    let model = controller.project().device(copy).unwrap();
    assert_eq!(model.params[1], 6.0);
    assert!(model.bypass);
    assert_eq!(controller.undo().unwrap(), "Duplicate device");
    assert!(controller.project().device(copy).is_none());

    assert!(controller.paste_device(tb, None).is_err(), "nothing copied");
    controller.copy_device(eq).unwrap();
    assert!(controller.has_copied_device());
    let pasted = controller.paste_device(tb, None).unwrap();
    assert_eq!(controller.project().device(pasted).unwrap().params[1], 6.0);
    assert_eq!(controller.undo_label(), Some("Paste device"));
}

#[test]
fn move_device_to_reorders_and_moves_between_channels() {
    let mut controller = offline_controller();
    let a = controller.add_track(NewTrack::Audio, None).unwrap();
    let b = controller.add_track(NewTrack::Audio, None).unwrap();
    let (ta, tb) = (ChannelTarget::Track(a), ChannelTarget::Track(b));
    let builtin = |kind| DeviceChoice::Builtin(kind);
    let eq = controller
        .insert_device(ta, None, &builtin(DeviceKind::Eq))
        .unwrap();
    let delay = controller
        .insert_device(ta, None, &builtin(DeviceKind::Delay))
        .unwrap();
    let reverb = controller
        .insert_device(ta, None, &builtin(DeviceKind::Reverb))
        .unwrap();

    // Drop the EQ before the reverb (index 2): it goes to index 1.
    assert_eq!(
        controller.move_device_to(eq, ta, Some(2), false).unwrap(),
        eq
    );
    assert_eq!(
        chain(&controller, ta),
        [
            (delay, DeviceKind::Delay),
            (eq, DeviceKind::Eq),
            (reverb, DeviceKind::Reverb)
        ]
    );
    controller.set_device_param(delay, 2, 0.7).unwrap();
    let copy = controller.move_device_to(delay, tb, None, true).unwrap();
    assert_eq!(chain(&controller, ta).len(), 3, "a copy keeps the device");
    assert_eq!(controller.project().device(copy).unwrap().params[2], 0.7);
    let moved = controller
        .move_device_to(reverb, tb, Some(0), false)
        .unwrap();
    assert!(controller.project().device(reverb).is_none());
    assert_eq!(
        chain(&controller, tb),
        [(moved, DeviceKind::Reverb), (copy, DeviceKind::Delay)]
    );
    assert_eq!(controller.undo().unwrap(), "Move device");
    assert!(controller.project().device(reverb).is_some());

    let midi = controller.add_track(NewTrack::Midi(None), None).unwrap();
    let arp = controller
        .insert_device(
            ChannelTarget::Track(midi),
            None,
            &builtin(DeviceKind::Arpeggiator),
        )
        .unwrap();
    assert!(controller.move_device_to(arp, ta, None, false).is_err());
    assert!(controller.project().device(arp).is_some());
}

#[test]
fn replace_with_the_same_kind_keeps_the_values() {
    let mut controller = offline_controller();
    let track = controller.add_track(NewTrack::Audio, None).unwrap();
    let target = ChannelTarget::Track(track);
    let eq = controller
        .insert_device(target, None, &DeviceChoice::Builtin(DeviceKind::Eq))
        .unwrap();
    controller.set_device_param(eq, 1, 4.0).unwrap();
    let same = controller
        .replace_device(eq, &DeviceChoice::Builtin(DeviceKind::Eq))
        .unwrap();
    assert_eq!(controller.project().device(same).unwrap().params[1], 4.0);
    let other = controller
        .replace_device(same, &DeviceChoice::Builtin(DeviceKind::Filter))
        .unwrap();
    assert_eq!(
        controller.project().device(other).unwrap().params,
        defaults(device_params(DeviceKind::Filter))
    );
}

#[test]
fn favorites_toggle_with_a_limit_and_undo() {
    let mut controller = offline_controller();
    let track = controller.add_track(NewTrack::Audio, None).unwrap();
    let params = (0..10)
        .map(|n| sounder_model::PluginParam {
            id: 100 + n,
            name: format!("P{n}"),
            min: 0.0,
            max: 1.0,
            default: 0.0,
            stepped: false,
            steps: Vec::new(),
            unit: String::new(),
            module: String::new(),
        })
        .collect();
    let plugin = PluginRef {
        id: "org.example.test".into(),
        name: "Test".into(),
        vendor: String::new(),
        version: String::new(),
        params,
        state: None,
        favorites: Vec::new(),
        isolated: false,
        format: Default::default(),
    };
    let id = controller
        .project
        .insert_device(
            ChannelTarget::Track(track),
            None,
            DeviceKind::Plugin,
            vec![0.0; 10],
            Some(plugin),
        )
        .unwrap();
    let owner = Owner::Device(id);
    for index in 0..MAX_FAVORITES {
        assert!(controller.toggle_favorite(owner, index).unwrap());
    }
    assert!(controller.toggle_favorite(owner, 9).is_err(), "the limit");
    assert!(!controller.toggle_favorite(owner, 0).unwrap());
    let plugin = controller.plugin_ref(owner).unwrap();
    assert_eq!(plugin.favorite_indices(), [1, 2, 3, 4, 5, 6, 7]);
    controller.undo().unwrap();
    assert_eq!(
        controller
            .plugin_ref(owner)
            .unwrap()
            .favorite_indices()
            .len(),
        8
    );
    assert!(controller.toggle_favorite(owner, 10).is_err());
    let eq = controller
        .insert_device(
            ChannelTarget::Track(track),
            None,
            &DeviceChoice::Builtin(DeviceKind::Eq),
        )
        .unwrap();
    assert!(controller.toggle_favorite(Owner::Device(eq), 0).is_err());
}
