use sounder_engine::InstrumentKind;
use sounder_model::{FollowKind, MidiClip, Quantization};

use super::*;
use crate::controller::{InstrumentChoice, NewTrack, offline_controller};

fn midi_slot(name: &str) -> SlotModel {
    SlotModel::new(
        name,
        None,
        SlotClip::Midi(Arc::new(MidiClip::new(Vec::new(), 3_840.0, true))),
    )
}

/// A controller with an audio track (1), a MIDI track (2) and two scenes.
/// The MIDI track has a clip "a" in scene 1.
fn setup() -> Controller {
    let mut controller = offline_controller();
    controller.add_track(NewTrack::Audio, None).unwrap();
    controller
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth))),
            None,
        )
        .unwrap();
    controller.add_scene("");
    controller.add_scene("");
    controller
        .project
        .set_slot(TrackId(2), 0, Some(midi_slot("a")))
        .unwrap();
    controller
}

fn names(controller: &Controller) -> Vec<String> {
    controller
        .project()
        .scenes()
        .iter()
        .map(|s| s.name.clone())
        .collect()
}

#[test]
fn scene_edits_are_undo_steps() {
    let mut controller = setup();
    controller.rename_scene(0, " Verse ").unwrap();
    assert!(controller.rename_scene(0, "  ").is_err());
    controller.set_scene_color(0, Some(3)).unwrap();
    assert_eq!(controller.duplicate_scene(0), Ok(1));
    assert_eq!(names(&controller), ["Verse", "Verse 2", "Scene 2"]);
    assert_eq!(controller.project().slot(TrackId(2), 1).unwrap().name, "a");
    controller.move_scene(0, 2).unwrap();
    assert_eq!(controller.selected_scene(), 2);
    assert_eq!(controller.project().slot(TrackId(2), 2).unwrap().name, "a");
    assert_eq!(controller.insert_scene(0), Ok(0));
    assert_eq!(controller.project().scenes().len(), 4);
    for _ in 0..4 {
        controller.undo().unwrap();
    }
    assert_eq!(names(&controller), ["Verse", "Scene 2"]);
    controller.undo().unwrap();
    assert_eq!(controller.project().scenes()[0].color, None);
    assert!(controller.move_scene(0, 5).is_err());
}

#[test]
fn playing_scene_mark_keeps_its_row_after_undo_and_redo() {
    let mut controller = setup();
    controller.scenes.status.playing = Some(1);
    assert_eq!(controller.insert_scene(0), Ok(0));
    assert_eq!(controller.scenes.status.playing, Some(2));
    controller.undo().unwrap();
    assert_eq!(controller.scenes.status.playing, Some(1));
    controller.redo().unwrap();
    assert_eq!(controller.scenes.status.playing, Some(2));
    // A rename changes no row.
    controller.rename_scene(2, "Chorus").unwrap();
    controller.undo().unwrap();
    assert_eq!(controller.scenes.status.playing, Some(2));
}

#[test]
fn keys_scene_map_finds_moved_inserted_and_removed_rows() {
    let keys = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    // Undo of an insert at row 1.
    assert_eq!(
        keys_scene_map(&keys(&["a", "new", "b"]), &keys(&["a", "b"])),
        vec![Some(0), None, Some(1)]
    );
    // Redo of a move of row 2 to the top, with two equal rows.
    assert_eq!(
        keys_scene_map(&keys(&["a", "a", "c"]), &keys(&["c", "a", "a"])),
        vec![Some(1), Some(2), Some(0)]
    );
}

#[test]
fn scene_map_follows_inserts_moves_and_removes() {
    assert_eq!(
        scene_map(3, |order| order.insert(1, None)),
        [Some(0), Some(2), Some(3)]
    );
    assert_eq!(
        scene_map(3, |order| {
            let moved = order.remove(2);
            order.insert(0, moved);
        }),
        [Some(1), Some(2), Some(0)]
    );
    assert_eq!(
        scene_map(3, |order| {
            order.remove(1);
        }),
        [Some(0), None, Some(1)]
    );
}

#[test]
fn free_rows_become_scenes_in_one_undo_step() {
    let mut controller = offline_controller();
    let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
    let steps = controller.history.len();
    assert!(controller.add_scenes_until(3));
    assert!(!controller.add_scenes_until(2));
    assert_eq!(names(&controller), ["Scene 1", "Scene 2", "Scene 3"]);
    assert_eq!(controller.history.len(), steps + 1);
    controller.insert_midi_clip(track, 2, Some(1)).unwrap();
    controller.undo().unwrap();
    controller.undo().unwrap();
    assert!(controller.project().scenes().is_empty());
}

#[test]
fn a_timeline_clip_at_the_play_head_goes_into_a_slot() {
    let mut controller = setup();
    let clip = controller
        .insert_timeline_midi_clip(TrackId(2), 3_840.0, 3_840.0)
        .unwrap();
    assert!(
        controller
            .copy_arrangement_to_slot(TrackId(2), 1, 0.0)
            .is_err()
    );
    controller
        .copy_arrangement_to_slot(TrackId(2), 1, 5_000.0)
        .unwrap();
    let name = controller.project().clip(clip).unwrap().1.name.clone();
    let slot = controller.project().slot(TrackId(2), 1).unwrap();
    assert_eq!(slot.name, name);
    assert!(slot.clip.midi().is_some());
    controller.undo().unwrap();
    assert!(controller.project().slot(TrackId(2), 1).is_none());
    // A drop of the clip on a slot of the audio track gives an error.
    assert!(controller.copy_clip_to_slot(clip, TrackId(1), 1).is_err());
}

#[test]
fn scene_settings_are_checked() {
    let mut controller = setup();
    controller.set_scene_tempo(1, Some(90.0)).unwrap();
    assert!(controller.set_scene_tempo(1, Some(5.0)).is_err());
    controller
        .set_scene_signature(1, TimeSignature::new(6, 8))
        .unwrap();
    let bad = FollowAction {
        chance_a: 2.0,
        ..FollowAction::default()
    };
    assert!(controller.set_scene_follow(1, Some(bad)).is_err());
    let zero = FollowAction {
        time: 0.0,
        ..FollowAction::default()
    };
    assert!(controller.set_scene_follow(1, Some(zero)).is_err());
    controller
        .set_scene_follow(1, Some(FollowAction::default()))
        .unwrap();
    let scene = &controller.project().scenes()[1];
    assert_eq!(scene.tempo, Some(90.0));
    assert_eq!(scene.signature, Some((6, 8)));
    assert_eq!(scene.follow.unwrap().a, FollowKind::Next);
    assert!(controller.set_scene_tempo(7, None).is_err());
}

#[test]
fn scene_selection_stays_in_range() {
    let mut controller = setup();
    controller.move_scene_selection(1);
    assert_eq!(controller.selected_scene(), 1);
    controller.move_scene_selection(5);
    assert_eq!(controller.selected_scene(), 1);
    controller.move_scene_selection(-3);
    assert_eq!(controller.selected_scene(), 0);
    controller.select_scene(1);
    controller.remove_scene(1).unwrap();
    assert_eq!(controller.selected_scene(), 0);
    assert!(controller.launch_scene_with_velocity(4, 100).is_err());
}

#[test]
fn slot_launch_settings_are_saved_in_slot() {
    let mut controller = setup();
    let launch = ClipLaunch {
        quantization: Some(Quantization::Eighth),
        legato: true,
        velocity: 3.0,
        follow: Some(FollowAction::default()),
    };
    controller.set_slot_launch(TrackId(2), 0, launch).unwrap();
    let saved = controller.project().slot(TrackId(2), 0).unwrap().launch;
    assert_eq!(saved.velocity, 1.0);
    assert!(saved.legato);
    assert!(controller.set_slot_launch(TrackId(2), 1, launch).is_err());
}

#[test]
fn copy_paste_duplicate_and_move_slots() {
    let mut controller = setup();
    assert!(controller.paste_slot(TrackId(2), 1).is_err());
    controller.copy_slot(TrackId(2), 0).unwrap();
    assert!(controller.has_slot_clipboard());
    controller.paste_slot(TrackId(2), 1).unwrap();
    assert_eq!(controller.project().slot(TrackId(2), 1).unwrap().name, "a");
    // A MIDI clip does not go to an audio track.
    assert!(controller.paste_slot(TrackId(1), 0).is_err());
    assert!(
        controller
            .move_slot((TrackId(2), 0), (TrackId(1), 0), false)
            .is_err()
    );

    // Slot 2 is full: the duplicate makes a new scene 3.
    assert_eq!(controller.duplicate_slot(TrackId(2), 1), Ok(2));
    assert_eq!(controller.project().scenes().len(), 3);
    controller
        .move_slot((TrackId(2), 2), (TrackId(2), 0), false)
        .unwrap();
    assert!(controller.project().slot(TrackId(2), 2).is_none());
    controller
        .move_slot((TrackId(2), 0), (TrackId(2), 2), true)
        .unwrap();
    assert!(controller.project().slot(TrackId(2), 0).is_some());
    assert!(controller.project().slot(TrackId(2), 2).is_some());
}

/// U-4: a block of slots copies, pastes, duplicates and clears as one undo step each.
#[test]
fn blocks_of_slots_copy_paste_duplicate_and_clear() {
    let mut controller = setup();
    controller
        .add_track(
            NewTrack::Midi(Some(InstrumentChoice::Builtin(InstrumentKind::Synth))),
            None,
        )
        .unwrap();
    let midi = [TrackId(2), TrackId(3)];
    for (track, row, name) in [(midi[0], 1, "b"), (midi[1], 0, "c")] {
        controller
            .project
            .set_slot(track, row, Some(midi_slot(name)))
            .unwrap();
    }
    let full = |c: &Controller, track: TrackId, row: usize| c.project().slot(track, row).is_some();
    // An empty block copies nothing.
    assert!(controller.copy_slots(&midi, 2..4).is_err());
    controller.copy_slots(&midi, 0..2).unwrap();
    assert_eq!(controller.slot_clipboard_rows(), 2);

    // The two rows under the block do not exist: two new scenes get the copy.
    assert_eq!(controller.duplicate_slots(&midi, 0..2), Ok(2));
    assert_eq!(controller.project().scenes().len(), 4);
    assert!(full(&controller, midi[0], 2) && full(&controller, midi[0], 3));
    assert!(full(&controller, midi[1], 2) && !full(&controller, midi[1], 3));
    controller.undo().unwrap();
    assert_eq!(controller.project().scenes().len(), 2);

    // The clear of the block is one undo step.
    assert_eq!(controller.clear_slots(&midi, 0..2), 3);
    assert!((0..2).all(|row| midi.iter().all(|&t| !full(&controller, t, row))));
    assert_eq!(controller.clear_slots(&midi, 0..2), 0);
    controller.undo().unwrap();
    assert_eq!(controller.project().slot(midi[0], 1).unwrap().name, "b");
    assert!(full(&controller, midi[1], 0));

    // The paste starts at the audio track: the MIDI column does not fit
    // and is skipped, the second column goes to track 2.
    controller.paste_slot(TrackId(1), 0).unwrap();
    assert!(!full(&controller, TrackId(1), 0));
    assert_eq!(controller.project().slot(midi[0], 0).unwrap().name, "c");
    controller.cut_slots(&midi, 0..1).unwrap();
    assert!(!full(&controller, midi[0], 0) && !full(&controller, midi[1], 0));
    controller.undo().unwrap();
    assert!(full(&controller, midi[0], 0) && full(&controller, midi[1], 0));
}

#[test]
fn capture_needs_playing_clips() {
    let mut controller = setup();
    assert!(controller.capture_scene().is_err());
    let lane = sounder_engine::LaneStatus {
        playing: Some(0),
        queued: None,
        arrangement: false,
        recording: None,
        since: 0.0,
        changed_at: 0.0,
        ..Default::default()
    };
    controller.session.insert(TrackId(2), lane);
    assert_eq!(controller.capture_scene(), Ok(1));
    assert_eq!(controller.project().scenes().len(), 3);
    assert_eq!(controller.project().slot(TrackId(2), 1).unwrap().name, "a");
    assert!(controller.project().slot(TrackId(1), 1).is_none());
    assert_eq!(controller.selected_scene(), 1);
}

/// The captured clip of a frozen track is a render. The unfreeze gives its original.
#[test]
fn a_capture_also_goes_to_the_original_of_a_frozen_track() {
    let mut c = setup();
    let track = TrackId(2);
    let mut original = c.project().track(track).unwrap().clone();
    original.slots[0].as_mut().unwrap().name = "original".into();
    c.project.set_frozen_original(original);
    let lane = sounder_engine::LaneStatus {
        playing: Some(0),
        ..Default::default()
    };
    c.session.insert(track, lane);
    c.select_scene(0);
    let new = c.capture_scene().unwrap();
    assert_eq!(c.project().slot(track, new).unwrap().name, "a");
    c.unfreeze(track).unwrap();
    assert_eq!(c.project().slot(track, new).unwrap().name, "original");
}

#[test]
fn moved_clip_loses_envelopes_of_missing_devices() {
    let controller = setup();
    let mut slot = midi_slot("b");
    slot.envelopes = vec![
        AutomationLane::new(AutomationTarget::Volume),
        AutomationLane::new(AutomationTarget::Device(sounder_engine::DeviceId(99), 0)),
    ];
    let fitted = controller.fitted_slot(slot, TrackId(2)).unwrap();
    assert_eq!(fitted.envelopes.len(), 1);
}

#[test]
fn a_block_of_slots_moves_or_copies_in_one_undo_step() {
    let mut controller = offline_controller();
    let tracks: Vec<TrackId> = (0..3)
        .map(|_| controller.add_track(NewTrack::Midi(None), None).unwrap())
        .collect();
    let audio = controller.add_track(NewTrack::Audio, None).unwrap();
    controller.add_scenes_until(4);
    for (track, row, name) in [(0, 0, "a"), (1, 1, "b"), (2, 2, "old"), (2, 1, "stays")] {
        let slot = Some(midi_slot(name));
        controller
            .project
            .set_slot(tracks[track], row, slot)
            .unwrap();
    }
    let names = |c: &Controller| -> Vec<String> {
        let mut names = Vec::new();
        for (column, &track) in tracks.iter().enumerate() {
            for row in 0..4 {
                if let Some(slot) = c.project.slot(track, row) {
                    names.push(format!("{column}{row}{}", slot.name));
                }
            }
        }
        names
    };
    let before = ["00a", "11b", "21stays", "22old"];
    let steps = controller.history_depth();
    let block = &tracks[..2];
    // The places overlap: "a" goes over the old place of "b".
    let (to, rows) = controller.move_slots(block, 0..2, (1, 1), false).unwrap();
    assert_eq!((to, rows), (tracks[1..].to_vec(), 1..3));
    assert_eq!(names(&controller), ["11a", "21stays", "22b"]);
    assert_eq!(controller.history_depth(), steps + 1, "one undo step");
    assert_eq!(controller.undo().unwrap(), "Move clips");
    assert_eq!(names(&controller), before);
    controller.move_slots(block, 0..2, (0, 2), true).unwrap();
    assert_eq!(
        names(&controller),
        ["00a", "02a", "11b", "13b", "21stays", "22old"]
    );
    assert_eq!(controller.undo().unwrap(), "Copy clips");

    // Outside the grid, on an audio track, or an empty block: no change.
    for step in [(-1, 0), (0, -1), (0, 3), (9, 0)] {
        assert!(controller.move_slots(block, 0..2, step, false).is_err());
    }
    let error = controller.move_slots(&tracks[1..], 0..2, (1, 0), false);
    assert!(error.is_err(), "{audio} is an audio track");
    assert!(controller.move_slots(block, 2..4, (0, -1), false).is_err());
    assert_eq!(names(&controller), before);
    assert_eq!(controller.history_depth(), steps);
}
