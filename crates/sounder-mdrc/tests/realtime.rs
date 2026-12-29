//! Real-time safety: the chips must not allocate or free memory on the audio thread.
//!
//! The check runs only in debug builds: the feature `disable_release` of `assert_no_alloc`
//! removes it from release builds.
#![cfg(debug_assertions)]

use assert_no_alloc::{AllocDisabler, assert_no_alloc};
use sounder_mdrc::{ChipBank, Clock, OutputRegisters, Version, VoiceRegisters, Waves};

#[global_allocator]
static ALLOCATOR: AllocDisabler = AllocDisabler;

#[test]
fn render_and_all_changes_run_without_allocation() {
    let mut bank = ChipBank::new(8, Version::Mos6581, 44_100.0);
    let mut left = [0.0; 512];
    let mut right = [0.0; 512];
    let mut peak = 0.0_f32;
    assert_no_alloc(|| {
        for event in 0..64_u8 {
            // The first use of the other version and of the other clock is here.
            let (version, clock) = if event % 8 < 4 {
                (Version::Mos6581, Clock::Pal)
            } else {
                (Version::Mos8580, Clock::Ntsc)
            };
            bank.set_clock(clock);
            for index in 0..8 {
                bank.set_levels(index, [0.1, 0.2]);
                let Some(chip) = bank.chip_mut(index) else {
                    continue;
                };
                chip.set_version(version);
                chip.set_envelope_fault(event % 3 == 0);
                chip.set_output(OutputRegisters {
                    cutoff: 30 * u16::from(event),
                    resonance: event % 16,
                    routes: [event % 2 == 0, event % 3 != 0, true],
                    low: event % 3 != 0,
                    band: event % 4 == 0,
                    high: event % 5 == 0,
                    volume: 15 - event % 4,
                    volume_clicks: event % 6 < 3,
                    computer_output: event % 12 < 6,
                    character: f32::from(event) / 32.0 - 1.0,
                    noise_floor: f32::from(event % 5) / 4.0,
                });
                for voice in 0..3 {
                    let registers = VoiceRegisters {
                        frequency: 1_000 * (u16::from(event) + 1),
                        pulse_width: 64 * u16::from(event),
                        waves: Waves::from_bits(event + voice),
                        ring: event % 2 == 0,
                        sync: event % 5 == 0,
                        test: event % 7 == 0,
                        gate: event % 16 < 12,
                        sustain: 12,
                        ..VoiceRegisters::default()
                    };
                    chip.set_voice(usize::from(voice), registers);
                }
            }
            bank.render(&mut left, &mut right);
            peak = left.iter().fold(peak, |peak, x| peak.max(x.abs()));
        }
    });
    assert!(peak > 0.05);
}
