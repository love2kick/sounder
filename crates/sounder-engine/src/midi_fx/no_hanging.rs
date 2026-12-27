//! No note hangs: random notes, changes of all values, bypasses, stops, jumps, and effects that come,
//! go and change their places. At the end each note that came out has its end.

use sounder_core::midi::MidiEvent;
use sounder_model::{DeviceId, DeviceKind, DeviceModel, Random};
use sounder_model::{RackChain, RackModel};

use super::tests::device;
use super::{MidiChain, midi_effect_params};
use crate::clip::TransportFrame;
use crate::midi::NoteBuffer;

fn below(random: &mut Random, count: usize) -> usize {
    (random.next_f64() * count as f64) as usize % count
}

/// Make an effect with random values for the parameters.
fn effect(random: &mut Random, id: u32) -> DeviceModel {
    let kind = DeviceKind::MIDI_EFFECTS[below(random, DeviceKind::MIDI_EFFECTS.len())];
    let infos = midi_effect_params(kind).unwrap();
    let values = infos.iter().map(|info| match below(random, 3) {
        0 => info.from_normalized(random.next_f64() as f32),
        _ => info.default,
    });
    let values: Vec<f32> = values.collect();
    let mut model = device(kind, &values);
    model.id = DeviceId(id);
    model
}

/// Put some effects into two chains of a MIDI rack.
fn rack(id: u32, chains: [Vec<DeviceModel>; 2]) -> DeviceModel {
    let mut model = device(DeviceKind::MidiRack, &[]);
    model.id = DeviceId(id);
    let chains = chains.map(|devices| RackChain {
        devices,
        ..RackChain::new("chain")
    });
    model.rack = Some(Box::new(RackModel {
        chains: chains.into(),
        ..RackModel::default()
    }));
    model
}

/// What sounds after the chain: the starts and the ends of the output.
#[derive(Default)]
struct Sounding {
    notes: u128,
}

impl Sounding {
    fn take(&mut self, events: &NoteBuffer) {
        for event in events.events() {
            match event {
                MidiEvent::NoteOn { pitch, .. } => self.notes |= 1 << pitch,
                MidiEvent::NoteOff { pitch, .. } => self.notes &= !(1 << pitch),
                MidiEvent::Control { .. } => {}
            }
        }
    }
}

/// Run one series of random events. Give the notes that sound after the end of all keys.
fn series(seed: u64) -> u128 {
    let mut random = Random::new(seed);
    let mut ids = 0;
    let mut next = |random: &mut Random| {
        ids += 1;
        effect(random, ids)
    };
    let mut models: Vec<DeviceModel> = (0..1 + below(&mut random, 4))
        .map(|_| next(&mut random))
        .collect();
    if below(&mut random, 3) == 0 {
        let chains = [
            vec![next(&mut random)],
            vec![next(&mut random), next(&mut random)],
        ];
        let place = below(&mut random, models.len());
        models.insert(place, rack(1_000, chains));
    }
    let rate = 4_800.0;
    let mut chain = MidiChain::new(&models, rate);
    let (mut held, mut sounding) = (0_u128, Sounding::default());
    let mut frame = TransportFrame {
        playing: below(&mut random, 2) == 0,
        position: 0.0,
        generation: 0,
        samples_per_tick: 2.5,
        loop_start: None,
        read_ahead: 0.0,
        tempo_generation: 0,
    };
    // The longest note of a note length has 48 000 frames, and two of them can be in a row.
    for n in 0..130_000 {
        let mut events = NoteBuffer::default();
        // More than 32 keys come up in some frames: a frame has room for 64 events.
        let is_end = (24_000..24_010).contains(&n);
        if is_end || n < 24_000 && n % 20 == 0 && below(&mut random, 300) == 0 {
            // A stop of the clip and the keys: many notes end at once.
            let down = held;
            for pitch in (0..128).filter(|n| down & (1 << n) != 0).take(32) {
                held &= !(1 << pitch);
                events.note_off(pitch);
            }
        } else if n < 24_000 && n % 20 == 0 {
            match below(&mut random, 40) {
                0..=9 => {
                    for _ in 0..1 + below(&mut random, 6) {
                        let pitch = 24 + below(&mut random, 90) as u8;
                        // Sometimes a key starts again without an end.
                        if held & (1 << pitch) == 0 || below(&mut random, 4) == 0 {
                            held |= 1 << pitch;
                            events.note_on(pitch, 1 + below(&mut random, 127) as u8);
                        }
                    }
                }
                10..=26 => {
                    let pitch = 24 + below(&mut random, 90) as u8;
                    if held & (1 << pitch) != 0 {
                        held &= !(1 << pitch);
                        events.note_off(pitch);
                    }
                }
                27..=31 => {
                    let place = below(&mut random, models.len());
                    let model = &mut models[place];
                    if let Some(infos) = midi_effect_params(model.kind) {
                        let index = below(&mut random, infos.len());
                        model.params[index] =
                            infos[index].from_normalized(random.next_f64() as f32);
                        chain.set_param(model.id, index, model.params[index]);
                    }
                }
                32 | 33 => {
                    let place = below(&mut random, models.len());
                    let model = &mut models[place];
                    model.bypass = !model.bypass;
                    chain.set_bypass(model.id, model.bypass);
                }
                34 => frame.playing = !frame.playing,
                35 => {
                    frame.position = (random.next_f64() * 8_000.0).floor();
                    frame.generation += 1;
                }
                36 => {
                    let place = below(&mut random, models.len());
                    match below(&mut random, 3) {
                        0 if models.len() > 1 => {
                            models.remove(place);
                        }
                        1 => models.insert(place, next(&mut random)),
                        _ => models.swap(0, place),
                    }
                    let old = std::mem::replace(&mut chain, MidiChain::new(&models, rate));
                    if !chain.take_state_from(&old) {
                        // The track ends all notes (`TrackNode::end_lost_notes`).
                        sounding.notes = 0;
                    }
                }
                _ => {}
            }
        }
        if n >= 24_000 {
            frame.playing = n < 24_020;
        }
        if n == 24_000 {
            // "Hold" keeps a note on purpose, also one that ends after the stop of the song.
            let racks = models.iter().filter_map(|m| m.rack.as_ref());
            let inside = racks.flat_map(|rack| rack.chains.iter().flat_map(|c| &c.devices));
            let all = models.iter().chain(inside);
            for model in all.filter(|m| m.kind == DeviceKind::Arpeggiator) {
                chain.set_param(model.id, super::arp::HOLD, 0.0);
            }
        }
        chain.process(&mut events, &frame);
        sounding.take(&events);
        if frame.playing {
            frame.position += 1.0 / frame.samples_per_tick;
        }
    }
    if sounding.notes != 0 {
        let kinds: Vec<_> = models.iter().map(|m| (m.kind, m.bypass)).collect();
        println!("{seed}: {:#x} {kinds:?}", sounding.notes);
    }
    sounding.notes
}

#[test]
fn each_note_has_its_end() {
    let hanging: Vec<u64> = (1..=400).filter(|seed| series(*seed) != 0).collect();
    assert_eq!(hanging, [0_u64; 0]);
}
