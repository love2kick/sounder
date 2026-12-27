//! Window tests of the notes that the engine sends to the pictures.

use super::super::filter_panel::dots;
use super::*;
use sounder_engine::{ArpNow, HeldNotes, MidiNote, MidiNow, MidiPoint};

/// Send notes at one time and the state of a second later.
fn report(h: &mut Window, id: DeviceId, notes: &[(bool, u8, u8)], arp: Option<ArpNow>) {
    let mut held = [0; 2];
    let mut points: Vec<MidiPoint> = Vec::new();
    for &(is_output, pitch, velocity) in notes {
        held[usize::from(is_output)] |= 1 << pitch;
        points.push(MidiPoint::Note(MidiNote {
            seconds: 9.0,
            is_output,
            pitch,
            velocity,
        }));
    }
    points.push(MidiPoint::Now(MidiNow {
        seconds: 10.0,
        held,
        beat: None,
        quarters_per_second: 2.0,
        arp,
    }));
    controller_mut(h).report_notes(id, &points);
    frames(h, 1);
}

/// The bars of the picture of the notes that end at its right edge: notes that play.
fn playing(h: &Window, is_output: bool) -> Vec<Rect> {
    let area = control(h, NOTES);
    let shapes = h.output().shapes.iter();
    let bars = shapes.filter_map(|clipped| match &clipped.shape {
        egui::Shape::Rect(bar) => {
            let is_bar = (bar.fill != egui::Color32::TRANSPARENT) == is_output;
            let is_in = area.expand(5.0).contains_rect(bar.rect) && bar.rect.width() < area.width();
            let is_note =
                bar.rect.left() > area.left() + 1.0 && bar.rect.right() >= area.right() - 0.5;
            (is_bar && is_in && is_note).then_some(bar.rect)
        }
        _ => None,
    });
    bars.collect()
}

/// The picture shows the notes that go in and the ones that come out. Without the panel the engine
/// sends nothing.
#[test]
fn the_picture_has_the_notes_of_both_sides() {
    let (mut harness, id) = open(CHORD);
    assert!(controller(&harness).is_tracing(&[id]));
    assert!(playing(&harness, true).is_empty());
    let notes = [
        (false, 60, 100),
        (true, 60, 100),
        (true, 64, 100),
        (true, 67, 50),
    ];
    report(&mut harness, id, &notes, None);
    let (input, output) = (playing(&harness, false), playing(&harness, true));
    assert_eq!((input.len(), output.len()), (1, 3), "{input:?} {output:?}");
    // One second of four.
    let part = output[0].width() / control(&harness, NOTES).width();
    assert!((0.24..0.33).contains(&part), "{part}");
    // The high note is at the top, and the frame is around the bar of the same note.
    assert!(output[2].center().y < output[0].center().y);
    assert_eq!(input[0].center().y, output[0].center().y);
    controller_mut(&mut harness).remove_device(id).unwrap();
    frames(&mut harness, 3);
    assert!(controller(&harness).is_tracing(&[]));
    assert!(controller(&harness).note_history(id).is_none());
}

/// Each note is a dot on the curve.
#[test]
fn the_notes_are_dots_on_the_curve() {
    let (mut harness, id) = open(VELOCITY);
    let notes = [
        (false, 60, 32),
        (true, 60, 90),
        (false, 64, 127),
        (true, 64, 20),
    ];
    report(&mut harness, id, &notes, None);
    let shown = dots(&harness, control(&harness, CASES[VELOCITY].picture));
    let room = |h: &Window, input: f32, output: f32| {
        let (left, right) = (point(h, 0, output), point(h, 8, output));
        left + (right - left) * ((input - 1.0) / 126.0)
    };
    let wanted = [room(&harness, 32.0, 90.0), room(&harness, 127.0, 20.0)];
    assert_eq!(shown.len(), 2);
    for (dot, wanted) in shown.iter().zip(wanted) {
        assert!(dot.distance(wanted) < 0.6, "{dot} {wanted}");
    }
}

/// The order picture has the held notes, and the step that plays is lit.
#[test]
fn the_arpeggiator_shows_what_plays() {
    let (mut harness, id) = open(ARP);
    let has = |h: &Window, text: &str| {
        let area = control(h, CASES[ARP].picture);
        texts_in(h, area).iter().any(|shown| shown.0.contains(text))
    };
    assert!(has(&harness, "Example"));
    let columns = |h: &Window| -> Vec<Rect> {
        let area = control(h, CASES[ARP].picture);
        let shapes = h.output().shapes.iter();
        let rects = shapes.filter_map(|clipped| match &clipped.shape {
            egui::Shape::Rect(bar) if area.contains_rect(bar.rect) => Some(bar.rect),
            _ => None,
        });
        rects
            .filter(|r| r.height() > area.height() * 0.7 && r.width() < area.width() / 2.0)
            .collect()
    };
    assert_eq!(columns(&harness), []);
    let mut notes = HeldNotes::default();
    notes.push((50, 100));
    let arp = ArpNow {
        step: 3,
        order: 0,
        notes,
    };
    report(&mut harness, id, &[(false, 50, 100)], Some(arp));
    assert!(!has(&harness, "Example"));
    let lit = columns(&harness);
    assert_eq!(lit.len(), 1);
    assert!((lit[0].center().x - step(&harness, 3, 0.5).x).abs() < 1.0);
}

/// The time of the panels with 400 notes in the picture. It is ignored: the time depends on the
/// computer.
#[test]
#[ignore = "timing"]
fn frame_budget_of_the_midi_panels() {
    for (case, Case { kind, .. }) in CASES.iter().enumerate() {
        let (mut harness, id) = open(case);
        let mut points = Vec::new();
        for n in 0..400_u32 {
            let (pitch, start) = (40 + (n * 7 % 48) as u8, 6.5 + 0.008 * f64::from(n));
            for (velocity, seconds) in [(100, start), (0, start + 0.05)] {
                points.push(MidiPoint::Note(MidiNote {
                    seconds,
                    is_output: n % 4 != 0,
                    pitch,
                    velocity,
                }));
            }
        }
        controller_mut(&mut harness).report_notes(id, &points);
        report(&mut harness, id, &[], None);
        let with = mean_ui_ms(&mut harness);
        controller_mut(&mut harness).remove_device(id).unwrap();
        let without = mean_ui_ms(&mut harness);
        println!("{kind:?}: {:.2} ms of {with:.2} ms", with - without);
        assert!(with - without < 1.0);
    }
}
