use super::*;
use crate::{OutputRegisters, VoiceRegisters, Waves};

const RATE: f64 = 48_000.0;

/// Give settings of the output from the number of the event. In some events all voices go past the
/// filter, and in the last 20 events there is no noise floor, so the chips can rest.
fn output(event: u32) -> OutputRegisters {
    let mix = event.wrapping_mul(0x9E37_79B9);
    OutputRegisters {
        cutoff: (mix >> 13) as u16,
        resonance: (mix >> 8 & 15) as u8,
        routes: [mix & 3 != 0, mix & 5 == 5, event % 7 < 5],
        low: event % 3 != 1,
        band: event % 4 == 1,
        high: event % 5 == 2,
        volume: if event % 9 == 4 {
            0
        } else {
            (mix >> 20 & 15) as u8
        },
        volume_clicks: event % 8 < 5,
        computer_output: event % 6 < 4,
        character: (event % 5) as f32 / 2.0 - 1.0,
        noise_floor: if event < 40 && event % 10 > 7 {
            0.5
        } else {
            0.0
        },
    }
}

/// Set the voices of a chip from the number of the event. The numbers cover all waves, ring
/// modulation, sync, the test bit, short and long envelopes and closed gates, and all settings of
/// the output.
fn play(bank: &mut ChipBank, event: u32) {
    for chip in 0..2 {
        let Some(chip) = bank.chip_mut(chip) else {
            return;
        };
        chip.set_envelope_fault(event % 5 == 3);
        chip.set_output(output(event));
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

/// Render 60 events of 700 frames and one second of silence in blocks of `block` frames.
fn render(version: Version, clock: Clock, rate: f64, block: usize) -> Vec<f32> {
    let mut bank = ChipBank::new(2, version, rate);
    bank.set_clock(clock);
    bank.set_levels(1, [0.2, 0.7]);
    let mut all = Vec::new();
    for event in 0..61 {
        let frames = if event < 60 { 700 } else { rate as usize };
        // The event 63 closes all gates.
        play(&mut bank, if event < 60 { event } else { 63 });
        let mut left = vec![0.0; frames];
        let mut right = vec![0.0; frames];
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
        // Both chips rest at the end: the check covers the way into the rest.
        assert_eq!(whole[whole.len() - 1], 0);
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

#[test]
fn a_clock_change_keeps_the_cutoff_in_hz() {
    // The rate of the chips is 4 % higher with NTSC: without the change the level would move.
    let level = |clock: Clock| {
        let mut bank = ChipBank::new(1, Version::Mos8580, RATE);
        bank.set_clock(clock);
        let chip = bank.chip_mut(0).unwrap();
        chip.set_output(OutputRegisters {
            cutoff: 100,
            routes: [true; 3],
            low: true,
            ..OutputRegisters::default()
        });
        let voice = VoiceRegisters {
            frequency: clock.register(1_800.0),
            waves: Waves::TRIANGLE,
            gate: true,
            sustain: 15,
            ..VoiceRegisters::default()
        };
        chip.set_voice(0, voice);
        let mut left = vec![0.0; 24_000];
        let mut right = left.clone();
        bank.render(&mut left, &mut right);
        let sum: f32 = left[12_000..].iter().map(|x| x * x).sum();
        10.0 * sum.log10()
    };
    let difference = level(Clock::Pal) - level(Clock::Ntsc);
    assert!(difference.abs() < 0.02, "{difference} dB");
}

#[test]
fn the_limit_keeps_the_usual_samples_and_stops_the_high_ones() {
    let mut quiet = [0.0, -0.7, 1.19, -1.2];
    limit(&mut quiet);
    assert_eq!(quiet, [0.0, -0.7, 1.19, -1.2]);
    let mut loud = [0.5, 1.21, -1.5, 3.0, -11.0];
    limit(&mut loud);
    assert_eq!(loud[0], 0.5);
    assert!((loud[1] - 1.21).abs() < 0.001, "no step at the start");
    assert!(loud[1] < -loud[2] && -loud[2] < loud[3] && loud[3] < -loud[4]);
    assert!(-loud[4] < HIGHEST);
}

#[test]
fn a_level_glide_moves_in_small_steps_to_its_target() {
    let mut levels = Levels::new([1.0, 0.0]);
    levels.target = [0.0, 0.5];
    levels.left = LEVEL_GLIDE;
    let ones = vec![1.0; LEVEL_GLIDE as usize + 10];
    let (mut left, mut right) = (vec![0.0; ones.len()], vec![0.0; ones.len()]);
    levels.add(&ones, [&mut left, &mut right]);
    let step = |x: &[f32]| (x.windows(2).map(|x| (x[1] - x[0]).abs())).fold(0.0, f32::max);
    assert!(step(&left) < 0.0015 && step(&right) < 0.0015);
    assert_eq!((left[ones.len() - 1], right[ones.len() - 1]), (0.0, 0.5));
}
