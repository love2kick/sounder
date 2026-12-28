use std::sync::Arc;

use sounder_engine::TrackId;
use sounder_model::{ClipId, MidiArrangementClip, MidiClip, Note, TimelineContent};

use super::*;
use crate::controller::{NewTrack, offline_controller};

pub(in crate::controller) fn note(start: f64, velocity: u8) -> Note {
    Note {
        start,
        length: 100.0,
        pitch: 60,
        velocity,
        chance: sounder_model::FULL_CHANCE,
        ..Default::default()
    }
}

pub(in crate::controller) fn midi_track_with_clip(
    controller: &mut Controller,
    notes: Vec<Note>,
) -> (TrackId, ClipId) {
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
