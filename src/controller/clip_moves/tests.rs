use super::super::grooves::tests::{midi_track_with_clip, note};
use super::*;
use crate::controller::{NewTrack, offline_controller};

const BAR: f64 = 3_840.0;

/// Give a controller with one MIDI track and clips of one bar at bars
/// 1, 3 and 4, and a second MIDI track with a clip at bar 3.
fn ripple_setup() -> (Controller, [TrackId; 2], [ClipId; 4]) {
    let mut controller = offline_controller();
    let a = controller.add_track(NewTrack::Midi(None), None).unwrap();
    let b = controller.add_track(NewTrack::Midi(None), None).unwrap();
    let clips = [(a, 0.0), (a, 2.0), (a, 3.0), (b, 2.0)].map(|(track, bar)| {
        controller
            .insert_timeline_midi_clip(track, bar * BAR, BAR)
            .unwrap()
    });
    (controller, [a, b], clips)
}

fn starts(controller: &Controller, track: TrackId) -> Vec<f64> {
    controller
        .project()
        .track(track)
        .unwrap()
        .clips
        .iter()
        .map(|c| c.start())
        .collect()
}

#[test]
fn clip_selection_moves_duplicates_and_deletes() {
    let mut controller = offline_controller();
    let (a, first) = midi_track_with_clip(&mut controller, vec![note(0.0, 100)]);
    let (b, second) = midi_track_with_clip(&mut controller, vec![note(0.0, 100)]);
    controller.move_clips(&[first], 960.0, 1).unwrap();
    assert_eq!(controller.project.clip(first).unwrap().0, b);
    assert!(controller.move_clips(&[second], -1.0, 0).is_err());
    assert!(controller.move_clips(&[second], 0.0, 5).is_err());
    let copies = controller.duplicate_clips(&[first, second]);
    assert_eq!(copies.len(), 2);
    // The range is 0 to 4800 ticks: the copies start 4800 ticks later.
    assert_eq!(
        controller.project.clip(copies[0]).unwrap().1.start(),
        960.0 + 4_800.0
    );
    controller.delete_clips(&copies);
    assert!(controller.project.clip(copies[0]).is_none());
    assert!(controller.project.track(a).unwrap().clips.is_empty());
}

#[test]
fn nudge_keys_move_the_clips_and_merge_into_one_undo_step() {
    let (mut controller, [a, b], [first, second, _, other]) = ripple_setup();
    let steps = controller.history_depth();
    for _ in 0..3 {
        controller.nudge_clips(&[second, other], 240.0, false);
    }
    assert_eq!(controller.history_depth(), steps + 1, "one undo step");
    assert_eq!(starts(&controller, a), [0.0, 2.0 * BAR + 720.0, 3.0 * BAR]);
    assert_eq!(starts(&controller, b), [2.0 * BAR + 720.0]);
    // A nudge before the timeline start stops at tick 0.
    assert_eq!(controller.nudge_clips(&[first], -480.0, false), 0.0);
    assert_eq!(controller.undo().unwrap(), "Nudge clips");
    assert_eq!(starts(&controller, a), [0.0, 2.0 * BAR, 3.0 * BAR]);
}

#[test]
fn nudge_with_ripple_moves_the_later_clips_of_the_track() {
    let (mut controller, [a, b], [_, second, _, _]) = ripple_setup();
    assert_eq!(controller.nudge_clips(&[second], -BAR, true), -BAR);
    assert_eq!(starts(&controller, a), [0.0, BAR, 2.0 * BAR]);
    assert_eq!(starts(&controller, b), [2.0 * BAR], "other tracks stay");
}

#[test]
fn ripple_delete_closes_the_gap_of_each_track() {
    let (mut controller, [a, b], [first, _, _, other]) = ripple_setup();
    controller.ripple_delete_clips(&[first, other]);
    assert_eq!(starts(&controller, a), [BAR, 2.0 * BAR]);
    assert!(starts(&controller, b).is_empty());
    assert_eq!(controller.undo().unwrap(), "Delete clips (ripple)");
    assert_eq!(starts(&controller, a), [0.0, 2.0 * BAR, 3.0 * BAR]);
}

#[test]
fn ripple_move_moves_the_later_clips_and_stops_at_the_start() {
    let (mut controller, [a, b], [first, second, _, _]) = ripple_setup();
    controller.ripple_move_clips(&[second], BAR).unwrap();
    assert_eq!(starts(&controller, a), [0.0, 3.0 * BAR, 4.0 * BAR]);
    assert_eq!(starts(&controller, b), [2.0 * BAR]);
    assert!(controller.ripple_move_clips(&[first], -BAR).is_err());
    assert_eq!(controller.undo().unwrap(), "Move clips (ripple)");
}

#[test]
fn gaps_before_a_tick_merge_when_they_overlap() {
    let gaps = [(0.0, 100.0), (50.0, 200.0), (300.0, 400.0)];
    assert_eq!(gap_before(&gaps, 250.0), 200.0);
    assert_eq!(gap_before(&gaps, 350.0), 250.0);
    assert_eq!(gap_before(&gaps, 1_000.0), 300.0);
}

#[test]
fn copies_of_clips_keep_the_fades_and_the_envelopes() {
    let (mut controller, [a, b], [first, second, _, _]) = ripple_setup();
    let lane = sounder_model::AutomationLane::new(sounder_model::AutomationTarget::Volume);
    controller
        .project
        .clips_mut()
        .find(|c| c.id == second)
        .unwrap()
        .envelopes = vec![lane];
    let steps = controller.history_depth();
    let copies = controller
        .copy_clips_by(&[first, second], 4.0 * BAR, 1)
        .unwrap();
    assert_eq!(controller.history_depth(), steps + 1, "one undo step");
    assert_eq!(starts(&controller, a), [0.0, 2.0 * BAR, 3.0 * BAR]);
    assert_eq!(starts(&controller, b), [2.0 * BAR, 4.0 * BAR, 6.0 * BAR]);
    let source = controller.project.clip(second).unwrap().1.clone();
    let copy = controller.project.clip(copies[1]).unwrap().1;
    assert_eq!(copy.envelopes, source.envelopes);
    assert_eq!(copy.name, source.name);
    assert!(copies.iter().all(|id| ![first, second].contains(id)));
    assert_eq!(controller.undo().unwrap(), "Copy clips");
    assert_eq!(starts(&controller, b), [2.0 * BAR]);

    // No place for one of the clips: nothing changes.
    let steps = controller.history_depth();
    assert!(controller.copy_clips_by(&[first, second], -BAR, 0).is_err());
    assert!(controller.copy_clips_by(&[first], 0.0, 2).is_err());
    let audio = controller.add_track(NewTrack::Audio, None).unwrap();
    assert!(controller.copy_clips_by(&[first], 0.0, 2).is_err());
    assert!(starts(&controller, audio).is_empty());
    assert_eq!(controller.history_depth(), steps + 1, "only the new track");
}
