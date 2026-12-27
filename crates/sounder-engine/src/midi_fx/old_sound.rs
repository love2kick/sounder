//! The effects of older projects give the same events as before phase 179: random notes while the
//! old values move, the transport stops, jumps and changes its tempo, and the bypass goes on and off.
//!
//! The numbers in the tests come from the code before that phase. The only difference is on
//! purpose: the notes that went on without an end in the old code have one now.

use sounder_core::midi::{ControlKind, MidiEvent, NoteOffsets};
use sounder_model::{DeviceId, DeviceKind, Random};

use super::tests::device;
use super::{MidiChain, midi_effect_params};
use crate::clip::TransportFrame;
use crate::midi::NoteBuffer;

/// The number of parameters of each effect before phase 179.
const OLD_VALUES: [(DeviceKind, usize); 6] = [
    (DeviceKind::Arpeggiator, 6),
    (DeviceKind::Chord, 3),
    (DeviceKind::Scale, 2),
    (DeviceKind::NoteLength, 2),
    (DeviceKind::Velocity, 3),
    (DeviceKind::Random, 3),
];

/// Add a number to a hash (FNV-1a).
fn add(hash: &mut u64, number: u64) {
    for byte in number.to_le_bytes() {
        *hash = (*hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }
}

fn below(random: &mut Random, count: usize) -> usize {
    (random.next_f64() * count as f64) as usize % count
}

/// Run a chain of effects over 400 000 frames of random notes and changes. Give a hash of all
/// events with their frames, and the number of events. `full` gives the devices all present
/// values, not only the old ones.
fn hash(kinds: &[DeviceKind], full: bool) -> (u64, usize) {
    let old = |kind| (OLD_VALUES.iter().find(|(k, _)| *k == kind)).map_or(0, |(_, count)| *count);
    let models: Vec<_> = (kinds.iter().enumerate())
        .map(|(n, kind)| {
            let infos = midi_effect_params(*kind).unwrap();
            let values = infos.iter().map(|info| info.default);
            let count = if full { infos.len() } else { old(*kind) };
            let mut model = device(*kind, &values.take(count).collect::<Vec<_>>());
            model.id = DeviceId(n as u32 + 1);
            model
        })
        .collect();
    let mut chain = MidiChain::new(&models, 48_000.0);
    let mut random = Random::new(179);
    let mut held = [false; 128];
    let (mut hash, mut count) = (0xcbf2_9ce4_8422_2325_u64, 0);
    let mut frame = TransportFrame {
        playing: true,
        position: 0.0,
        generation: 0,
        samples_per_tick: 25.0,
        loop_start: None,
        read_ahead: 0.0,
        tempo_generation: 0,
    };
    for n in 0..400_000_u64 {
        let mut events = NoteBuffer::default();
        if n % 40 == 0 {
            match below(&mut random, 160) {
                0..=19 => {
                    for _ in 0..1 + below(&mut random, 3) {
                        let pitch = 36 + below(&mut random, 48);
                        if !held[pitch] {
                            held[pitch] = true;
                            events.set_tag(
                                NoteOffsets {
                                    pan: pitch as i8,
                                    ..NoteOffsets::default()
                                }
                                .into(),
                            );
                            events.note_on(pitch as u8, 1 + below(&mut random, 127) as u8);
                        }
                    }
                }
                20..=69 => {
                    let pitch = 36 + below(&mut random, 48);
                    if held[pitch] {
                        held[pitch] = false;
                        events.note_off(pitch as u8);
                    }
                }
                70..=79 => {
                    let place = below(&mut random, kinds.len());
                    let index = below(&mut random, old(kinds[place]));
                    let info = midi_effect_params(kinds[place]).unwrap()[index];
                    let value = info.from_normalized(random.next_f64() as f32);
                    chain.set_param(DeviceId(place as u32 + 1), index, value);
                }
                80 => {
                    let id = DeviceId(below(&mut random, kinds.len()) as u32 + 1);
                    chain.set_bypass(id, random.next_f64() < 0.3);
                }
                81 => frame.playing = !frame.playing,
                82 => {
                    frame.position = (random.next_f64() * 20_000.0).floor();
                    frame.generation += 1;
                }
                83 => frame.samples_per_tick = 10.0 + random.next_f64() * 30.0,
                84 => {
                    // A stop of a clip: all notes end.
                    for (pitch, held) in held.iter_mut().enumerate() {
                        if std::mem::take(held) {
                            events.note_off(pitch as u8);
                        }
                    }
                }
                85 => events.push(MidiEvent::Control {
                    kind: ControlKind::Cc(1),
                    value: below(&mut random, 128) as u16,
                }),
                _ => {}
            }
        }
        chain.process(&mut events, &frame);
        // The old code lost these ends, and the notes went on without an end.
        for node in &mut chain.nodes {
            (node.late_ends, node.passed) = (0, 0);
        }
        for (event, tag) in events.with_tags() {
            count += 1;
            let parts = match event {
                MidiEvent::NoteOn { pitch, velocity } => [1, pitch.into(), velocity.into()],
                MidiEvent::NoteOff { pitch, .. } => [2, pitch.into(), 0],
                MidiEvent::Control { value, .. } => [3, value.into(), 0],
            };
            add(&mut hash, n);
            parts.iter().for_each(|part| add(&mut hash, *part));
            add(&mut hash, tag.offsets.pan as u64);
        }
        if frame.playing {
            frame.position += 1.0 / frame.samples_per_tick;
        }
    }
    (hash, count)
}

#[test]
fn old_devices_give_the_same_events() {
    super::pitches::old_repeats::IS_OLD.set(true);
    use DeviceKind::{Arpeggiator, Chord, NoteLength, Random, Scale, Velocity};
    let wanted: [(&[DeviceKind], u64, usize); 9] = [
        (&[Arpeggiator], 0xb6da_17f9_1752_ff5c, 1_976),
        (&[Chord], 0xee91_9a3e_cb14_9090, 10_286),
        (&[Scale], 0x800a_75ff_b389_e747, 3_907),
        (&[NoteLength], 0x0f2a_5fc5_187b_1846, 3_802),
        (&[Velocity], 0xa063_1a44_05ea_affa, 3_750),
        (&[Random], 0xfb0c_8282_b58b_bec7, 3_907),
        (
            &[Chord, Arpeggiator, NoteLength],
            0x8ddf_bd1d_844c_995d,
            4_727,
        ),
        (&[Scale, Random, Velocity], 0xf8d4_e194_beda_378f, 3_850),
        (
            &[Arpeggiator, Chord, Scale, Velocity],
            0x1227_1d05_4be5_c42c,
            5_836,
        ),
    ];
    for (kinds, number, count) in wanted {
        for full in [false, true] {
            let result = hash(kinds, full);
            assert_eq!(result, (number, count), "{kinds:?} {full}");
        }
    }
}
