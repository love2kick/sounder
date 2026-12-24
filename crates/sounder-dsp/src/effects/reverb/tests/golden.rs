//! The samples of the reverb from before the types: `Classic` must give them,
//! bit for bit.

use super::super::{Classic, PARAMS, Reverb};
use crate::device::Device;
use crate::param::defaults;

const RATE: f32 = 48_000.0;

/// The values of the five presets from before the types: Size, Damping, Width,
/// Pre-delay and Mix, and the hash of the samples of [`steady`].
const PRESETS: [([f32; 5], u64); 5] = [
    ([0.7, 0.5, 1.0, 0.01, 0.3], 0x97f0_4e72_161a_f8e4),
    ([0.9, 0.3, 1.0, 0.03, 0.35], 0xc029_d48d_99f7_a523),
    ([0.6, 0.15, 1.0, 0.01, 0.3], 0x1e9b_44e1_6f66_971a),
    ([0.75, 0.5, 1.0, 0.01, 1.0], 0x1889_97d1_61a4_157a),
    ([0.35, 0.6, 1.0, 0.01, 0.2], 0xb318_318c_46c6_1a42),
];

/// The hash of the samples of [`moving`].
const MOVING: u64 = 0xb489_1953_2ff4_209f;

/// A hash of the bits of the samples (FNV-1a).
struct Hash(u64);

impl Hash {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn add(&mut self, frame: (f32, f32)) {
        for bits in [frame.0.to_bits(), frame.1.to_bits()] {
            for byte in bits.to_le_bytes() {
                self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
}

/// White noise from a fixed seed.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// Hash one second of noise, two seconds of its tail and the response to an impulse.
fn steady(reverb: &mut impl Device) -> u64 {
    let mut noise = Noise(0x1234_5678);
    let mut hash = Hash::new();
    for n in 0..4 * RATE as usize {
        let input = match n {
            0..48_000 => (noise.next() * 0.5, noise.next() * 0.5),
            144_000 => (1.0, -0.5),
            _ => (0.0, 0.0),
        };
        hash.add(reverb.process(input.0, input.1));
    }
    hash.0
}

/// Hash noise while all five values move, some of them during a ramp.
fn moving(reverb: &mut impl Device) -> u64 {
    let mut noise = Noise(0x0bad_cafe);
    let mut hash = Hash::new();
    for n in 0..3 * RATE as usize {
        if n % 700 == 0 {
            let index = n / 700 % 5;
            let value = noise.next() * 0.5 + 0.5;
            reverb.set_param(index, if index == 3 { value * 0.2 } else { value });
        }
        hash.add(reverb.process(noise.next() * 0.5, noise.next() * 0.5));
    }
    hash.0
}

/// `Classic` in a patch or a synth, and the device with the values of an old
/// project or with all values, give the samples of the old reverb.
#[test]
fn classic_gives_the_samples_of_the_old_reverb() {
    let full = |values: &[f32]| {
        let mut all = defaults(&PARAMS);
        all[..5].copy_from_slice(values);
        all
    };
    for (values, hash) in PRESETS {
        assert_eq!(steady(&mut Classic::new(RATE, &values)), hash, "{values:?}");
        assert_eq!(steady(&mut Reverb::new(RATE, &values)), hash, "{values:?}");
        assert_eq!(steady(&mut Reverb::new(RATE, &full(&values))), hash);
    }
    let values = PRESETS[0].0;
    assert_eq!(moving(&mut Classic::new(RATE, &values)), MOVING);
    assert_eq!(moving(&mut Reverb::new(RATE, &full(&values))), MOVING);
}
