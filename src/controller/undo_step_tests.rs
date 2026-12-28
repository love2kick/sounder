//! An edit that fails, or that changes nothing, makes no undo step.

use sounder_engine::{ChannelTarget, DeviceId, DeviceKind, InstrumentKind, TrackId};

use super::{Controller, DeviceChoice, InstrumentChoice, NewPlace, NewTrack, offline_controller};

/// Make a song with a synth, a delay and an equalizer on its track, and one scene.
fn song() -> (Controller, TrackId, [DeviceId; 2]) {
    let mut c = offline_controller();
    c.add_scene("");
    let synth = InstrumentChoice::Builtin(InstrumentKind::Synth2);
    let track = c.add_track(NewTrack::Midi(Some(synth)), None).unwrap();
    let mut add = |kind| {
        let choice = DeviceChoice::Builtin(kind);
        c.insert_device(ChannelTarget::Track(track), None, &choice)
            .unwrap()
    };
    let devices = [DeviceKind::Delay, DeviceKind::Eq].map(&mut add);
    (c, track, devices)
}

/// Run `edit` and check that it makes no undo step and does not change the project.
fn no_step<T>(c: &mut Controller, name: &str, edit: impl FnOnce(&mut Controller) -> T) -> T {
    let before = (c.history_depth(), c.project.revision());
    let answer = edit(c);
    assert_eq!((c.history_depth(), c.project.revision()), before, "{name}");
    answer
}

#[test]
fn an_edit_that_fails_makes_no_undo_step() {
    let (mut c, track, [delay, _]) = song();
    let texts = [
        no_step(&mut c, "a clip without a slot", |c| {
            c.insert_midi_clip(track, 9, None).unwrap_err()
        }),
        no_step(&mut c, "a device parameter", |c| {
            c.set_device_param(delay, 999, 0.0).unwrap_err()
        }),
        no_step(&mut c, "the second of two device parameters", |c| {
            c.set_device_params(delay, &[(0, 0.5), (999, 0.0)])
                .unwrap_err()
        }),
        no_step(&mut c, "an instrument parameter", |c| {
            c.set_instrument_param(track, 999, 0.0).unwrap_err()
        }),
        no_step(&mut c, "the second of two instrument parameters", |c| {
            c.set_instrument_params(track, &[(0, 0.5), (999, 0.0)])
                .unwrap_err()
        }),
        no_step(&mut c, "a track in a group that is gone", |c| {
            let place = NewPlace {
                index: 0,
                group: Some(TrackId(99)),
                beside: None,
            };
            c.add_track_at(NewTrack::Audio, &place).unwrap_err()
        }),
    ];
    assert_eq!(
        texts,
        [
            "Slot 10 does not exist.",
            "The Delay has no parameter 1000.",
            "The Delay has no parameter 1000.",
            "Parameter 1000 is gone. Select another parameter.",
            "Parameter 1000 is gone. Select another parameter.",
            "Track 99 is gone. Select another track.",
        ]
    );
    let empty = c.add_track(NewTrack::Midi(None), None).unwrap();
    no_step(&mut c, "a track without an instrument", |c| {
        c.set_instrument_param(empty, 0, 0.0).unwrap_err()
    });
}

#[test]
fn an_edit_that_changes_nothing_makes_no_undo_step() {
    let (mut c, track, [delay, eq]) = song();
    no_step(&mut c, "an empty slot", |c| c.clear_slot(track, 0).unwrap());
    for (device, position) in [(delay, 0), (eq, 1), (eq, 9)] {
        no_step(&mut c, "the same place", |c| {
            c.move_device(device, position).unwrap();
        });
    }
    c.insert_midi_clip(track, 0, None).unwrap();
    let steps = c.history_depth();
    c.clear_slot(track, 0).unwrap();
    c.move_device(delay, 1).unwrap();
    assert_eq!(c.history_depth(), steps + 2);
}
