use super::*;

/// The first 32 values after the start, from the recurrence `s[n] = s[n - 23] ^ s[n - 18]` of the
/// bits, not from the register.
const FIRST: [u32; 32] = [
    0xFE, 0xFE, 0xFC, 0xFC, 0xFC, 0xF8, 0xF8, 0xF8, 0xF8, 0xF0, 0xF0, 0xE0, 0xE0, 0xE0, 0xC0, 0xC0,
    0xC0, 0xC0, 0x81, 0x81, 0x03, 0x03, 0x03, 0x06, 0x06, 0x04, 0x04, 0x0C, 0x08, 0x18, 0x18, 0x18,
];

/// The steps until the register has the same value again.
const LENGTH: u32 = (1 << 23) - 1;

#[test]
fn the_first_values_are_the_calculated_ones() {
    let mut noise = Noise::new();
    assert_eq!(noise.lines(), 0xFF0);
    let values = FIRST.map(|_| {
        noise.step();
        noise.lines()
    });
    assert_eq!(values, FIRST.map(|value| value << 4));
}

#[test]
fn the_noise_repeats_after_all_states() {
    let start = Noise::new().register;
    let mut noise = Noise::new();
    let steps = (1..=LENGTH).find(|_| {
        noise.step();
        noise.register == start
    });
    assert_eq!(steps, Some(LENGTH));
}

#[test]
fn a_register_without_a_one_stops_and_a_new_start_runs_again() {
    let mut noise = Noise::new();
    for _ in 0..23 {
        noise.pull(0);
        noise.step();
    }
    assert_eq!(noise.register, 0);
    noise.step();
    assert_eq!(noise.lines(), 0);
    noise = Noise::new();
    for _ in 0..23 {
        noise.step();
    }
    assert_ne!(noise.lines(), 0);
}

#[test]
fn a_line_at_0_pulls_only_its_own_bit() {
    let mut noise = Noise::new();
    noise.pull(0xFFF & !(1 << 11));
    assert_eq!(noise.register, REGISTER & !(1 << 20));
    noise.pull(0xFF0);
    assert_eq!(noise.lines(), 0x7F0);
}
