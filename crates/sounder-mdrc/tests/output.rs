//! The whole chip with its filter: safe at each setting, silent after the notes, and its speed.

use std::time::Instant;

use sounder_core::denormal::flush_denormals;
use sounder_mdrc::{ChipBank, Clock, OutputRegisters, Version, VoiceRegisters, Waves};

const RATE: f64 = 48_000.0;

/// A small generator with a fixed start.
struct Dice(u32);

impl Dice {
    fn roll(&mut self, count: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 12) % count
    }

    fn voice(&mut self) -> VoiceRegisters {
        VoiceRegisters {
            frequency: self.roll(65_536) as u16,
            pulse_width: self.roll(4_096) as u16,
            waves: Waves::from_bits(self.roll(16) as u8),
            ring: self.roll(4) == 0,
            sync: self.roll(4) == 0,
            test: self.roll(16) == 0,
            gate: self.roll(8) != 0,
            sustain: 15,
            ..VoiceRegisters::default()
        }
    }

    fn output(&mut self) -> OutputRegisters {
        OutputRegisters {
            cutoff: self.roll(2_048) as u16,
            resonance: self.roll(16) as u8,
            routes: [(); 3].map(|()| self.roll(4) != 0),
            low: self.roll(2) == 0,
            band: self.roll(2) == 0,
            high: self.roll(2) == 0,
            volume: 15 - self.roll(4) as u8,
            volume_clicks: self.roll(2) == 0,
            computer_output: self.roll(2) == 0,
            character: self.roll(201) as f32 / 100.0 - 1.0,
            noise_floor: self.roll(2) as f32,
        }
    }
}

#[test]
fn random_settings_for_60_seconds_stay_in_range_and_end_in_silence() {
    let mut dice = Dice(1);
    for version in Version::ALL {
        let mut bank = ChipBank::new(1, version, RATE);
        let mut left = [0.0; 64];
        let mut right = [0.0; 64];
        let mut highest = 0.0_f32;
        for _ in 0..(30.0 * RATE / 64.0) as usize {
            let chip = bank.chip_mut(0).expect("the bank has a chip");
            chip.set_output(dice.output());
            if dice.roll(8) == 0 {
                (0..3).for_each(|voice| chip.set_voice(voice, dice.voice()));
            }
            bank.render(&mut left, &mut right);
            assert!(left.iter().all(|x| x.is_finite()));
            highest = left.iter().fold(highest, |highest, x| highest.max(x.abs()));
        }
        println!("{version:?}: highest sample {highest:.2}");
        assert!((0.5..12.0).contains(&highest));
        let chip = bank.chip_mut(0).expect("the bank has a chip");
        (0..3).for_each(|voice| chip.set_voice(voice, VoiceRegisters::default()));
        chip.set_output(OutputRegisters {
            noise_floor: 0.0,
            ..dice.output()
        });
        let mut left = vec![0.0; RATE as usize * 3 / 2];
        let mut right = left.clone();
        bank.render(&mut left, &mut right);
        assert!(left[left.len() - 1_000..].iter().all(|x| *x == 0.0));
        assert!(bank.chip_mut(0).is_some_and(|chip| chip.is_resting()));
    }
}

/// Measure the time of each block of 512 frames while all chips play and all cutoffs move.
///
/// `cargo test --release -p sounder-mdrc --test output -- --ignored --nocapture`
#[test]
#[ignore = "a measurement, only useful in a release build"]
fn block_times() {
    const FRAMES: usize = 512;
    flush_denormals();
    let block = FRAMES as f64 / RATE * 1e6;
    for chips in [1, 8] {
        for version in Version::ALL {
            let mut bank = ChipBank::new(chips, version, RATE);
            let mut left = [0.0; FRAMES];
            let mut right = [0.0; FRAMES];
            let mut times = vec![f64::MAX; 1_000];
            // The computer does other work too, so each block counts with the best of five times.
            for _ in 0..5 {
                for (step, best) in (0..).zip(&mut times) {
                    let start = Instant::now();
                    // 8 control blocks of 64 frames. Every 16 blocks new notes start.
                    let parts = left.chunks_mut(64).zip(right.chunks_mut(64));
                    for ((left, right), part) in parts.zip(0..) {
                        control(&mut bank, chips, step, part);
                        bank.render(left, right);
                    }
                    *best = best.min(start.elapsed().as_secs_f64() * 1e6);
                }
            }
            times.sort_by(f64::total_cmp);
            let average = times.iter().sum::<f64>() / times.len() as f64;
            let [middle, high, highest] = [500, 990, 999].map(|at| times[at]);
            println!(
                "{chips} chips, {version:?}: average {average:.0} µs ({:.2} %), middle \
                 {middle:.0}, 99 % {high:.0}, highest {highest:.0} µs ({:.2} %)",
                100.0 * average / block,
                100.0 * highest / block,
            );
        }
    }
}

/// Set all registers as a control block of an instrument does.
fn control(bank: &mut ChipBank, chips: usize, step: u16, part: u16) {
    for index in 0..chips {
        let Some(chip) = bank.chip_mut(index) else {
            return;
        };
        let waves = [Waves::PULSE, Waves::SAW | Waves::PULSE, Waves::NOISE];
        for (voice, waves) in waves.into_iter().enumerate() {
            let registers = VoiceRegisters {
                frequency: Clock::Pal.register(110.0 * (voice + index + 1) as f64),
                pulse_width: 1_000 + step % 2_000,
                waves,
                gate: step % 16 != 15 || part != 7,
                attack: 2,
                decay: 9,
                sustain: 10,
                release: 8,
                ..VoiceRegisters::default()
            };
            chip.set_voice(voice, registers);
        }
        chip.set_output(OutputRegisters {
            cutoff: 300 + (step * 8 + part) % 1_700,
            resonance: 12,
            routes: [true; 3],
            low: true,
            computer_output: true,
            ..OutputRegisters::default()
        });
    }
}
