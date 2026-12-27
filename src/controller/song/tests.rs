use std::sync::Arc;

use sounder_core::midi::MidiEvent;
use sounder_engine::RecordedEvent;
use sounder_model::{MidiArrangementClip, MidiClip, Note};

use super::*;
use crate::controller::{NewTrack, offline_controller};

fn note(start: f64, velocity: u8) -> Note {
    Note {
        start,
        length: 100.0,
        pitch: 60,
        velocity,
        chance: sounder_model::FULL_CHANCE,
        ..Default::default()
    }
}

fn midi_track_with_clip(controller: &mut Controller, notes: Vec<Note>) -> (TrackId, ClipId) {
    let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
    let clip = controller
        .project
        .add_clip(
            track,
            "c",
            None,
            TimelineContent::Midi(MidiArrangementClip {
                clip: Arc::new(MidiClip::new(notes, 3_840.0, false)),
                start: 0.0,
                length: 3_840.0,
                offset: 0.0,
            }),
        )
        .unwrap();
    (track, clip)
}

#[test]
fn locators_add_rename_jump_and_undo() {
    let mut controller = offline_controller();
    assert_eq!(controller.add_locator(7_680.0, ""), 0);
    assert_eq!(controller.add_locator(3_840.0, "Verse"), 0);
    assert_eq!(controller.project.song().locators[1].name, "Locator 1");
    controller.rename_locator(1, "Chorus").unwrap();
    assert!(controller.rename_locator(5, "x").is_err());
    controller.settings.position = 100.0;
    assert_eq!(controller.jump_to_locator(true), Ok(3_840.0));
    assert!(controller.jump_to_locator(false).is_err());
    assert_eq!(controller.move_locator(0, 10_000.0), Ok(1));
    controller.undo().unwrap();
    assert_eq!(controller.project.song().locators[0].name, "Verse");
}

#[test]
fn tempo_points_and_signature_changes() {
    let mut controller = offline_controller();
    assert!(controller.add_tempo_point(0.0, 5.0, false).is_err());
    controller.add_tempo_point(7_680.0, 90.0, false).unwrap();
    controller.add_tempo_point(3_840.0, 100.0, true).unwrap();
    assert_eq!(controller.project.song().tempo[0].tempo, 100.0);
    // A point at the same position replaces the old one.
    controller.add_tempo_point(7_680.0, 80.0, false).unwrap();
    assert_eq!(controller.project.song().tempo.len(), 2);
    controller.settings.position = 8_000.0;
    assert_eq!(controller.tempo_at_position(), 80.0);
    // A signature change moves to the next bar line.
    let index = controller
        .add_signature_change(4_000.0, TimeSignature::new(3, 4).unwrap())
        .unwrap();
    assert_eq!(controller.project.song().signatures[index].tick, 7_680.0);
    controller.remove_tempo_point(0).unwrap();
    assert_eq!(controller.project.song().tempo.len(), 1);
}

#[test]
fn capture_midi_makes_a_clip_of_played_notes() {
    let mut controller = offline_controller();
    let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
    assert!(controller.capture_midi().is_err());
    let event = |tick: f64, event: MidiEvent| RecordedEvent {
        tick,
        event,
        overdub: None,
        captured: true,
        step: false,
        slot: false,
    };
    controller.add_recorded(
        track,
        event(
            4_000.0,
            MidiEvent::NoteOn {
                pitch: 60,
                velocity: 90,
            },
        ),
    );
    controller.add_recorded(track, event(4_400.0, MidiEvent::note_off(60)));
    assert!(controller.can_capture());
    assert_eq!(controller.capture_midi().map(|ids| ids.len()), Ok(1));
    let model = controller.project.track(track).unwrap();
    assert_eq!(model.clips.len(), 1);
    assert_eq!(model.clips[0].start(), 3_840.0);
    let TimelineContent::Midi(midi) = &model.clips[0].content else {
        panic!()
    };
    assert_eq!(midi.clip.notes().len(), 1);
    assert!(!controller.can_capture());
}

#[test]
fn groove_extract_and_commit() {
    let mut controller = offline_controller();
    let played = vec![
        note(0.0, 110),
        note(260.0, 90),
        note(480.0, 110),
        note(740.0, 90),
    ];
    let (_, played_clip) = midi_track_with_clip(&mut controller, played);
    let (_, straight_clip) =
        midi_track_with_clip(&mut controller, vec![note(0.0, 100), note(240.0, 100)]);
    let groove = controller
        .extract_groove(ClipRef::Timeline(played_clip), 240.0, 2)
        .unwrap();
    controller
        .commit_groove(
            groove,
            ClipRef::Timeline(straight_clip),
            GrooveAmounts::default(),
        )
        .unwrap();
    let (_, midi) = controller
        .midi_clip(ClipRef::Timeline(straight_clip))
        .unwrap();
    assert!((midi.notes()[1].start - 260.0).abs() < 1e-3);
    assert_eq!(midi.notes()[1].velocity, 90);
    assert_eq!(controller.add_factory_groove(0), Ok(1));
    assert!(controller.add_factory_groove(99).is_err());
}

#[test]
fn automation_curve_points_and_draw() {
    let mut controller = offline_controller();
    let owner = AutomationOwner::Master;
    let target = AutomationTarget::Volume;
    controller
        .draw_automation(
            owner,
            target,
            &[(0.0, 1.0), (960.0, 0.5), (1_920.0, 0.0)],
            false,
        )
        .unwrap();
    controller
        .set_automation_curve(owner, target, 0, 0.5)
        .unwrap();
    assert!(
        controller
            .set_automation_curve(owner, target, 2, 0.5)
            .is_err()
    );
    let moved = controller
        .move_automation_points(owner, target, &[1, 2], 480.0, 0.1)
        .unwrap();
    assert_eq!(moved.len(), 2);
    let points = controller.project.lanes(owner).unwrap()[0]
        .envelope
        .points()
        .to_vec();
    assert_eq!(points[0].curve, 0.5);
    assert_eq!(points[1].tick, 1_440.0);
    assert!((points[1].value - 0.6).abs() < 1e-6);
    controller
        .remove_automation_points(owner, target, &[0, 2])
        .unwrap();
    assert_eq!(
        controller.project.lanes(owner).unwrap()[0]
            .envelope
            .points()
            .len(),
        1
    );
    // The crossfader is a target of the master only.
    assert!(
        controller
            .target_info(
                sounder_engine::ChannelTarget::Master,
                AutomationTarget::Crossfader
            )
            .is_some()
    );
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
fn live_groove_keeps_the_notes_and_undo_removes_it() {
    let mut controller = offline_controller();
    let notes = vec![note(0.0, 100), note(240.0, 100)];
    let (_, clip) = midi_track_with_clip(&mut controller, notes.clone());
    controller.project.song_mut().grooves = vec![Groove::swing("Swing", 240.0, 0.66)];
    let clip_ref = ClipRef::Timeline(clip);
    controller
        .set_live_groove(clip_ref, Some(0), GrooveAmounts::default())
        .unwrap();
    let (_, midi) = controller.midi_clip(clip_ref).unwrap();
    assert_eq!(midi.groove().unwrap().groove.name, "Swing");
    assert_eq!(midi.notes()[1].start, 240.0);
    // The engine plays the second note later.
    let played = Arc::new(midi.clone()).played();
    assert!(played.notes()[1].start > 240.0);
    assert!(played.groove().is_none());
    assert!(
        controller
            .set_live_groove(clip_ref, Some(5), GrooveAmounts::default())
            .is_err()
    );
    controller.undo().unwrap();
    assert!(controller.midi_clip(clip_ref).unwrap().1.groove().is_none());
}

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

const BAR: f64 = 3_840.0;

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
