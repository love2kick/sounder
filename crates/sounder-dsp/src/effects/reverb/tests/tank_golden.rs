//! The samples of the types with a tank from before phase 189: a faster way to
//! calculate them must give them, bit for bit, also while Size moves.
#![cfg(all(target_arch = "x86_64", target_os = "linux"))]

use super::*;
use crate::effects::testing::Hash;

/// The hash of the samples while nothing moves, and while Size and Pre-delay
/// move, for each type of [`TANKS`].
const HASHES: [[u64; 2]; 4] = [
    [0x20a1_13e0_2cfa_b660, 0x089d_b4ce_565b_993e],
    [0x7422_3167_71c0_81ae, 0x7c51_9608_f7d4_462b],
    [0x7705_f826_0d7e_d438, 0x60ba_64ce_dae3_7c68],
    [0x433b_417f_ceef_f208, 0xc882_1a18_a794_1097],
];

/// Hash one second of noise and one second of its tail. With `moves`, the
/// lengths change again and again, also before the last cross-fade ends.
fn hash(kind: Kind, moves: bool) -> u64 {
    let mut device = Reverb::new(RATE, &wet(kind, &[(DAMPING, 0.35), (MODULATION, 0.5)]));
    let mut frames = noise(48_000, 0.5);
    frames.resize(96_000, (0.0, 0.0));
    let mut hash = Hash::new();
    for (n, part) in frames.chunks_mut(700).enumerate() {
        if moves {
            let place = (n * 37 % 64) as f32 / 64.0;
            device.set_param(SIZE, place);
            if n % 5 == 0 {
                device.set_param(PRE_DELAY, 0.2 * (1.0 - place));
            }
        }
        device.process_frames(part);
        part.iter().for_each(|frame| hash.add(*frame));
    }
    hash.0
}

#[test]
fn the_tank_gives_the_samples_of_before() {
    let hashes = TANKS.map(|kind| [hash(kind, false), hash(kind, true)]);
    assert_eq!(hashes, HASHES, "{hashes:#x?}");
}
