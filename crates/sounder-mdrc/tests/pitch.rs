//! The pitch at the output for all notes, both clocks and the usual sample rates.

use sounder_mdrc::{ChipBank, Clock, Version, VoiceRegisters, Waves};

/// Give the frequency of a triangle with this register, from its first and last rise through 0.
fn measured(clock: Clock, rate: f64, register: u16, seconds: f64) -> f64 {
    let mut bank = ChipBank::new(1, Version::Mos8580, rate);
    bank.set_clock(clock);
    let voice = VoiceRegisters {
        frequency: register,
        waves: Waves::TRIANGLE,
        gate: true,
        sustain: 15,
        ..VoiceRegisters::default()
    };
    bank.chip_mut(0)
        .expect("the bank has a chip")
        .set_voice(0, voice);
    let mut left = vec![0.0; (seconds * rate) as usize];
    let mut right = left.clone();
    bank.render(&mut left, &mut right);
    // The attack ends after 2.3 ms. The high-pass of the output needs more time to come to rest,
    // which moves the first zeros of a low note.
    let start = (0.4 * seconds * rate) as usize;
    let rises: Vec<f64> = (start..left.len())
        .filter(|at| left[at - 1] < 0.0 && left[*at] >= 0.0)
        .map(|at| at as f64 - f64::from(left[at] / (left[at] - left[at - 1])))
        .collect();
    let time = (rises[rises.len() - 1] - rises[0]) / rate;
    (rises.len() - 1) as f64 / time
}

#[test]
fn each_note_has_its_pitch() {
    for clock in [Clock::Pal, Clock::Ntsc] {
        for rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            for note in 0..128 {
                let hz = 440.0 * 2.0_f64.powf(f64::from(note - 69) / 12.0);
                if hz > clock.frequency(u16::MAX) {
                    // The chip has no register for the notes above its range.
                    assert!(note > 106, "note {note}");
                    continue;
                }
                let seconds = if note < 45 { 0.8 } else { 0.15 };
                let found = measured(clock, rate, clock.register(hz), seconds);
                // One register step, and the error of the measurement.
                let limit = clock.frequency(1) + hz * 2e-4;
                assert!(
                    (found - hz).abs() < limit,
                    "note {note} at {rate}: {found} for {hz}"
                );
            }
        }
    }
}
