use sounder_engine::{ChannelTarget, TrackId};
use sounder_model::{AudioInput, TrackModel};

use crate::controller::Controller;
use crate::controller::groups::TrackDrop;

#[test]
fn routing_error_changes_nothing_and_group_undo_works() {
    let mut controller = crate::controller::offline_controller();
    let a = controller
        .add_track(crate::controller::NewTrack::Audio, None)
        .unwrap();
    let group = controller.group_tracks(&[a]).unwrap();
    let label = controller.history.undo_label().map(str::to_owned);
    assert!(controller.set_track_output(group, Some(a)).is_err());
    assert_eq!(controller.history.undo_label().map(str::to_owned), label);
    assert_eq!(
        controller.project().track(a).unwrap().routing.output,
        Some(group)
    );
    controller.undo().unwrap();
    assert!(controller.project().track(group).is_none());
    assert_eq!(controller.project().track(a).unwrap().routing.output, None);
}

/// Give a controller with the tracks 0 to 5: track 0 is a group of 1 and 2,
/// track 3 is a group of 4. Track 5 is free.
fn two_groups() -> (Controller, Vec<TrackId>) {
    use crate::controller::{NewTrack, offline_controller};

    let mut c = offline_controller();
    let mut add = |name: &str| {
        let id = c.add_track(NewTrack::Audio, None).unwrap();
        c.rename_track(id, name).unwrap();
        id
    };
    let [kick, snare, bass, free] = ["Kick", "Snare", "Bass", "Free"].map(&mut add);
    let drums = c.group_tracks(&[kick, snare]).unwrap();
    c.rename_track(drums, "Drums").unwrap();
    let low = c.group_tracks(&[bass]).unwrap();
    c.rename_track(low, "Low").unwrap();
    (c, vec![drums, kick, snare, low, bass, free])
}

/// The order of the tracks as places in `ids`.
fn order(c: &Controller, ids: &[TrackId]) -> Vec<usize> {
    let place = |t: &TrackModel| ids.iter().position(|id| *id == t.id).unwrap();
    c.project().tracks().iter().map(place).collect()
}

#[test]
fn a_drop_changes_the_place_and_the_group_in_one_undo_step() {
    let (mut c, ids) = two_groups();
    let [drums, kick, _, low, _, free] = ids[..] else {
        unreachable!()
    };
    let into = TrackDrop {
        index: 2,
        group: Some(drums),
    };
    let plan = c.plan_track_drop(free, into).unwrap();
    assert!(plan.doing.ends_with("into the group Drums"), "{plan:?}");
    let text = c.drop_track(free, into).unwrap();
    assert_eq!(text, Some(plan.done));
    assert_eq!(order(&c, &ids), [0, 1, 5, 2, 3, 4]);
    assert_eq!(c.project().group_of(free), Some(drums));
    c.undo().unwrap();
    assert_eq!(order(&c, &ids), [0, 1, 2, 3, 4, 5]);
    assert_eq!(c.project().group_of(free), None);
    // The same place out of the group: only the output changes.
    let out = TrackDrop {
        index: 1,
        group: None,
    };
    let text = c.drop_track(kick, out).unwrap().unwrap();
    assert!(text.ends_with("moved out of the group Drums"), "{text}");
    assert_eq!(order(&c, &ids), [0, 1, 2, 3, 4, 5]);
    assert_eq!(c.project().track(kick).unwrap().routing.output, None);
    c.undo().unwrap();
    // Nothing changes: no undo step.
    let same = TrackDrop {
        index: 1,
        group: Some(drums),
    };
    assert_eq!(c.drop_track(kick, same).unwrap(), None);
    // A group goes with all its tracks, also into another group.
    let nested = TrackDrop {
        index: 4,
        group: Some(low),
    };
    c.drop_track(drums, nested).unwrap();
    assert_eq!(order(&c, &ids), [3, 0, 1, 2, 4, 5]);
    assert!(c.project().is_inside(kick, low));
    assert_eq!(c.project().group_of(kick), Some(drums));
}

#[test]
fn a_drop_keeps_or_names_a_chosen_output_and_refuses_loops() {
    let (mut c, ids) = two_groups();
    let [drums, kick, snare, low, _, free] = ids[..] else {
        unreachable!()
    };
    // The snare plays through the kick track, inside the group: a move in the group
    // keeps this output.
    c.set_track_output(snare, Some(kick)).unwrap();
    let inside = TrackDrop {
        index: 1,
        group: Some(drums),
    };
    c.drop_track(snare, inside).unwrap();
    let output = |c: &Controller| c.project().track(snare).unwrap().routing.output;
    assert_eq!(output(&c), Some(kick));
    // Another group takes the output, and the text names the old one.
    let other = TrackDrop {
        index: 5,
        group: Some(low),
    };
    let text = c.drop_track(snare, other).unwrap().unwrap();
    assert!(text.contains("Low. Its output was"), "{text}");
    assert!(text.contains("Kick"), "{text}");
    assert_eq!(output(&c), Some(low));
    // A group into itself.
    let own = TrackDrop {
        index: 1,
        group: Some(drums),
    };
    let error = c.drop_track(drums, own).unwrap_err();
    assert!(error.contains("into itself"), "{error}");
    // A track that takes the sound of the group.
    let input = AudioInput {
        track: drums,
        tap: Default::default(),
    };
    c.set_audio_input(free, Some(input)).unwrap();
    let before = order(&c, &ids);
    let error = c.drop_track(free, own).unwrap_err();
    assert!(error.contains("takes a signal"), "{error}");
    assert_eq!(order(&c, &ids), before);
    assert_eq!(c.project().group_of(free), None);
}

#[test]
fn ctrl_click_solo_keeps_one_track_and_a_second_click_ends_it() {
    use sounder_engine::ChannelParam;

    use crate::controller::{NewTrack, offline_controller};

    let mut controller = offline_controller();
    let tracks: Vec<TrackId> = (0..3)
        .map(|_| controller.add_track(NewTrack::Midi(None), None).unwrap())
        .collect();
    let ret = controller.add_return("");
    let solo = |c: &Controller, t: TrackId| c.project().track(t).unwrap().channel.solo;
    for track in &tracks[..2] {
        controller
            .set_channel(ChannelTarget::Track(*track), ChannelParam::Solo(true))
            .unwrap();
    }
    controller
        .set_channel(ChannelTarget::Return(ret), ChannelParam::Solo(true))
        .unwrap();
    let steps = controller.history_depth();
    controller
        .solo_exclusive(ChannelTarget::Track(tracks[2]))
        .unwrap();
    assert_eq!(controller.history_depth(), steps + 1);
    assert_eq!(
        tracks
            .iter()
            .map(|t| solo(&controller, *t))
            .collect::<Vec<_>>(),
        [false, false, true]
    );
    assert!(
        controller.project().returns()[0].channel.solo,
        "the return tracks are a separate group"
    );
    controller
        .solo_exclusive(ChannelTarget::Track(tracks[2]))
        .unwrap();
    assert!(!solo(&controller, tracks[2]), "the only solo goes off");
    assert!(controller.solo_exclusive(ChannelTarget::Master).is_err());
}

#[test]
fn solo_safe_of_a_return_track_is_an_undo_step() {
    use sounder_engine::ReturnId;

    use crate::controller::offline_controller;

    let mut controller = offline_controller();
    let ret = controller.add_return("");
    controller.set_solo_safe(ret, true).unwrap();
    assert!(controller.project().returns()[0].channel.solo_safe);
    assert_eq!(controller.undo().unwrap(), "Solo safe");
    assert!(!controller.project().returns()[0].channel.solo_safe);
    assert!(controller.set_solo_safe(ReturnId(99), true).is_err());
}
