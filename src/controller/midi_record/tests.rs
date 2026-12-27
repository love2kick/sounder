use sounder_engine::{LoopRange, Quantization};
use sounder_model::{Note, SlotClip, SlotModel};

use super::*;
use crate::controller::{NewTrack, offline_controller};

fn event(tick: f64, event: MidiEvent, overdub: Option<(usize, f64)>) -> RecordedEvent {
    RecordedEvent {
        tick,
        event,
        overdub,
        captured: false,
        step: false,
        slot: false,
    }
}

fn on(pitch: u8) -> MidiEvent {
    MidiEvent::NoteOn {
        pitch,
        velocity: 90,
    }
}

fn off(pitch: u8) -> MidiEvent {
    MidiEvent::note_off(pitch)
}

#[test]
fn overdub_records_controls_into_the_timeline_clip() {
    let mut controller = offline_controller();
    let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
    let id = controller
        .insert_timeline_midi_clip(track, 3_840.0, 3_840.0)
        .unwrap();
    controller.set_overdub(true);
    let captured = |tick, value| RecordedEvent {
        captured: true,
        ..super::tests::event(
            tick,
            MidiEvent::Control {
                kind: ControlKind::Cc(1),
                value,
            },
            None,
        )
    };
    // Before the clip: no clip takes the value.
    controller.add_recorded(track, captured(100.0, 10));
    controller.add_recorded(track, captured(4_000.0, 64));
    controller.set_overdub(false);
    let (_, clip) = controller.project.clip(id).unwrap();
    let TimelineContent::Midi(midi) = &clip.content else {
        panic!("a MIDI clip");
    };
    let controls = midi.clip.controls();
    assert_eq!(controls.len(), 1);
    assert_eq!((controls[0].tick, controls[0].value), (160.0, 64));
}

#[test]
fn step_events_are_numbered_and_capture_goes_to_a_slot() {
    let mut controller = offline_controller();
    let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
    controller.add_scene("one");
    let step = |event| RecordedEvent {
        step: true,
        ..super::tests::event(0.0, event, None)
    };
    controller.add_recorded(track, step(on(60)));
    controller.add_recorded(track, step(off(60)));
    let events: Vec<_> = controller.step_events(0).collect();
    assert_eq!(events, [(1, track, on(60)), (2, track, off(60))]);
    assert_eq!(
        controller.step_events(1).count(),
        1,
        "only the newer events"
    );

    // Notes played while the transport ran go into an empty slot.
    let captured = |tick, event| RecordedEvent {
        captured: true,
        ..super::tests::event(tick, event, None)
    };
    controller.add_recorded(track, captured(4_000.0, on(62)));
    controller.add_recorded(track, captured(4_400.0, off(62)));
    controller.capture_midi_to_slot(track, 0).unwrap();
    let clip = controller
        .project
        .slot(track, 0)
        .unwrap()
        .clip
        .midi()
        .unwrap();
    assert_eq!(clip.length(), 3_840.0, "one bar");
    assert!(clip.looped);
    assert_eq!(clip.notes()[0].pitch, 62);
    assert!(
        controller.capture_midi_to_slot(track, 0).is_err(),
        "the slot is full"
    );
}

#[test]
fn overdub_adds_notes_to_the_slot_clip() {
    let mut controller = offline_controller();
    let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
    controller.add_scene("one");
    let clip = MidiClip::new(Vec::new(), 1_920.0, true);
    let slot = SlotModel::new("loop", None, SlotClip::Midi(Arc::new(clip)));
    controller.project.set_slot(track, 0, Some(slot)).unwrap();
    controller.set_record_quantization(Quantization::None);
    controller.set_overdub(true);
    // A note over the loop end: it starts at clip tick 1800, ends after the
    // wrap at 100, and the clip keeps it up to its end.
    controller.add_recorded(track, event(5_000.0, on(60), Some((0, 1_800.0))));
    controller.add_recorded(track, event(5_220.0, off(60), Some((0, 100.0))));
    // A note that does not end before the overdub stops gets one sixteenth note.
    controller.add_recorded(track, event(5_300.0, on(64), Some((0, 500.0))));
    controller.set_overdub(false);
    let clip = controller
        .project
        .slot(track, 0)
        .unwrap()
        .clip
        .midi()
        .unwrap();
    let notes: Vec<(f64, f64, u8)> = clip
        .notes()
        .iter()
        .map(|n| (n.start, n.length, n.pitch))
        .collect();
    assert_eq!(notes, [(500.0, 240.0, 64), (1_800.0, 120.0, 60)]);
    assert_eq!(controller.undo().unwrap(), "Overdub");
}

#[test]
fn arrangement_take_makes_a_timeline_clip() {
    let mut controller = offline_controller();
    let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
    controller.set_record_quantization(Quantization::None);
    controller.settings.position = 960.0;
    controller.set_armed(track, true).unwrap();
    controller.timeline.recording = true;
    controller.start_midi_take();
    controller.add_recorded(track, event(1_000.0, on(60), None));
    controller.add_recorded(track, event(1_500.0, off(60), None));
    controller.follow_take_position(2_000.0);
    controller.timeline.recording = false;
    controller.end_midi_take(2_880.0);
    let model = controller.project.track(track).unwrap();
    let TimelineContent::Midi(clip) = &model.clips[0].content else {
        panic!("a MIDI clip");
    };
    assert_eq!((clip.start, clip.length), (960.0, 1_920.0));
    assert_eq!(
        clip.clip.notes(),
        [Note {
            start: 40.0,
            length: 500.0,
            pitch: 60,
            velocity: 90,
            chance: sounder_model::FULL_CHANCE,
            ..Default::default()
        }]
    );
}

#[test]
fn loop_record_puts_all_passes_in_the_loop_range() {
    let mut controller = offline_controller();
    let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
    controller.set_record_quantization(Quantization::None);
    controller.settings.loop_enabled = true;
    controller.settings.loop_range = LoopRange::new(0.0, 3_840.0).unwrap();
    controller.settings.position = 0.0;
    controller.set_armed(track, true).unwrap();
    controller.timeline.recording = true;
    controller.start_midi_take();
    controller.add_recorded(track, event(100.0, on(60), None));
    controller.add_recorded(track, event(200.0, off(60), None));
    controller.follow_take_position(3_800.0);
    // The loop wraps: the second pass adds a note.
    controller.follow_take_position(40.0);
    controller.add_recorded(track, event(1_000.0, on(62), None));
    controller.add_recorded(track, event(1_100.0, off(62), None));
    controller.timeline.recording = false;
    controller.end_midi_take(1_200.0);
    let model = controller.project.track(track).unwrap();
    let TimelineContent::Midi(clip) = &model.clips[0].content else {
        panic!("a MIDI clip");
    };
    assert_eq!((clip.start, clip.length), (0.0, 3_840.0));
    let pitches: Vec<u8> = clip.clip.notes().iter().map(|n| n.pitch).collect();
    assert_eq!(pitches, [60, 62]);
}

#[test]
fn cancel_of_a_slot_record_from_stop_stops_again() {
    let mut controller = offline_controller();
    let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
    controller.add_scene("");
    controller.set_count_in(1);
    controller.record_slot(track, 0).unwrap();
    assert!(!controller.project.track(track).unwrap().armed);
    assert_eq!(controller.record.started_transport, [track]);
    controller.cancel_slot_record(track);
    assert!(controller.record.started_transport.is_empty());
    assert_eq!(controller.slot_record_length(track), None);
}

#[test]
fn loop_record_can_keep_only_the_last_pass() {
    let mut controller = offline_controller();
    let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
    controller.set_record_quantization(Quantization::None);
    controller.set_loop_record_all_passes(false);
    controller.settings.loop_enabled = true;
    controller.settings.loop_range = LoopRange::new(0.0, 3_840.0).unwrap();
    controller.set_armed(track, true).unwrap();
    controller.timeline.recording = true;
    controller.start_midi_take();
    controller.add_recorded(track, event(100.0, on(60), None));
    controller.add_recorded(track, event(200.0, off(60), None));
    controller.follow_take_position(3_800.0);
    controller.follow_take_position(40.0);
    controller.add_recorded(track, event(1_000.0, on(62), None));
    controller.add_recorded(track, event(1_100.0, off(62), None));
    controller.timeline.recording = false;
    controller.end_midi_take(1_200.0);
    let model = controller.project.track(track).unwrap();
    let TimelineContent::Midi(clip) = &model.clips[0].content else {
        panic!("a MIDI clip");
    };
    let pitches: Vec<u8> = clip.clip.notes().iter().map(|n| n.pitch).collect();
    assert_eq!(pitches, [62], "only the last pass");
}

#[test]
fn a_stop_in_the_count_in_cancels_the_arrangement_recording() {
    let mut controller = offline_controller();
    let track = controller.add_track(NewTrack::Midi(None), None).unwrap();
    controller.set_armed(track, true).unwrap();
    controller.timeline.recording = true;
    controller.start_midi_take();
    controller.add_recorded(track, event(100.0, on(60), None));
    controller.record.count_in_beats = 3;
    controller.stop();
    assert!(!controller.timeline.recording);
    assert!(controller.record.takes.is_empty());
    assert!(controller.project.track(track).unwrap().clips.is_empty());
    assert_eq!(controller.take_located(), None, "the start marker stays");
}

#[test]
fn jumps_give_their_position_one_time() {
    let mut controller = offline_controller();
    assert_eq!(controller.take_located(), None);
    controller.locate(-5.0);
    assert_eq!(controller.take_located(), Some(0.0));
    controller.locate_bar(3);
    assert_eq!(controller.settings().position, 7_680.0);
    assert_eq!(controller.take_located(), Some(7_680.0));
    assert_eq!(controller.take_located(), None);
    // The first stop keeps the place, the second one goes to the start.
    controller.settings.playing = true;
    controller.stop();
    assert_eq!(controller.take_located(), None);
    controller.settings.playing = false;
    controller.stop();
    assert_eq!(controller.take_located(), Some(0.0));
}
