//! Tests of the stretch of an impulse.

use super::*;

/// The formula of one frame without groups: the bits of all saved projects come from it.
fn reference(side: &[f32], start: usize, frames: usize, stretch: f32) -> Vec<f32> {
    let table: Vec<f32> = (0..=CROSSINGS * STEPS + 1).map(point).collect();
    let cutoff = stretch.min(1.0);
    let reach = CROSSINGS as f32 / cutoff;
    let gain = cutoff / stretch;
    (0..frames)
        .map(|n| {
            let place = start as f64 + n as f64 / f64::from(stretch);
            let whole = place as usize;
            let rest = (place - whole as f64) as f32;
            let from = (whole + 1).saturating_sub(reach as usize);
            let to = (whole + reach as usize + 1).min(side.len());
            let Some(part) = side.get(from..to) else {
                return 0.0;
            };
            let first = from as f32 - whole as f32 - rest;
            let sum: f32 = (part.iter().enumerate())
                .map(|(i, x)| {
                    let at = (first + i as f32).abs() * cutoff * STEPS as f32;
                    let point = (at as usize).min(CROSSINGS * STEPS);
                    let value =
                        table[point] + (table[point + 1] - table[point]) * (at - point as f32);
                    x * value
                })
                .sum();
            sum * gain
        })
        .collect()
}

/// A side with loud frames, silent parts and zeros of both signs.
fn side(frames: usize, seed: u32) -> Vec<f32> {
    let mut noise = seed;
    (0..frames)
        .map(|n| {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            match n / 200 % 4 {
                2 => 0.0,
                3 => -0.0,
                _ => noise as f32 / u32::MAX as f32 - 0.5,
            }
        })
        .collect()
}

#[test]
fn the_groups_give_the_bits_of_the_formula() {
    let (left, right) = (side(5_000, 1), side(4_100, 2));
    let bits = |frames: &[f32]| -> Vec<u32> { frames.iter().map(|x| x.to_bits()).collect() };
    for stretch in [0.5, 0.501, 0.77, 0.999, 1.001, 1.3, 1.618, 2.0] {
        for start in [0, 3, 40, 1_234, 4_990] {
            // The last frames read over the end of the source.
            let frames = ((5_000 - start) as f32 * stretch) as usize + 7;
            for sides in [[&left[..], &right[..]], [&right[..], &left[..]]] {
                let [a, b] = resample(sides, start, frames, stretch);
                for (new, side) in [a, b].iter().zip(sides) {
                    let old = reference(side, start, frames, stretch);
                    assert_eq!(bits(new), bits(&old), "stretch {stretch}, start {start}");
                }
            }
        }
    }
    // Sources that are shorter than the filter.
    for length in [0, 1, 20] {
        let [a, _] = resample([&left[..length], &[]], 0, 30, 1.7);
        assert_eq!(bits(&a), bits(&reference(&left[..length], 0, 30, 1.7)));
    }
}

/// Print the time of an impulse of 3 s: `cargo test --release -p sounder-dsp -- --ignored
/// stretch_time --nocapture`.
#[test]
#[ignore = "a timing"]
fn stretch_time() {
    let (left, right) = (side(144_000, 1), side(144_000, 2));
    for stretch in [0.7, 1.5] {
        let frames = (144_000.0 * stretch) as usize;
        let lowest = |run: &dyn Fn()| {
            let time = || {
                let start = std::time::Instant::now();
                run();
                start.elapsed().as_secs_f64() * 1_000.0
            };
            (0..15).map(|_| time()).fold(f64::MAX, f64::min)
        };
        let old = lowest(&|| {
            for side in [&left, &right] {
                std::hint::black_box(reference(side, 0, frames, stretch));
            }
        });
        let new = lowest(&|| {
            std::hint::black_box(resample([&left, &right], 0, frames, stretch));
        });
        println!("stretch {stretch}: {old:.1} ms with the formula, {new:.1} ms in groups");
    }
}
