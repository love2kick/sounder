//! Tests of the exchange of the impulse while the reverb plays.

use super::*;
use crate::effects::testing::{clicks, sine};

const RATE: f32 = 48_000.0;

/// The longest exchange: the head, the wait for the tail and its fade.
const EXCHANGE: usize = BLOCK + 3 * TAIL_BLOCK;

fn wet_only() -> Vec<f32> {
    let mut values = defaults(&PARAMS);
    (values[DRY], values[WET]) = (0.0, 1.0);
    values
}

fn reverb(impulse: &[f32]) -> Convolution {
    Convolution::new(RATE, &wet_only(), Some([impulse, impulse]))
}

/// Noise that decays to -60 dB at its end.
fn decay(frames: usize, seed: u32) -> Vec<f32> {
    let noise = noise(frames, seed).into_iter().enumerate();
    noise
        .map(|(n, x)| 0.05 * x * 10.0_f32.powf(-3.0 * n as f32 / frames as f32))
        .collect()
}

/// Play `input`. Take a new impulse at each frame of `changes`.
fn play(
    reverb: &mut Convolution,
    input: &[(f32, f32)],
    changes: &[(usize, &[f32])],
) -> Vec<(f32, f32)> {
    let mut changes = changes.iter().peekable();
    (input.iter().enumerate())
        .map(|(n, frame)| {
            while let Some((_, impulse)) = changes.next_if(|(at, _)| *at == n) {
                reverb.take_from(&mut super::exchange::reverb(impulse));
            }
            reverb.process(frame.0, frame.1)
        })
        .collect()
}

fn largest_difference(a: &[(f32, f32)], b: &[(f32, f32)]) -> f32 {
    a.iter().zip(b).fold(0.0, |most: f32, (a, b)| {
        most.max((a.0 - b.0).abs()).max((a.1 - b.1).abs())
    })
}

/// After the exchange the reverb sounds as if it always had the new impulse:
/// the tail of the sound before the exchange is there.
#[test]
fn a_new_impulse_has_the_full_tail_at_once() {
    let long = decay(90_000, 3);
    let other = decay(150_000, 5);
    let short = decay(3_000, 7);
    let noise = crate::effects::testing::noise(200_000, 0.5);
    for (from, to) in [(&long, &other), (&other, &long), (&long, &short)] {
        for at in [100_000, 101_234] {
            let played = play(&mut reverb(from), &noise, &[(at, to)]);
            let before = play(&mut reverb(from), &noise, &[]);
            let after = play(&mut reverb(to), &noise, &[]);
            assert_eq!(played[..at], before[..at]);
            let end = at + EXCHANGE;
            let difference = largest_difference(&played[end..], &after[end..]);
            assert!(difference < 1e-5, "{difference}");
        }
    }
}

/// A short impulse has no tail. After it a long one starts its tail new and
/// has all of it after its own length.
#[test]
fn a_long_impulse_after_a_short_one_gets_its_tail() {
    let (short, long) = (decay(3_000, 7), decay(40_000, 3));
    let noise = crate::effects::testing::noise(160_000, 0.5);
    let played = play(&mut reverb(&short), &noise, &[(60_000, &long)]);
    let after = play(&mut reverb(&long), &noise, &[]);
    let end = 60_000 + EXCHANGE + TAIL_BLOCK + long.len();
    assert!(largest_difference(&played[end..], &after[end..]) < 1e-5);
}

#[test]
fn an_exchange_has_no_click() {
    let input = sine(200.0, 0.5, 120_000);
    let (quiet, loud) = (decay(90_000, 3), decay(60_000, 5));
    let short = decay(2_000, 9);
    for (from, to) in [(&quiet, &loud), (&loud, &short), (&short, &loud)] {
        let steady = [from, to].map(|impulse| {
            let sound = play(&mut reverb(impulse), &input, &[]);
            clicks(&sound[95_000..])
        });
        let played = play(&mut reverb(from), &input, &[(97_003, to)]);
        let click = clicks(&played[95_000..]);
        let peak = played.iter().fold(0.0, |peak: f32, x| peak.max(x.0.abs()));
        let limit = steady[0].max(steady[1]) + 2e-4 * peak;
        assert!(click < limit, "{click}, limit {limit}");
    }
}

/// Many new impulses in a short time: only the newest one waits, and the
/// reverb ends with it.
#[test]
fn only_the_newest_waiting_impulse_counts() {
    let impulses: Vec<Vec<f32>> = (0..40).map(|n| decay(50_000 + 700 * n, 11)).collect();
    let noise = crate::effects::testing::noise(160_000, 0.5);
    let changes: Vec<(usize, &[f32])> = (impulses.iter().enumerate())
        .map(|(n, impulse)| (60_000 + 800 * n, impulse.as_slice()))
        .collect();
    let last = impulses.last().unwrap();
    let mut running = reverb(&impulses[0]);
    let played = play(&mut running, &noise, &changes);
    assert_eq!(running.instance_key(), reverb(last).instance_key());
    let after = play(&mut reverb(last), &noise, &[]);
    // The exchange that runs and the one of the last impulse.
    let end = changes.last().unwrap().0 + 2 * EXCHANGE;
    assert!(largest_difference(&played[end..], &after[end..]) < 1e-5);
}

/// The key is the one of the newest impulse from the start of the exchange,
/// and a reset goes to it without a fade.
#[test]
fn a_reset_during_an_exchange_goes_to_the_newest_impulse() {
    let [a, b, c] = [3, 5, 7].map(|seed| decay(60_000, seed));
    let noise = crate::effects::testing::noise(80_000, 0.5);
    let mut running = reverb(&a);
    play(&mut running, &noise[..5_000], &[(100, &b), (2_000, &c)]);
    assert_eq!(running.instance_key(), reverb(&c).instance_key());
    running.reset();
    let played = play(&mut running, &noise, &[]);
    assert_eq!(played, play(&mut reverb(&c), &noise, &[]));
}
