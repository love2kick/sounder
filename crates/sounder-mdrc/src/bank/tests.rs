use super::*;
use crate::{VoiceRegisters, Waves};

const RATE: f64 = 48_000.0;

/// Set the voices of a chip from the number of the event. The numbers cover all waves, ring
/// modulation, sync, the test bit, short and long envelopes and closed gates.
fn play(bank: &mut ChipBank, event: u32) {
    for chip in 0..2 {
        let Some(chip) = bank.chip_mut(chip) else {
            return;
        };
        chip.set_envelope_fault(event % 5 == 3);
        for voice in 0..3_u32 {
            let mix = (event * 3 + voice).wrapping_mul(2_654_435_761);
            let registers = VoiceRegisters {
                frequency: (mix >> 16) as u16,
                pulse_width: (mix >> 7) as u16,
                waves: Waves::from_bits((mix >> 12) as u8),
                ring: mix & 1 != 0,
                sync: mix & 6 == 6,
                test: mix >> 3 & 7 == 7,
                gate: event % 4 != 3 && mix >> 9 & 3 != 0,
                attack: (mix >> 5 & 3) as u8,
                decay: (mix >> 11 & 7) as u8,
                sustain: (mix >> 20 & 15) as u8,
                release: (mix >> 25 & 3) as u8,
            };
            chip.set_voice(voice as usize, registers);
        }
    }
}

/// Render 60 events of 700 frames in blocks of `block` frames.
fn render(version: Version, clock: Clock, rate: f64, block: usize) -> Vec<f32> {
    let mut bank = ChipBank::new(2, version, rate);
    bank.set_clock(clock);
    bank.set_levels(1, [0.2, 0.7]);
    let mut all = Vec::new();
    for event in 0..60 {
        play(&mut bank, event);
        let mut left = vec![0.0; 700];
        let mut right = vec![0.0; 700];
        for (left, right) in left.chunks_mut(block).zip(right.chunks_mut(block)) {
            bank.render(left, right);
        }
        all.append(&mut left);
        all.append(&mut right);
    }
    all
}

#[test]
fn the_block_size_does_not_change_a_bit() {
    for (version, clock, rate) in [
        (Version::Mos6581, Clock::Pal, RATE),
        (Version::Mos8580, Clock::Ntsc, 44_100.0),
        (Version::Mos6581, Clock::Ntsc, 192_000.0),
    ] {
        let bits = |block| -> Vec<u32> {
            let out = render(version, clock, rate, block);
            out.iter().map(|x| x.to_bits()).collect()
        };
        let whole = bits(512);
        assert!(whole.iter().any(|x| *x != 0));
        for block in [1, 7, 64, 700] {
            assert!(bits(block) == whole, "{version:?} {clock:?} block {block}");
        }
    }
}

#[test]
fn the_levels_place_a_chip_left_and_right() {
    let mut bank = ChipBank::new(1, Version::Mos8580, RATE);
    bank.set_levels(0, [0.25, 1.0]);
    // An index without a chip does nothing.
    bank.set_levels(1, [9.0; 2]);
    assert!(bank.chip_mut(1).is_none());
    let voice = VoiceRegisters {
        frequency: Clock::Pal.register(440.0),
        waves: Waves::SAW,
        gate: true,
        sustain: 15,
        ..VoiceRegisters::default()
    };
    bank.chip_mut(0).unwrap().set_voice(0, voice);
    let mut left = [0.0; 1_000];
    let mut right = [0.0; 1_000];
    bank.render(&mut left, &mut right);
    assert!(right.iter().any(|x| x.abs() > 0.2));
    for (left, right) in left.iter().zip(&right) {
        assert!((left * 4.0 - right).abs() < 1e-5);
    }
}

#[test]
fn a_clock_change_moves_the_pitch_of_the_same_register() {
    let mut bank = ChipBank::new(1, Version::Mos8580, RATE);
    let voice = VoiceRegisters {
        frequency: 20_000,
        waves: Waves::TRIANGLE,
        gate: true,
        sustain: 15,
        ..VoiceRegisters::default()
    };
    bank.chip_mut(0).unwrap().set_voice(0, voice);
    let mut rises = |clock| {
        bank.set_clock(clock);
        let mut left = vec![0.0; 48_000];
        let mut right = vec![0.0; 48_000];
        bank.render(&mut left, &mut right);
        // Without the first 10 ms: the start has small ripples around 0.
        let rises = left[480..].windows(2).filter(|x| x[0] < 0.0 && x[1] >= 0.0);
        rises.count() as f64 / 0.99
    };
    for clock in [Clock::Pal, Clock::Ntsc, Clock::Pal] {
        let frequency = clock.frequency(20_000);
        let found = rises(clock);
        assert!((found - frequency).abs() < 3.0, "{found} for {frequency}");
    }
}
