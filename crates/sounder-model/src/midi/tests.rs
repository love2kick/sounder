use super::*;
use sounder_core::midi::{ControlKind, ControlPoint, MidiEvent};
use std::sync::Arc;

fn note(start: f64, length: f64, pitch: u8) -> Note {
    Note {
        start,
        length,
        pitch,
        velocity: 100,
        chance: FULL_CHANCE,
        ..Default::default()
    }
}

/// D-3: a trimmed clip plays only a part of its content, and a loop
/// repeats from the loop start.
#[test]
fn an_arrangement_clip_reaches_the_content_that_it_plays() {
    let clip = |looped, offset, length| MidiArrangementClip {
        clip: Arc::new(MidiClip::new(Vec::new(), 1_000.0, looped)),
        start: 5_000.0,
        length,
        offset,
    };
    let reaches = |clip: MidiArrangementClip| [0.0, 300.0, 999.0].map(|t| clip.reaches(t));
    assert_eq!(reaches(clip(false, 0.0, 1_000.0)), [true, true, true]);
    assert_eq!(reaches(clip(false, 0.0, 300.0)), [true, false, false]);
    assert_eq!(reaches(clip(false, 300.0, 700.0)), [false, true, true]);
    assert_eq!(reaches(clip(true, 500.0, 600.0)), [true, false, true]);
    assert_eq!(reaches(clip(true, 500.0, 5_000.0)), [true, true, true]);
}

#[test]
fn a_note_a_little_before_the_start_is_the_first_note() {
    let event = |tick: f64, pitch: u8, velocity: u8| RecordedEvent {
        tick,
        event: if velocity > 0 {
            MidiEvent::NoteOn { pitch, velocity }
        } else {
            MidiEvent::note_off(pitch)
        },
        overdub: None,
        captured: false,
        step: false,
        slot: true,
    };
    let events = [
        // Too early.
        event(700.0, 50, 100),
        event(760.0, 50, 0),
        // A short tap before the start keeps its length.
        event(900.0, 60, 90),
        event(960.0, 60, 0),
        // The same key two times: the last one counts.
        event(910.0, 62, 80),
        event(930.0, 62, 0),
        event(980.0, 62, 81),
        // Held over the start and over the end.
        event(1_200.0, 62, 0),
        event(1_900.0, 64, 70),
    ];
    let notes = notes_from_recording(
        &early_notes_at_start(&events, 1_000.0, 240.0),
        1_000.0,
        2_000.0,
    );
    let mut notes: Vec<_> = notes
        .iter()
        .map(|n| (n.pitch, n.velocity, n.start, n.length))
        .collect();
    notes.sort_by_key(|n| n.0);
    assert_eq!(
        notes,
        [
            (60, 90, 0.0, 60.0),
            (62, 81, 0.0, 200.0),
            (64, 70, 900.0, 100.0)
        ]
    );
}

#[test]
fn clip_sorts_and_trims_notes() {
    let clip = MidiClip::new(
        vec![
            note(500.0, 100.0, 64),
            note(0.0, 100.0, 60),
            note(900.0, 500.0, 67),
            note(1_000.0, 10.0, 72),
            note(-1.0, 10.0, 50),
        ],
        1_000.0,
        true,
    );
    let starts: Vec<f64> = clip.notes().iter().map(|n| n.start).collect();
    assert_eq!(starts, [0.0, 500.0, 900.0]);
    assert_eq!(clip.notes()[2].length, 100.0);
}

#[test]
fn shorter_length_hides_notes_and_longer_length_shows_them() {
    let clip = MidiClip::new(
        vec![note(0.0, 100.0, 60), note(1_920.0, 960.0, 62)],
        3_840.0,
        true,
    );
    let short = clip.with_length(1_920.0);
    assert_eq!(short.notes(), [note(0.0, 100.0, 60)]);
    assert_eq!(short.hidden_notes(), [note(1_920.0, 960.0, 62)]);
    // An edit of the notes keeps the hidden notes.
    let edited = short.with_notes(vec![note(480.0, 100.0, 64)]);
    assert_eq!(edited.hidden_notes(), short.hidden_notes());
    let long = edited.with_length(3_840.0);
    assert_eq!(
        long.notes(),
        [note(480.0, 100.0, 64), note(1_920.0, 960.0, 62)]
    );
    assert!(long.hidden_notes().is_empty());
    // The file keeps the hidden notes.
    let text = ron::to_string(&short).unwrap();
    let read: MidiClip = ron::from_str(&text).unwrap();
    assert_eq!(read, short);
}

#[test]
fn quantize_moves_starts_to_grid() {
    let clip = MidiClip::new(
        vec![
            note(10.0, 200.0, 60),
            note(230.0, 100.0, 62),
            note(3_830.0, 50.0, 64),
        ],
        3_840.0,
        true,
    );
    let quantized = clip.quantized(240.0);
    let starts: Vec<f64> = quantized.notes().iter().map(|n| n.start).collect();
    // The last note moves to the clip end, so it goes to the start of the next loop.
    assert_eq!(starts, [0.0, 0.0, 240.0]);
    assert_eq!(quantized.notes()[2].length, 100.0);
}

#[test]
fn recording_pairs_note_starts_and_ends() {
    let event = |tick: f64, pitch: u8, velocity: u8| RecordedEvent {
        tick,
        event: if velocity > 0 {
            MidiEvent::NoteOn { pitch, velocity }
        } else {
            MidiEvent::note_off(pitch)
        },
        overdub: None,
        captured: false,
        step: false,
        slot: false,
    };
    let events = [
        event(90.0, 50, 100),
        event(100.0, 60, 90),
        event(150.0, 64, 80),
        event(300.0, 60, 0),
        event(320.0, 70, 0),
        event(400.0, 67, 70),
    ];
    let notes = notes_from_recording(&events, 100.0, 500.0);
    assert_eq!(
        notes,
        [
            Note {
                start: 0.0,
                length: 200.0,
                pitch: 60,
                velocity: 90,
                chance: FULL_CHANCE,
                ..Default::default()
            },
            Note {
                start: 50.0,
                length: 350.0,
                pitch: 64,
                velocity: 80,
                chance: FULL_CHANCE,
                ..Default::default()
            },
            Note {
                start: 300.0,
                length: 100.0,
                pitch: 67,
                velocity: 70,
                chance: FULL_CHANCE,
                ..Default::default()
            },
        ]
    );
}

#[test]
fn note_end_after_loop_wrap_ends_at_range_end() {
    let events = [
        RecordedEvent {
            tick: 3_000.0,
            event: MidiEvent::NoteOn {
                pitch: 60,
                velocity: 90,
            },
            overdub: None,
            captured: false,
            step: false,
            slot: false,
        },
        // The loop wrapped: the end comes at a lower position.
        RecordedEvent {
            tick: 100.0,
            event: MidiEvent::note_off(60),
            overdub: None,
            captured: false,
            step: false,
            slot: false,
        },
    ];
    let notes = notes_from_recording(&events, 0.0, 3_840.0);
    assert_eq!(notes.len(), 1);
    assert_eq!((notes[0].start, notes[0].length), (3_000.0, 840.0));
}

#[test]
fn recording_keeps_controller_values() {
    let control = |tick: f64, value: u16| RecordedEvent {
        tick,
        event: MidiEvent::Control {
            kind: ControlKind::PitchBend,
            value,
        },
        overdub: None,
        captured: false,
        step: false,
        slot: false,
    };
    let events = [control(50.0, 1), control(150.0, 9_000), control(600.0, 3)];
    let controls = controls_from_recording(&events, 100.0, 500.0);
    assert_eq!(
        controls,
        [ControlPoint {
            tick: 50.0,
            kind: ControlKind::PitchBend,
            value: 9_000
        }]
    );
}

#[test]
fn controls_stay_in_clip_and_in_range() {
    let point = |tick: f64, kind: ControlKind, value: u16| ControlPoint { tick, kind, value };
    let clip = MidiClip::new(vec![note(0.0, 10.0, 60)], 1_000.0, true).with_controls(vec![
        point(500.0, ControlKind::Cc(1), 300),
        point(0.0, ControlKind::PitchBend, 20_000),
        point(1_000.0, ControlKind::Cc(1), 5),
    ]);
    assert_eq!(
        clip.controls(),
        [
            point(0.0, ControlKind::PitchBend, 16_383),
            point(500.0, ControlKind::Cc(1), 127)
        ]
    );
    assert_eq!(
        clip.control_kinds(),
        [ControlKind::PitchBend, ControlKind::Cc(1)]
    );
    // Note edits keep the controller values.
    assert_eq!(clip.with_notes(Vec::new()).controls().len(), 2);
    let text = ron::to_string(&clip).unwrap();
    assert_eq!(ron::from_str::<MidiClip>(&text).unwrap(), clip);
}

#[test]
fn instrument_kind_labels_round_trip() {
    for kind in InstrumentKind::ALL {
        assert_eq!(InstrumentKind::parse(kind.label()), Some(kind));
    }
}

#[test]
fn quantize_moves_starts_by_strength() {
    let notes = [note(100.0, 200.0, 60), note(1_000.0, 100.0, 62)];
    let full = quantize_notes(&notes, 240.0, 1.0, 0.0, false, 3_840.0);
    assert_eq!(full[0].start, 0.0);
    assert_eq!(full[0].length, 300.0, "the end stays in place");
    assert_eq!(full[1].start, 960.0);
    let half = quantize_notes(&notes, 240.0, 0.5, 0.0, false, 3_840.0);
    assert_eq!(half[0].start, 50.0);
    assert_eq!(half[1].start, 980.0);
}

#[test]
fn quantize_ends_gives_at_least_one_step() {
    let notes = [note(10.0, 50.0, 60), note(230.0, 260.0, 61)];
    let out = quantize_notes(&notes, 240.0, 1.0, 0.0, true, 3_840.0);
    assert_eq!((out[0].start, out[0].length), (0.0, 240.0));
    assert_eq!((out[1].start, out[1].length), (240.0, 240.0));
}

#[test]
fn swing_moves_second_steps_later() {
    let notes = [note(10.0, 50.0, 60), note(250.0, 50.0, 62)];
    let out = quantize_notes(&notes, 240.0, 1.0, 0.5, false, 3_840.0);
    assert_eq!(out[0].start, 0.0);
    assert_eq!(out[1].start, 300.0, "a quarter of a step later");
}

#[test]
fn legato_ends_notes_at_next_start() {
    let notes = [
        note(0.0, 10.0, 60),
        note(0.0, 20.0, 64),
        note(480.0, 10.0, 62),
    ];
    let out = legato_notes(&notes, 960.0);
    let lengths: Vec<f64> = out.iter().map(|n| n.length).collect();
    assert_eq!(lengths, [480.0, 480.0, 480.0]);
}

#[test]
fn humanize_stays_in_limits_and_repeats() {
    let notes: Vec<Note> = (0..50)
        .map(|i| note(f64::from(i) * 20.0, 10.0, 60))
        .collect();
    let a = humanize_notes(&notes, 10.0, 20, 7, 1_000.0);
    assert_eq!(a, humanize_notes(&notes, 10.0, 20, 7, 1_000.0));
    assert_ne!(a, notes);
    for (new, old) in a.iter().zip(&notes) {
        assert!((new.start - old.start).abs() <= 10.0 + 1e-9);
        assert!((i32::from(new.velocity) - 100).abs() <= 20);
        assert!(new.start >= 0.0 && new.start < 1_000.0);
    }
}

#[test]
fn quantize_wraps_start_at_clip_end() {
    let notes = [note(3_830.0, 5.0, 60)];
    let out = quantize_notes(&notes, 240.0, 1.0, 0.0, false, 3_840.0);
    assert_eq!(out[0].start, 0.0);
}

#[test]
fn live_groove_stays_with_edits_and_in_the_file() {
    let groove = crate::ClipGroove {
        groove: crate::song::Groove::swing("Swing", 240.0, 0.75),
        amounts: crate::song::GrooveAmounts::default(),
    };
    let clip = MidiClip::new(
        vec![note(0.0, 10.0, 60), note(240.0, 10.0, 62)],
        960.0,
        true,
    )
    .with_groove(Some(groove.clone()));
    assert_eq!(
        clip.with_notes(clip.notes().to_vec()).groove(),
        Some(&groove)
    );
    assert_eq!(clip.with_length(1_920.0).groove(), Some(&groove));
    let text = ron::to_string(&clip).unwrap();
    let back: MidiClip = ron::from_str(&text).unwrap();
    assert_eq!(back.groove(), Some(&groove));
    let played = std::sync::Arc::new(clip).played();
    assert_eq!(played.notes()[0].start, 0.0);
    // A full swing moves every second step a quarter step later.
    assert_eq!(played.notes()[1].start, 300.0);
}

#[test]
fn with_notes_keeps_length_and_loop() {
    let clip = MidiClip::new(vec![note(0.0, 10.0, 60)], 1_920.0, true);
    let other = clip.with_notes(vec![note(960.0, 100.0, 64), note(5_000.0, 1.0, 65)]);
    assert_eq!(other.length(), 1_920.0);
    assert!(other.looped);
    assert_eq!(other.notes().len(), 1, "a note after the end is removed");
}
