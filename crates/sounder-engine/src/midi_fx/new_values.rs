//! Tests of the values that phase 179 adds to the MIDI effects, and of the trace for the window.
//! One tick is 25 frames in all tests.

use sounder_core::midi::{MidiEvent, Scale};
use sounder_model::{DeviceId, DeviceKind};

use super::tests::{buffer, device, frame, off, on, run};
use super::trace::MidiPoint;
use super::{MidiChain, arp, chord, length, midi_effect_params, random, scale, velocity};
use crate::midi::NoteBuffer;

const RATE: f64 = 48_000.0;

/// The frames of a step of 1/16.
const STEP: usize = 6_000;

/// Make an effect with some values that are not the default.
fn chain(kind: DeviceKind, changes: &[(usize, f32)]) -> MidiChain {
    MidiChain::new(&[device(kind, &values(kind, changes))], RATE)
}

fn values(kind: DeviceKind, changes: &[(usize, f32)]) -> Vec<f32> {
    let infos = midi_effect_params(kind).unwrap();
    let mut values: Vec<f32> = infos.iter().map(|info| info.default).collect();
    for (index, value) in changes {
        values[*index] = *value;
    }
    values
}

/// Give the starts: the frame, the pitch and the velocity.
fn starts(events: &[(usize, MidiEvent)]) -> Vec<(usize, u8, u8)> {
    let start = |(n, event): &(usize, MidiEvent)| match event {
        MidiEvent::NoteOn { pitch, velocity } => Some((*n, *pitch, *velocity)),
        _ => None,
    };
    events.iter().filter_map(start).collect()
}

/// Give the ends: the frame and the pitch.
fn ends(events: &[(usize, MidiEvent)]) -> Vec<(usize, u8)> {
    let end = |(n, event): &(usize, MidiEvent)| match event {
        MidiEvent::NoteOff { pitch, .. } => Some((*n, *pitch)),
        _ => None,
    };
    events.iter().filter_map(end).collect()
}

/// A rest plays nothing, a tie holds the note, a transposition moves it, and none of the first two
/// uses up a note of the order.
#[test]
fn the_pattern_has_rests_ties_and_transpositions() {
    let changes = [
        (arp::LENGTH, 4.0),
        (arp::velocity_param(0), 0.5),
        (arp::tie_param(1), 1.0),
        (arp::velocity_param(2), 0.0),
        (arp::transpose_param(3), 12.0),
    ];
    let mut chain = chain(DeviceKind::Arpeggiator, &changes);
    let events = run(&mut chain, &[(0, on(60, 100)), (0, on(64, 80))], 5 * STEP);
    assert_eq!(
        starts(&events),
        [(0, 60, 50), (3 * STEP, 76, 80), (4 * STEP, 60, 50)]
    );
    // The tie ends with the gate of 50 % of its own step.
    assert_eq!(ends(&events), [(STEP + 3_000, 60), (3 * STEP + 3_000, 76)]);
}

/// The window gets the notes from the device itself, also in the middle of the order.
#[test]
fn the_plan_is_what_plays() {
    let changes = [
        (arp::STYLE, 2.0),
        (arp::OCTAVES, 2.0),
        (arp::LENGTH, 5.0),
        (arp::velocity_param(1), 0.0),
        (arp::tie_param(3), 1.0),
        (arp::transpose_param(4), -5.0),
    ];
    let mut chain = chain(DeviceKind::Arpeggiator, &changes);
    chain.set_traced(&traced());
    let keys = [(60, 100), (67, 90), (64, 80)];
    let input = keys.map(|(pitch, velocity)| (0, on(pitch, velocity)));
    let events = run(&mut chain, &input, 5 * STEP + 1);
    let mut now = None;
    chain.take_traces(&mut |_, point| {
        if let MidiPoint::Now(state) = point {
            now = state.arp;
        }
    });
    let now = now.unwrap();
    assert_eq!(
        (now.step, now.order, now.notes.as_slice()),
        (0, 3, &keys[..])
    );
    let values = values(DeviceKind::Arpeggiator, &changes);
    let plan = arp::plan(&values, &keys, 0, 5);
    let steps = plan.iter().enumerate().filter(|(_, step)| !step.is_tie);
    let notes = steps.flat_map(|(n, step)| {
        let notes = step.notes.as_slice().iter();
        notes.map(move |(pitch, velocity)| (n * STEP, *pitch, *velocity))
    });
    let mut wanted: Vec<_> = notes.collect();
    let next = arp::plan(&values, &keys, now.order, 1)[0].notes;
    let (pitch, velocity) = next.as_slice()[0];
    wanted.push((5 * STEP, pitch, velocity));
    assert_eq!(starts(&events), wanted);
}

/// "Hold" plays on after the keys are up. The next chord takes the place of the last one, and
/// the stop of the song and the switch end it.
#[test]
fn hold_keeps_the_notes_until_the_next_chord() {
    for stop in [true, false] {
        let mut chain = chain(DeviceKind::Arpeggiator, &[(arp::HOLD, 1.0)]);
        let input = [
            (0, on(60, 100)),
            (100, off(60)),
            (3 * STEP, on(64, 100)),
            (3 * STEP, on(67, 100)),
            (3 * STEP + 100, off(64)),
            (3 * STEP + 100, off(67)),
        ];
        let events = run(&mut chain, &input, 5 * STEP);
        let pitches: Vec<u8> = starts(&events).iter().map(|(_, pitch, _)| *pitch).collect();
        assert_eq!(pitches, [60, 60, 60, 64, 67]);
        let mut events = NoteBuffer::default();
        if !stop {
            chain.set_param(DeviceId(1), arp::HOLD, 0.0);
        }
        // The next step would play at this frame.
        chain.process(&mut events, &frame(1_200.0, !stop));
        assert!(starts(&with_frame(&events)).is_empty());
        assert!(!chain.is_busy());
    }
}

fn with_frame(events: &NoteBuffer) -> Vec<(usize, MidiEvent)> {
    events.events().iter().map(|event| (0, *event)).collect()
}

/// A strum starts the voices from the lowest or from the highest one. A voice that did not start
/// before the end of the key never starts.
#[test]
fn a_strum_starts_the_voices_one_after_the_other() {
    let strum = (chord::STRUM, 0.01);
    let bass = (chord::shift_param(2), -12.0);
    for (from, pitches) in [(0.0, [48, 60, 64, 67]), (1.0, [67, 64, 60, 48])] {
        let changes = [strum, bass, (chord::DIRECTION, from)];
        let mut all = chain(DeviceKind::Chord, &changes);
        let events = run(&mut all, &[(10, on(60, 100)), (2_000, off(60))], 3_000);
        let wanted: Vec<_> = (0..4).map(|n| (10 + 480 * n, pitches[n], 100)).collect();
        assert_eq!(starts(&events), wanted);
        assert_eq!(ends(&events).len(), 4);
        let mut short = chain(DeviceKind::Chord, &changes);
        let events = run(&mut short, &[(0, on(60, 100)), (500, off(60))], 3_000);
        let mut started: Vec<u8> = starts(&events).iter().map(|(_, pitch, _)| *pitch).collect();
        assert_eq!(started, pitches[..2]);
        let mut ended: Vec<u8> = ends(&events).iter().map(|(_, pitch)| *pitch).collect();
        started.sort_unstable();
        ended.sort_unstable();
        assert_eq!(started, ended);
        assert!(!short.is_busy());
    }
}

#[test]
fn a_voice_has_its_velocity_and_a_chord_its_name() {
    let changes = [
        (chord::shift_param(3), 10.0),
        (chord::shift_param(4), 14.0),
        (chord::velocity_param(0), 0.5),
        (chord::velocity_param(1), 0.0),
        (chord::velocity_param(4), 2.0),
    ];
    let mut voices = chain(DeviceKind::Chord, &changes);
    let events = run(&mut voices, &[(0, on(60, 100))], 1);
    assert_eq!(
        starts(&events),
        [(0, 60, 100), (0, 64, 50), (0, 70, 100), (0, 74, 127)]
    );
    for (name, shifts) in chord::CHORDS {
        let mut values = values(DeviceKind::Chord, &[]);
        for n in 0..chord::VOICES {
            values[chord::shift_param(n)] = f32::from(shifts.get(n).copied().unwrap_or(0));
        }
        assert_eq!(chord::chord_name(&values), Some(name));
        // The order of the voices has no effect.
        values.swap(chord::shift_param(0), chord::shift_param(1));
        assert_eq!(chord::chord_name(&values), Some(name));
    }
    assert_eq!(
        chord::chord_name(&values(DeviceKind::Chord, &changes)),
        Some("9")
    );
    let own = values(DeviceKind::Chord, &[(0, 1.0)]);
    assert_eq!(chord::chord_name(&own), None);
}

/// With the neutral values the ways are the ones of [`Scale::snap`].
#[test]
fn a_key_map_moves_the_notes_into_the_scale() {
    for (n, list) in Scale::ALL.into_iter().enumerate() {
        for root in 0..12 {
            let changes = [(scale::ROOT, f32::from(root)), (scale::SCALE, n as f32)];
            let map = scale::KeyMap::of(&values(DeviceKind::Scale, &changes));
            for pitch in 0..128 {
                assert_eq!(map.target(pitch), Some(list.snap(root, pitch)));
            }
        }
    }
    let target = |changes: &[(usize, f32)], pitch| {
        scale::KeyMap::of(&values(DeviceKind::Scale, changes)).target(pitch)
    };
    // C major: C# goes down, up, down or away.
    let outside = [Some(60), Some(62), Some(60), None];
    for (step, wanted) in outside.into_iter().enumerate() {
        let way = (scale::OUTSIDE, step as f32);
        assert_eq!(target(&[way], 61), wanted);
        assert_eq!(target(&[way], 64), Some(64));
        // Three keys up and three keys down.
        assert_eq!(target(&[way, (scale::SHIFT, 3.0)], 64), Some(69));
        assert_eq!(target(&[way, (scale::SHIFT, -3.0)], 64), Some(59));
    }
    assert_eq!(target(&[(scale::SHIFT, 14.0)], 120), Some(127));
    // Own keys: only the root and the fifth of D.
    let mut own = vec![(scale::ROOT, 2.0), (scale::KEYS, 1.0)];
    own.extend((0..12).map(|n| (scale::OWN + n, f32::from(u8::from(n == 0 || n == 7)))));
    assert_eq!(
        [60, 63, 67].map(|pitch| target(&own, pitch)),
        [62, 62, 69].map(Some)
    );
    // Without a key all notes stay.
    own.extend((0..12).map(|n| (scale::OWN + n, 0.0)));
    assert_eq!(target(&own, 61), Some(61));
}

/// The end of a muted key gives nothing: another key can play the same pitch.
#[test]
fn a_muted_note_ends_no_other_note() {
    let mut chain = chain(DeviceKind::Scale, &[(scale::OUTSIDE, 3.0)]);
    let input = [(0, on(61, 90)), (1, on(60, 90)), (2, off(61)), (3, off(60))];
    let events = run(&mut chain, &input, 5);
    assert_eq!(events, [(1, on(60, 90)), (3, off(60))]);
}

#[test]
fn a_length_can_be_a_time_and_end_with_the_key() {
    let time = [
        (length::UNIT, 1.0),
        (length::TIME, 0.1),
        (length::GATE, 0.5),
    ];
    let mut notes = chain(DeviceKind::NoteLength, &time);
    let events = run(&mut notes, &[(0, on(60, 90)), (10, off(60))], 6_000);
    assert_eq!(ends(&events), [(4_800, 60)]);
    let key = [
        (length::UNIT, 1.0),
        (length::TIME, 0.1),
        (length::KEY_UP, 1.0),
    ];
    let mut notes = chain(DeviceKind::NoteLength, &key);
    let input = [
        (0, on(60, 90)),
        (10, off(60)),
        (100, on(64, 90)),
        (5_500, off(64)),
    ];
    let events = run(&mut notes, &input, 6_000);
    assert_eq!(ends(&events), [(10, 60), (4_900, 64)]);
    let seconds =
        |changes: &[(usize, f32)]| length::seconds(&values(DeviceKind::NoteLength, changes), 2.0);
    assert!((seconds(&time) - 0.1).abs() < 1e-6);
    assert_eq!(seconds(&[(length::GATE, 0.5)]), 0.125);
}

#[test]
fn the_curve_changes_the_velocity() {
    let line = values(DeviceKind::Velocity, &[]);
    for velocity in 1..=127 {
        assert_eq!(velocity::output(&line, velocity).round() as u8, velocity);
    }
    // A step: soft under the middle, loud over it.
    let points = (0..velocity::POINTS).map(|n| (velocity::CURVE + n, f32::from(n >= 5)));
    let mut step = chain(DeviceKind::Velocity, &points.collect::<Vec<_>>());
    let input = [(0, on(60, 50)), (0, on(61, 100)), (0, on(62, 72))];
    let events = run(&mut step, &input, 1);
    // Between two points the curve is a line.
    assert_eq!(starts(&events), [(0, 60, 1), (0, 61, 127), (0, 62, 65)]);
}

/// The real notes have the chances that the window shows.
#[test]
fn the_chances_are_the_ones_of_the_notes() {
    for (changes, wanted) in [
        (&[(random::INTERVAL, 12.0), (random::RANGE, 24.0)][..], 5),
        (&[(random::RANGE, 3.0), (random::DIRECTION, 1.0)], 4),
        (&[(random::INTERVAL, 7.0), (random::RANGE, 5.0)], 3),
    ] {
        let chances = random::chances(&values(DeviceKind::Random, changes));
        assert_eq!(
            chances.iter().filter(|chance| **chance > 0.0).count(),
            wanted
        );
        assert!((chances.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        let mut notes = chain(DeviceKind::Random, changes);
        let mut counts = [0.0_f32; 49];
        for _ in 0..4_000 {
            let mut events = buffer(&[on(60, 90)]);
            notes.process(&mut events, &frame(0.0, false));
            let (_, pitch, _) = starts(&with_frame(&events))[0];
            counts[usize::from(pitch) + 24 - 60] += 1.0 / 4_000.0;
            notes.process(&mut buffer(&[off(60)]), &frame(0.0, false));
        }
        for (count, chance) in counts.iter().zip(chances) {
            assert!((count - chance).abs() < 0.04, "{count} {chance}");
        }
    }
}

/// A late note keeps its length, and a key that comes again leaves no note behind.
#[test]
fn a_late_note_keeps_its_length() {
    let changes = [(random::CHANCE, 0.0), (random::LATE, 0.1)];
    let mut notes = chain(DeviceKind::Random, &changes);
    let mut lates = Vec::new();
    for _ in 0..20 {
        let events = run(&mut notes, &[(0, on(60, 90)), (1_000, off(60))], 8_000);
        let (start, ..) = starts(&events)[0];
        assert_eq!(ends(&events), [(start + 1_000, 60)]);
        assert!(start <= 4_800);
        lates.push(start);
    }
    lates.dedup();
    assert!(lates.len() > 15, "{lates:?}");
    let fast: Vec<_> = (0..40)
        .flat_map(|n| [(n * 100, on(60, 90)), (n * 100 + 60, off(60))])
        .collect();
    let events = run(&mut notes, &fast, 12_000);
    assert_eq!(starts(&events).len(), ends(&events).len());
    assert!(!notes.is_busy());
}

fn traced() -> crate::TracedDevices {
    let mut traced = crate::TracedDevices::default();
    traced[0] = Some(DeviceId(1));
    traced
}

/// The trace has the notes of both sides with their times, and the notes that play.
#[test]
fn the_trace_has_the_notes_of_both_sides() {
    let mut notes = chain(DeviceKind::Chord, &[]);
    let mut points = Vec::new();
    run(&mut notes, &[(5, on(60, 90))], 10);
    notes.take_traces(&mut |_, _| panic!("not traced"));
    notes.set_traced(&traced());
    run(&mut notes, &[(47, off(60)), (95, on(62, 70))], 4_800);
    // A new graph goes on with the trace.
    let mut next = chain(DeviceKind::Chord, &[]);
    assert!(next.take_state_from(&notes));
    next.take_traces(&mut |id, point| points.push((id, point)));
    let notes: Vec<_> = (points.iter())
        .filter_map(|(_, point)| match point {
            MidiPoint::Note(note) => Some((
                (note.seconds * RATE).round() as usize,
                note.is_output,
                note.pitch,
                note.velocity,
            )),
            MidiPoint::Now(_) => None,
        })
        .collect();
    assert_eq!(notes[..2], [(48, false, 60, 0), (48, true, 60, 0)]);
    assert_eq!(notes[4..6], [(96, false, 62, 70), (96, true, 62, 70)]);
    assert_eq!(notes.len(), 8);
    let Some((DeviceId(1), MidiPoint::Now(now))) = points.last() else {
        panic!("the state comes last");
    };
    assert_eq!(now.held, [1 << 62, 1 << 62 | 1 << 66 | 1 << 69]);
    assert!((now.seconds - 0.1).abs() < 1e-9 && (now.quarters_per_second - 2.0).abs() < 1e-9);
    assert!((now.beat.unwrap() - 4_799.0 / 24_000.0).abs() < 1e-9);
    next.set_traced(&crate::TracedDevices::default());
    next.take_traces(&mut |_, _| panic!("not traced any more"));
}

/// More ends than the buffer of a frame has room for come in the next frame.
#[test]
fn many_ends_in_one_frame_lose_none() {
    let shifts = [(6, 9.0), (7, 14.0), (2, 11.0)];
    let mut chain = chain(DeviceKind::Chord, &shifts);
    let mut sounding = 0_u128;
    for n in 0..40 {
        let mut events = NoteBuffer::default();
        match n {
            0..=19 => events.note_on(20 + 4 * n as u8, 90),
            20 => (0..20).for_each(|key| events.note_off(20 + 4 * key)),
            _ => {}
        }
        chain.process(&mut events, &frame(f64::from(n), true));
        for event in events.events() {
            match event {
                MidiEvent::NoteOn { pitch, .. } => sounding |= 1 << pitch,
                MidiEvent::NoteOff { pitch, .. } => sounding &= !(1 << pitch),
                MidiEvent::Control { .. } => {}
            }
        }
        assert_eq!(sounding != 0, n < 21, "{n}");
    }
}
