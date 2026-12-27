//! The modulators that the notes of the track start again.

use super::*;

/// The time from the start to the note in frames: not on the grid of the reads.
const NOTE: usize = 1_037;

/// Play `device` in parts of the reads (32 frames) in blocks of `block` frames, with a note at
/// [`NOTE`], and give the output after each frame that ends a part.
fn play(device: &mut dyn Device, block: usize, frames: usize) -> Vec<(usize, f32)> {
    device.set_transport(&TransportInfo {
        playing: true,
        beats: 7.3,
        beats_per_frame: 2.0 / f64::from(RATE),
        ..TransportInfo::default()
    });
    let mut out = Vec::new();
    let mut start = 0;
    while start < frames {
        let to_read = 32 - start % 32;
        let to_block = block - start % block;
        let count = to_read.min(to_block);
        if (start..start + count).contains(&NOTE) {
            device.note_start(NOTE - start);
        }
        device.process_frames(&mut vec![(0.0, 0.0); count]);
        start += count;
        out.push((start, device.modulation().unwrap()));
    }
    out
}

fn lfo_with(changes: &[(usize, f32)]) -> LfoModulator {
    let mut params = defaults(&lfo::PARAMS);
    for (index, value) in changes {
        params[*index] = *value;
    }
    LfoModulator::new(RATE, &params)
}

/// Give the output `after` frames after the note.
fn at(out: &[(usize, f32)], after: usize) -> f32 {
    let wanted = NOTE + after;
    let place = out.partition_point(|(frame, _)| *frame <= wanted);
    out[place - 1].1
}

/// The first frame after the note has the start of the cycle, for blocks of each size, and the
/// song does not move the phase.
#[test]
fn a_note_starts_the_cycle_at_its_frame_in_blocks_of_each_size() {
    let make: [fn() -> Box<dyn Device>; 4] = [
        // A cycle of 24 000 frames.
        || {
            let changes = [(lfo::SHAPE, 2.0), (lfo::SYNC, 5.0), (lfo::RETRIGGER, 1.0)];
            Box::new(lfo_with(&changes))
        },
        || {
            let changes = [(lfo::SHAPE, 2.0), (lfo::RATE, 2.0), (lfo::RETRIGGER, 2.0)];
            Box::new(lfo_with(&changes))
        },
        || {
            let changes = [
                (lfo::SHAPE, 2.0),
                (lfo::RATE, 2.0),
                (lfo::RETRIGGER, 1.0),
                (lfo::SOFTEN, 0.001),
            ];
            Box::new(lfo_with(&changes))
        },
        || {
            let changes = [(lfo::SHAPE, 6.0), (lfo::RATE, 9.0), (lfo::RETRIGGER, 1.0)];
            Box::new(lfo_with(&changes))
        },
    ];
    for (n, make) in make.into_iter().enumerate() {
        let all = play(&mut *make(), 1, 24_000);
        for block in [32, 96, 240, 256, 441] {
            for (frame, value) in play(&mut *make(), block, 24_000) {
                let wanted = all[frame - 1].1;
                assert!(
                    (value - wanted).abs() < 2e-5,
                    "{n} {block} {frame}: {value} {wanted}"
                );
            }
        }
        if n < 2 {
            // The saw goes from -1 up to 1.
            let place = (all[NOTE + 6_000].1 - -0.5).abs();
            assert!(place < 1e-3, "{n}: {}", all[NOTE + 6_000].1);
            assert!((all[NOTE].1 + 1.0).abs() < 1e-3);
        }
    }
}

#[test]
fn once_plays_one_cycle_and_stays_at_its_end() {
    // A drawn decay: 1 at the start, 0 at the end.
    let points = [[0.0, 1.0], [1.0, 0.5]];
    let mut changes = lfo::DRAWING.point_changes(&points);
    changes.extend([
        (lfo::SHAPE, 7.0),
        (lfo::RATE, 10.0),
        (lfo::RETRIGGER, 2.0),
        (lfo::DELAY, 0.01),
    ]);
    let out = play(&mut lfo_with(&changes), 256, 30_000);
    assert!(at(&out, 200).abs() < 1e-6, "the delay has no output");
    assert!(
        (at(&out, 480 + 2_400) - 0.5).abs() < 0.02,
        "the half of the cycle"
    );
    for after in [480 + 4_900, 20_000, 28_000] {
        assert!(at(&out, after).abs() < 1e-3, "{after}: {}", at(&out, after));
    }
}

#[test]
fn the_delay_and_the_fade_count_from_the_note() {
    // The highest value of a square of 0.01 Hz.
    let mut device = lfo_with(&[
        (lfo::SHAPE, 4.0),
        (lfo::RATE, 0.01),
        (lfo::RETRIGGER, 1.0),
        (lfo::DELAY, 0.1),
        (lfo::FADE, 0.2),
    ]);
    let out = play(&mut device, 441, 24_000);
    for (after, wanted) in [
        (2_000, 0.0),
        (4_700, 0.0),
        (9_600, 0.5),
        (14_400, 1.0),
        (20_000, 1.0),
    ] {
        assert!(
            (at(&out, after) - wanted).abs() < 0.01,
            "{after}: {}",
            at(&out, after)
        );
    }
    // Without the notes both have no effect.
    device.set_param(lfo::RETRIGGER, 0.0);
    device.process_frames(&mut [(0.0, 0.0); 32]);
    assert_eq!(device.modulation(), Some(1.0));
}

#[test]
fn a_note_starts_the_steps_again() {
    for (retrigger, end) in [(1.0, 1.0), (2.0, -0.5)] {
        let mut params = defaults(&steps::PARAMS);
        for (index, value) in [
            (steps::LENGTH, 4.0),
            (steps::SYNC, 8.0), // 6 000 frames for each step
            (steps::GLIDE, 0.5),
            (steps::RETRIGGER, retrigger),
        ] {
            params[index] = value;
        }
        let out = play(&mut StepModulator::new(RATE, &params), 96, 30_000);
        for (step, wanted) in [1.0, 0.5, 0.0, -0.5].into_iter().enumerate() {
            assert_eq!(at(&out, 6_000 * step + 1_000), wanted, "{step}");
        }
        // One time: the last step does not glide to the first one.
        assert_eq!(at(&out, 25_000), end);
        let glides = (at(&out, 23_000) - -0.5).abs() > 0.1;
        assert_eq!(glides, retrigger == 1.0);
    }
}

#[test]
fn a_note_gives_a_new_random_value() {
    for smooth in [0.0, 1.0] {
        let mut params = defaults(&random::PARAMS);
        params[random::NEW_VALUE] = 1.0;
        params[random::SMOOTH] = smooth;
        params[random::RATE] = 10.0;
        let mut device = RandomModulator::new(RATE, &params);
        let out = play(&mut device, 240, 20_000);
        assert_eq!(out[0].1, 0.0, "the middle until the first note");
        assert_eq!(at(&out, 0), 0.0);
        let last = at(&out, 18_000);
        assert!(last.abs() > 0.01);
        assert_eq!(last, at(&out, 6_000), "no new value without a note");
        // The glide takes one cycle of the rate, 4 800 frames.
        let half = at(&out, 2_400);
        if smooth == 1.0 {
            assert!(
                (half - last / 2.0).abs() < 0.02 * last.abs(),
                "{half} {last}"
            );
        } else {
            assert_eq!(half, last);
        }
        // Without a chance the notes change nothing.
        device.set_param(random::CHANCE, 0.0);
        device.note_start(3);
        device.process_frames(&mut [(0.0, 0.0); 32]);
        assert!((device.modulation().unwrap() - last).abs() < 1e-4);
    }
}
