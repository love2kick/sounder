use sounder_core::midi::{ControlKind, Scale};

use super::*;

/// At 48 kHz and 120 BPM, one tick is 25 frames.
pub(super) fn frame(position: f64, playing: bool) -> TransportFrame {
    TransportFrame {
        playing,
        position,
        generation: 0,
        samples_per_tick: 25.0,
        loop_start: None,
        read_ahead: 0.0,
        tempo_generation: 0,
    }
}

pub(super) fn device(kind: DeviceKind, params: &[f32]) -> DeviceModel {
    DeviceModel {
        old_ranges: false,
        modulation: Vec::new(),
        modulator: None,
        sidechain: None,
        id: DeviceId(1),
        kind,
        params: params.to_vec(),
        bypass: false,
        plugin: None,
        rack: None,
        impulse: None,
        patch: None,
    }
}

pub(super) fn on(pitch: u8, velocity: u8) -> MidiEvent {
    MidiEvent::NoteOn { pitch, velocity }
}

pub(super) fn off(pitch: u8) -> MidiEvent {
    MidiEvent::note_off(pitch)
}

pub(super) fn buffer(events: &[MidiEvent]) -> NoteBuffer {
    let mut buffer = NoteBuffer::default();
    for event in events {
        buffer.push(*event);
    }
    buffer
}

/// Run the chain for `frames` frames from tick 0 with the transport playing.
/// The input events go in at their frames. Give each output event with its frame.
pub(super) fn run(
    chain: &mut MidiChain,
    input: &[(usize, MidiEvent)],
    frames: usize,
) -> Vec<(usize, MidiEvent)> {
    let mut result = Vec::new();
    for n in 0..frames {
        let events: Vec<MidiEvent> = input
            .iter()
            .filter(|(at, _)| *at == n)
            .map(|(_, e)| *e)
            .collect();
        let mut buffer = buffer(&events);
        chain.process(&mut buffer, &frame(n as f64 / 25.0, true));
        result.extend(buffer.events().iter().map(|e| (n, *e)));
    }
    result
}

#[test]
fn scale_names_follow_scale_order() {
    let names = scale::PARAMS[scale::SCALE].steps;
    assert_eq!(names.len(), Scale::ALL.len());
    for (scale, name) in Scale::ALL.iter().zip(names) {
        assert_eq!(scale.name(), *name);
    }
    for kind in DeviceKind::MIDI_EFFECTS {
        assert!(midi_effect_params(kind).is_some());
    }
    assert!(midi_effect_params(DeviceKind::Eq).is_none());
}

#[test]
fn chord_adds_notes_and_ends_them_after_a_change() {
    let mut chain = MidiChain::new(&[device(DeviceKind::Chord, &[4.0, 7.0, 0.0])], 48_000.0);
    let mut events = buffer(&[on(60, 90)]);
    chain.process(&mut events, &frame(0.0, true));
    assert_eq!(events.events(), [on(60, 90), on(64, 90), on(67, 90)]);
    // A new interval does not change the end of the notes that play.
    chain.set_param(DeviceId(1), 0, 3.0);
    let mut events = buffer(&[off(60)]);
    chain.process(&mut events, &frame(1.0, true));
    assert_eq!(events.events(), [off(60), off(64), off(67)]);
}

#[test]
fn scale_snaps_notes_and_keeps_controls() {
    // D minor: F# goes down to F.
    let mut chain = MidiChain::new(&[device(DeviceKind::Scale, &[2.0, 1.0])], 48_000.0);
    let bend = MidiEvent::Control {
        kind: ControlKind::PitchBend,
        value: 100,
    };
    let mut events = buffer(&[on(66, 80), bend]);
    chain.process(&mut events, &frame(0.0, false));
    assert_eq!(events.events(), [on(65, 80), bend]);
    let mut events = buffer(&[off(66)]);
    chain.process(&mut events, &frame(0.0, false));
    assert_eq!(events.events(), [off(65)]);
}

#[test]
fn arpeggiator_plays_held_notes_on_the_grid() {
    // Up, 1/16 (240 ticks = 6000 frames), one octave, gate 50 %.
    let mut chain = MidiChain::new(
        &[device(DeviceKind::Arpeggiator, &[0.0, 1.0, 1.0, 0.5])],
        48_000.0,
    );
    let input = [
        (0, on(64, 100)),
        (0, on(60, 90)),
        (20_000, off(60)),
        (20_000, off(64)),
    ];
    let events = run(&mut chain, &input, 26_000);
    assert_eq!(
        events,
        [
            (0, on(60, 90)),
            (3_000, off(60)),
            (6_000, on(64, 100)),
            (9_000, off(64)),
            (12_000, on(60, 90)),
            (15_000, off(60)),
            (18_000, on(64, 100)),
            (20_000, off(64)),
        ]
    );
}

#[test]
fn repeat_style_plays_all_held_notes_at_each_step() {
    // Repeat, 1/16 (6000 frames), gate 50 %: two pads repeat together.
    let mut chain = MidiChain::new(
        &[device(DeviceKind::Arpeggiator, &[5.0, 1.0, 1.0, 0.5])],
        48_000.0,
    );
    let input = [
        (0, on(36, 100)),
        (0, on(38, 90)),
        (8_000, off(36)),
        (8_000, off(38)),
    ];
    let events = run(&mut chain, &input, 10_000);
    assert_eq!(
        events,
        [
            (0, on(36, 100)),
            (0, on(38, 90)),
            (3_000, off(36)),
            (3_000, off(38)),
            (6_000, on(36, 100)),
            (6_000, on(38, 90)),
            (8_000, off(36)),
            (8_000, off(38)),
        ]
    );
}

#[test]
fn note_length_ends_notes_after_fixed_time() {
    // 1/8 = 480 ticks = 12000 frames. The input end is ignored.
    let mut chain = MidiChain::new(&[device(DeviceKind::NoteLength, &[2.0])], 48_000.0);
    let events = run(&mut chain, &[(0, on(60, 100)), (10, off(60))], 13_000);
    assert_eq!(events, [(0, on(60, 100)), (12_000, off(60))]);
}

#[test]
fn note_length_gate_scales_the_length() {
    // 1/8 at gate 50 % = 6000 frames.
    let mut chain = MidiChain::new(&[device(DeviceKind::NoteLength, &[2.0, 0.5])], 48_000.0);
    let events = run(&mut chain, &[(0, on(60, 100))], 13_000);
    assert_eq!(events, [(0, on(60, 100)), (6_000, off(60))]);
}

#[test]
fn arpeggiator_swing_delays_each_second_step() {
    // 1/16 = 6000 frames, swing 50 %: the second step starts 3000 frames late.
    let params = [0.0, 1.0, 1.0, 0.25, 0.5, 0.0];
    let mut chain = MidiChain::new(&[device(DeviceKind::Arpeggiator, &params)], 48_000.0);
    let events = run(&mut chain, &[(0, on(60, 90)), (0, on(64, 90))], 13_000);
    let starts: Vec<usize> = events
        .iter()
        .filter(|(_, e)| matches!(e, MidiEvent::NoteOn { .. }))
        .map(|(n, _)| *n)
        .collect();
    assert_eq!(starts, [0, 9_000, 12_000]);
}

#[test]
fn arpeggiator_retrigger_on_note_starts_the_pattern_again() {
    // Up, 1/16, retrigger "Note": a new note at the third step plays the lowest note.
    let params = [0.0, 1.0, 1.0, 0.5, 0.0, 1.0];
    let mut chain = MidiChain::new(&[device(DeviceKind::Arpeggiator, &params)], 48_000.0);
    let input = [(0, on(60, 90)), (0, on(64, 90)), (12_000, on(67, 90))];
    let events = run(&mut chain, &input, 13_000);
    let pitches: Vec<u8> = events
        .iter()
        .filter_map(|(_, e)| match e {
            MidiEvent::NoteOn { pitch, .. } => Some(*pitch),
            _ => None,
        })
        .collect();
    assert_eq!(pitches, [60, 64, 60]);
}

#[test]
fn arpeggiator_swing_while_stopped_alternates_step_lengths() {
    let params = [0.0, 1.0, 1.0, 0.25, 0.5, 0.0];
    let mut chain = MidiChain::new(&[device(DeviceKind::Arpeggiator, &params)], 48_000.0);
    let mut starts = Vec::new();
    for n in 0..19_000 {
        let mut buffer = if n == 0 {
            buffer(&[on(60, 90)])
        } else {
            NoteBuffer::default()
        };
        chain.process(&mut buffer, &frame(0.0, false));
        if buffer
            .events()
            .iter()
            .any(|e| matches!(e, MidiEvent::NoteOn { .. }))
        {
            starts.push(n);
        }
    }
    assert_eq!(starts, [0, 9_000, 12_000]);
}

#[test]
fn velocity_maps_into_range() {
    let mut chain = MidiChain::new(
        &[device(DeviceKind::Velocity, &[64.0, 127.0, 0.0])],
        48_000.0,
    );
    let mut events = buffer(&[on(60, 1), on(61, 127)]);
    chain.process(&mut events, &frame(0.0, false));
    assert_eq!(events.events(), [on(60, 64), on(61, 127)]);
}

#[test]
fn random_keeps_note_ends_with_their_starts() {
    let mut chain = MidiChain::new(&[device(DeviceKind::Random, &[1.0, 12.0, 0.0])], 48_000.0);
    for pitch in 40..80 {
        let mut events = buffer(&[on(pitch, 100)]);
        chain.process(&mut events, &frame(0.0, false));
        let MidiEvent::NoteOn { pitch: to, .. } = events.events()[0] else {
            panic!("a note start");
        };
        assert!(to > pitch && to <= pitch + 12, "up by 1 to 12");
        let mut events = buffer(&[off(pitch)]);
        chain.process(&mut events, &frame(0.0, false));
        assert_eq!(events.events(), [off(to)]);
    }
}

#[test]
fn bypass_change_ends_effect_notes() {
    let mut chain = MidiChain::new(&[device(DeviceKind::Chord, &[12.0, 0.0, 0.0])], 48_000.0);
    let mut events = buffer(&[on(60, 100)]);
    chain.process(&mut events, &frame(0.0, false));
    chain.set_bypass(DeviceId(1), true);
    let mut events = NoteBuffer::default();
    chain.process(&mut events, &frame(0.0, false));
    assert_eq!(events.events(), [off(72)]);
    let mut events = buffer(&[off(60)]);
    chain.process(&mut events, &frame(0.0, false));
    assert_eq!(
        events.events(),
        [off(60)],
        "the bypassed effect passes the end"
    );
}
