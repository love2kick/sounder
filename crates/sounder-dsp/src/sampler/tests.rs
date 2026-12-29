use super::*;
use crate::param::defaults;

const RATE: f32 = 48_000.0;

/// A sample with a 480 Hz sine (100 samples for each cycle at 48 kHz), one second long.
fn sine_sample() -> Arc<AudioBuffer> {
    let samples = (0..48_000)
        .map(|n| (std::f32::consts::TAU * n as f32 / 100.0).sin() * 0.5)
        .collect();
    Arc::new(AudioBuffer::new(48_000, vec![samples]))
}

fn sampler() -> Sampler {
    Sampler::new(RATE, &defaults(&PARAMS), Some(sine_sample()))
}

fn render(sampler: &mut Sampler, samples: usize) -> Vec<f32> {
    (0..samples).map(|_| sampler.next_frame().0).collect()
}

fn rising_zero_crossings(samples: &[f32]) -> usize {
    samples
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count()
}

#[test]
fn root_note_plays_original_pitch() {
    let mut sampler = sampler();
    sampler.note_on(60, 127);
    let samples = render(&mut sampler, 24_000);
    let cycles = rising_zero_crossings(&samples);
    assert!((238..=241).contains(&cycles), "cycles {cycles}");
}

#[test]
fn octave_up_doubles_pitch_and_halves_length() {
    let mut sampler = sampler();
    sampler.note_on(72, 127);
    let samples = render(&mut sampler, 24_000);
    let cycles = rising_zero_crossings(&samples);
    assert!((476..=481).contains(&cycles), "cycles {cycles}");
    render(&mut sampler, 1_000);
    assert_eq!(sampler.active_voices(), 0, "the sample ended after 0.5 s");
}

#[test]
fn sample_end_has_no_click() {
    let mut sampler = sampler();
    sampler.note_on(60, 127);
    let samples = render(&mut sampler, 49_000);
    let max_step = samples
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    // The sine moves at most 0.5 * 2 * pi / 100 = 0.032 for each sample.
    assert!(max_step < 0.035, "max step {max_step}");
}

/// A sine sample with `period` samples for each cycle, one second long.
fn sine(period: f32) -> Arc<AudioBuffer> {
    let samples = (0..48_000)
        .map(|n| (std::f32::consts::TAU * n as f32 / period).sin() * 0.5)
        .collect();
    Arc::new(AudioBuffer::new(48_000, vec![samples]))
}

fn zone(
    sample: Arc<AudioBuffer>,
    keys: (u8, u8),
    root: u8,
    velocities: (u8, u8),
    group: u8,
) -> Zone {
    Zone {
        sample,
        keys,
        root,
        velocities,
        group,
    }
}

/// Give the cycles of the first 0.25 s after a note.
fn cycles_of_note(sampler: &mut Sampler, pitch: u8, velocity: u8) -> usize {
    sampler.release_all();
    render(sampler, 24_000);
    sampler.note_on(pitch, velocity);
    let cycles = rising_zero_crossings(&render(sampler, 12_000));
    sampler.note_off(pitch);
    cycles
}

#[test]
fn a_note_plays_the_zone_of_its_key_and_velocity() {
    // Low keys: 480 Hz at the root. High keys, soft: 240 Hz. High keys, hard: 960 Hz.
    let zones = vec![
        zone(sine(100.0), (0, 59), 48, (1, 127), 0),
        zone(sine(200.0), (60, 127), 72, (1, 63), 0),
        zone(sine(50.0), (60, 127), 72, (64, 127), 0),
    ];
    let mut sampler = Sampler::with_zones(RATE, &defaults(&PARAMS), zones);
    assert!((119..=121).contains(&cycles_of_note(&mut sampler, 48, 100)));
    assert!((59..=61).contains(&cycles_of_note(&mut sampler, 72, 40)));
    assert!((239..=241).contains(&cycles_of_note(&mut sampler, 72, 100)));
    // An octave below the root of the low zone halves its pitch.
    assert!((59..=61).contains(&cycles_of_note(&mut sampler, 36, 100)));
}

#[test]
fn zones_of_one_group_take_turns() {
    let zones = vec![
        zone(sine(100.0), (0, 127), 60, (1, 127), 1),
        zone(sine(50.0), (0, 127), 60, (1, 127), 1),
    ];
    let mut sampler = Sampler::with_zones(RATE, &defaults(&PARAMS), zones);
    let turns: Vec<usize> = (0..4)
        .map(|_| cycles_of_note(&mut sampler, 60, 100))
        .collect();
    let low = |c: usize| (119..=121).contains(&c);
    let high = |c: usize| (239..=241).contains(&c);
    assert!(
        low(turns[0]) && high(turns[1]) && low(turns[2]) && high(turns[3]),
        "{turns:?}"
    );
}

#[test]
fn each_round_robin_set_takes_its_own_turns() {
    // Two sets of group 1 on two key ranges, played in turn: each key
    // must alternate between its two samples.
    let zones = vec![
        zone(sine(100.0), (0, 59), 48, (1, 127), 1),
        zone(sine(50.0), (0, 59), 48, (1, 127), 1),
        zone(sine(100.0), (60, 127), 72, (1, 127), 1),
        zone(sine(50.0), (60, 127), 72, (1, 127), 1),
    ];
    let mut sampler = Sampler::with_zones(RATE, &defaults(&PARAMS), zones);
    let cycles: Vec<usize> = (0..4)
        .map(|i| cycles_of_note(&mut sampler, if i % 2 == 0 { 48 } else { 72 }, 100))
        .collect();
    let near = |c: usize, n: usize| (n - 1..=n + 1).contains(&c);
    assert!(
        near(cycles[0], 120)
            && near(cycles[1], 120)
            && near(cycles[2], 240)
            && near(cycles[3], 240),
        "{cycles:?}"
    );
}

#[test]
fn a_note_outside_all_zones_is_silent() {
    let zones = vec![zone(sine(100.0), (60, 72), 60, (1, 127), 0)];
    let mut sampler = Sampler::with_zones(RATE, &defaults(&PARAMS), zones);
    sampler.note_on(40, 100);
    assert_eq!(sampler.active_voices(), 0);
    assert!(render(&mut sampler, 1_000).iter().all(|&s| s == 0.0));
}

/// A new sample fades the notes out without a click. The next note plays it.
#[test]
fn a_new_sample_ends_the_notes_without_a_click() {
    let (old, new) = (sine(100.0), sine(40.0));
    let mut values = defaults(&PARAMS);
    values[RELEASE] = 5.0;
    let make = |sample: &Arc<AudioBuffer>| Sampler::new(RATE, &values, Some(sample.clone()));
    let mut running = make(&old);
    running.note_on(60, 127);
    let before = render(&mut running, 1_010);
    let mut fresh = make(&new);
    assert!(fresh.take_state_from(&mut running));
    drop(running);
    let mut running = fresh;
    let after = render(&mut running, 2_000);
    let steps = [before[1_009], after[0]];
    assert!((steps[0] - steps[1]).abs() < 0.1, "{steps:?}");
    let step = after.windows(2).map(|w| (w[1] - w[0]).abs());
    assert!(step.fold(0.0, f32::max) < 0.1);
    assert!(after[0].abs() > 0.01, "the old note fades");
    assert!(after[1_000..].iter().all(|x| x.abs() < 1e-3));
    assert_eq!(running.active_voices(), 0);
    running.note_on(60, 127);
    assert!(render(&mut running, 480).iter().any(|x| x.abs() > 0.3));
    // The next change takes the old sample along.
    let mut next = make(&new);
    assert!(next.take_state_from(&mut running));
    drop(running);
    assert_eq!(Arc::strong_count(&old), 1);
    // A sampler with zones has another kind of samples.
    let mut zoned = Sampler::with_zones(RATE, &values, Vec::new());
    assert!(!zoned.take_state_from(&mut next));
    // Without a sample the notes end too.
    let mut empty = Sampler::new(RATE, &values, None);
    next.note_on(60, 127);
    assert!(empty.take_state_from(&mut next));
    render(&mut empty, 2_000);
    assert_eq!(empty.active_voices(), 0);
}

#[test]
fn without_sample_is_silent() {
    let mut sampler = Sampler::new(RATE, &defaults(&PARAMS), None);
    sampler.note_on(60, 127);
    assert!(render(&mut sampler, 1_000).iter().all(|&s| s == 0.0));
}

#[test]
fn same_note_again_starts_a_new_voice_without_click() {
    let mut sampler = sampler();
    sampler.note_on(60, 127);
    render(&mut sampler, 1_000);
    sampler.note_on(60, 127);
    let samples = render(&mut sampler, 1_000);
    let max_step = samples
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    assert!(max_step < 0.08, "max step {max_step}");
    assert_eq!(sampler.active_voices(), 2);
}

#[test]
fn the_same_values_again_change_no_stolen_voice() {
    let sound = |again: bool| {
        let mut sampler = sampler();
        for pitch in 40..70 {
            sampler.note_on(pitch, 100);
        }
        let mut sound = render(&mut sampler, 60);
        if again {
            sampler.set_params(&defaults(&PARAMS));
        }
        sound.extend(render(&mut sampler, 9_600));
        sound
    };
    let steady = sound(false);
    assert!(steady.iter().any(|x| x.abs() > 0.1));
    assert!(steady == sound(true));
}
