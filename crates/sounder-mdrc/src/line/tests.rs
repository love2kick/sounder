use super::*;

const RATE: f64 = 246_312.15;

/// Give the gain of a line for a sine.
fn gain(computer: bool, hz: f64) -> f64 {
    let mut line = Line::new(Clock::Pal, computer);
    let turn = |at: usize| TAU * hz / RATE * at as f64;
    // Whole periods after half a second.
    let start = RATE as usize / 2;
    let count = (RATE / hz * (hz / 4.0).ceil()).round() as usize;
    let mut samples: Vec<f64> = (0..start + count).map(|at| turn(at).sin()).collect();
    line.run(&mut samples);
    let (mut sine, mut cosine) = (0.0, 0.0);
    for (at, sample) in samples.iter().enumerate().skip(start) {
        sine += sample * turn(at).sin();
        cosine += sample * turn(at).cos();
    }
    2.0 * sine.hypot(cosine) / count as f64
}

/// Give the gain of a filter with one pole each for the low-pass and the high-pass.
fn formula(low: f64, high: f64, hz: f64) -> f64 {
    1.0 / (1.0 + (hz / low).powi(2)).sqrt() / (1.0 + (high / hz).powi(2)).sqrt()
}

#[test]
fn the_output_of_the_computer_has_both_corners() {
    for hz in [8.0, 16.0, 100.0, 1_000.0, 5_000.0, 15_915.0, 20_000.0] {
        let level = 20.0 * (gain(true, hz) / formula(COMPUTER_LOW_PASS, 15.9, hz)).log10();
        assert!(level.abs() < 0.3, "{hz} Hz: {level} dB");
    }
}

#[test]
fn without_the_computer_only_the_constant_part_goes() {
    for hz in [5.0, 20.0, 1_000.0, 20_000.0] {
        let level = 20.0 * (gain(false, hz) / formula(1e9, 5.0, hz)).log10();
        assert!(level.abs() < 0.1, "{hz} Hz: {level} dB");
    }
}

#[test]
fn a_constant_part_goes_away_and_the_line_rests() {
    for computer in [false, true] {
        let mut line = Line::new(Clock::Pal, computer);
        let mut samples = vec![1.0; RATE as usize];
        line.run(&mut samples);
        assert!(samples[RATE as usize - 1].abs() < 1e-6);
        assert!(!line.settle());
        line.run(&mut vec![0.0; RATE as usize]);
        assert!(line.settle());
    }
}

#[test]
fn a_step_sounds_as_a_step_of_the_input() {
    for computer in [false, true] {
        let mut stepped = Line::new(Clock::Pal, computer);
        let mut direct = stepped;
        stepped.step(0.5);
        let mut silence = [0.0; 500];
        let mut input = [0.5; 500];
        stepped.run(&mut silence);
        direct.run(&mut input);
        for (stepped, direct) in silence.iter().zip(&input) {
            assert!((stepped - direct).abs() < 1e-12);
        }
    }
}

#[test]
fn the_low_pass_turns_on_without_a_jump() {
    let mut line = Line::new(Clock::Pal, false);
    line.run(&mut [0.8; 10]);
    line.set(Clock::Pal, true);
    let mut samples = [0.8; 10];
    line.run(&mut samples);
    assert!(samples.iter().all(|x| (x - 0.8).abs() < 0.01));
}

#[test]
fn the_noise_floor_is_the_same_for_the_same_seed() {
    let noise = |seed| {
        let mut noise = NoiseFloor::new(seed);
        noise.set_level(1.0);
        let mut samples = vec![0.0; 100_000];
        noise.add(&mut samples);
        samples
    };
    let first = noise(3);
    assert_eq!(noise(3), first);
    let other = noise(4);
    let power = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
    let own = power(&first, &first);
    // Even noise has a third of its peak power. Two chips have nothing in common.
    assert!((own / 1e5 / NOISE_PEAK.powi(2) - 1.0 / 3.0).abs() < 0.01);
    assert!((power(&first, &other) / own).abs() < 0.02);
    assert!((first.iter().sum::<f64>() / 1e5).abs() < 0.01 * NOISE_PEAK);
}

#[test]
fn a_noise_floor_at_0_adds_nothing() {
    let mut noise = NoiseFloor::new(1);
    assert!(noise.is_off());
    let mut samples = [0.25; 10];
    noise.add(&mut samples);
    assert_eq!(samples, [0.25; 10]);
}
