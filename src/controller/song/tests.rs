use sounder_core::midi::MidiEvent;
use sounder_engine::RecordedEvent;
use sounder_model::TimelineContent;

use super::*;
use crate::controller::{NewTrack, offline_controller};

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
