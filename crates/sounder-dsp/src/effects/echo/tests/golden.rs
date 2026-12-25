//! The samples of the delay from before the two times and the loop: without
//! the new functions it must give them, bit for bit.

use super::super::*;
use crate::device::Device;
use crate::effects::testing::{Hash, Noise};
use crate::param::defaults;

const RATE: f32 = 48_000.0;

/// The values of the default and of the five presets from before the new
/// functions: Sync, Time, Feedback, Ping-pong, Low cut, High cut and Mix, and
/// the hash of the samples of [`steady`].
const PRESETS: [([f32; 7], u64); 6] = [
    (
        [3.0, 0.25, 0.35, 0.0, 100.0, 8_000.0, 0.3],
        0x7642_2a5b_1e67_c515,
    ),
    (
        [3.0, 0.25, 0.6, 0.0, 100.0, 2_500.0, 0.25],
        0x1d16_6ff7_0014_dee8,
    ),
    (
        [3.0, 0.25, 0.45, 0.0, 100.0, 8_000.0, 0.3],
        0xdddb_f8c8_9571_1522,
    ),
    (
        [4.0, 0.25, 0.4, 1.0, 100.0, 8_000.0, 0.3],
        0xba9c_141f_7960_9d5d,
    ),
    (
        [0.0, 0.09, 0.1, 0.0, 100.0, 8_000.0, 0.25],
        0x47bc_c2f4_d214_3c8e,
    ),
    (
        [0.0, 0.001, 0.95, 1.0, 20.0, 20_000.0, 1.0],
        0xe3ad_77aa_4412_6433,
    ),
];

/// The hash of the samples of [`moving`] without and with Ping-pong, on Linux.
/// The filters take `tan` from the math library of the system. Its last bit can
/// differ on macOS and Windows, and the moving cutoffs use many values of it.
const MOVING: [u64; 2] = [0xe70d_2cf1_2f2d_4da3, 0xc6d1_dcdb_c8a2_906c];

/// The sizes of the calls: they do not change the samples.
const SIZES: [usize; 5] = [1, 7, 32, 333, 512];

/// Hash one second of noise, two seconds of its repeats and the response to an impulse.
fn steady(echo: &mut Echo, size: usize) -> u64 {
    let mut noise = Noise(0x1234_5678);
    let mut hash = Hash::new();
    let mut frames: Vec<(f32, f32)> = (0..4 * RATE as usize)
        .map(|n| match n {
            0..48_000 => (noise.next() * 0.5, noise.next() * 0.5),
            144_000 => (1.0, -0.5),
            _ => (0.0, 0.0),
        })
        .collect();
    echo.set_tempo(140.0);
    for part in frames.chunks_mut(size) {
        echo.process_frames(part);
    }
    frames.into_iter().for_each(|frame| hash.add(frame));
    hash.0
}

/// Hash noise while all values but Ping-pong and the tempo move, some of them during a ramp.
fn moving(echo: &mut Echo, size: usize) -> u64 {
    const MOVED: [usize; 6] = [SYNC, TIME, FEEDBACK, LOW_CUT, HIGH_CUT, MIX];
    let mut noise = Noise(0x0bad_cafe);
    let mut hash = Hash::new();
    let mut tempo = 120.0;
    for step in 0..400 {
        let info = &PARAMS[MOVED[step % 6]];
        let place = noise.next() * 0.5 + 0.5;
        echo.set_param(MOVED[step % 6], info.min + (info.max - info.min) * place);
        if step % 5 == 0 {
            tempo += 1.5;
            echo.set_tempo(tempo);
        }
        let mut frames = [(0.0, 0.0); 700];
        frames.fill_with(|| (noise.next() * 0.5, noise.next() * 0.5));
        for part in frames.chunks_mut(size) {
            echo.process_frames(part);
        }
        frames.into_iter().for_each(|frame| hash.add(frame));
    }
    hash.0
}

/// A delay with the values of an old project or with all values gives the
/// samples of the old delay, for each size of the calls.
#[test]
fn a_delay_without_the_new_functions_gives_the_samples_of_the_old_one() {
    let full = |values: &[f32]| {
        let mut all = defaults(&PARAMS);
        all[..7].copy_from_slice(values);
        all
    };
    for size in SIZES {
        for (values, hash) in PRESETS {
            let name = format!("{values:?} {size}");
            assert_eq!(steady(&mut Echo::new(RATE, &values), size), hash, "{name}");
            assert_eq!(steady(&mut Echo::new(RATE, &full(&values)), size), hash);
        }
        for (ping_pong, hash) in [0.0, 1.0].into_iter().zip(MOVING) {
            let mut values = PRESETS[0].0;
            values[PING_PONG] = ping_pong;
            let samples = |size| moving(&mut Echo::new(RATE, &full(&values)), size);
            // The size of the calls does not matter on any system.
            let hash = if cfg!(target_os = "linux") {
                hash
            } else {
                samples(SIZES[0])
            };
            assert_eq!(samples(size), hash, "{ping_pong} {size}");
        }
    }
}
