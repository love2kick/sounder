//! The noise tables of the noise oscillator: loops of noise that the code
//! makes, so there is no licence question.
//!
//! White and pink noise come from the generator of the voice (the first two
//! noise types). The other types play a loop of [`LENGTH`] samples at
//! [`TABLE_RATE`]: brown, crackle, vinyl, digital, wind, metal and breath.
//! The end of each loop fades into its start, so the loop has no click.
//! [`tables`] makes them on the first call (about 20 ms): call it outside
//! the audio thread.

use std::f32::consts::TAU;
use std::sync::OnceLock;

/// The names of the noise types, in the order of the steps of the noise type.
pub const NAMES: [&str; 9] = [
    "White", "Pink", "Brown", "Crackle", "Vinyl", "Digital", "Wind", "Metal", "Breath",
];

/// The number of noise types that the voice generator makes (white and pink).
pub const GENERATED: usize = 2;

/// The number of samples of a noise loop.
pub const LENGTH: usize = 1 << 16;

/// The sample rate at which a loop plays at its own pitch, in Hz.
pub const TABLE_RATE: f32 = 48_000.0;

/// The samples at the end of a loop that fade into its start.
const FADE: usize = 2_048;

/// The noise loops: one for each of [`NAMES`] after the generated types.
pub type NoiseTables = [Box<[f32]>; NAMES.len() - GENERATED];

/// Give the noise loops (see the module documentation).
pub fn tables() -> &'static NoiseTables {
    static TABLES: OnceLock<NoiseTables> = OnceLock::new();
    TABLES.get_or_init(|| {
        [
            looped(brown),
            looped(crackle),
            looped(vinyl),
            looped(digital),
            looped(wind),
            looped(metal),
            looped(breath),
        ]
    })
}

/// A small random generator (xorshift) with a fixed seed: the loops are the
/// same in each run.
struct Random(u32);

impl Random {
    /// Give a value from -1 to 1.
    fn next(&mut self) -> f32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Give a value from 0 to 1.
    fn unit(&mut self) -> f32 {
        0.5 + 0.5 * self.next()
    }
}

/// A band pass of two poles with a fixed gain at the center.
struct Resonator {
    y: [f32; 2],
}

impl Resonator {
    /// Filter one sample at `hz` with the pole radius `radius` (below 1).
    fn process(&mut self, input: f32, hz: f32, radius: f32) -> f32 {
        let theta = TAU * hz / TABLE_RATE;
        let out = (1.0 - radius) * input + 2.0 * radius * theta.cos() * self.y[0]
            - radius * radius * self.y[1];
        self.y = [out, self.y[0]];
        out
    }
}

/// Make a loop from `make(random, count)`, which gives `count` samples: the
/// end fades into the start and the peak is 1.
fn looped(make: fn(&mut Random, usize) -> Vec<f32>) -> Box<[f32]> {
    let raw = make(&mut Random(0x1234_5678), LENGTH + FADE);
    let mut out: Vec<f32> = raw[..LENGTH].to_vec();
    for (i, sample) in out.iter_mut().take(FADE).enumerate() {
        let t = i as f32 / FADE as f32;
        *sample = raw[i] * t + raw[LENGTH + i] * (1.0 - t);
    }
    let peak = out.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    if peak > 0.0 {
        out.iter_mut().for_each(|s| *s /= peak);
    }
    out.into_boxed_slice()
}

/// Noise with more low end than pink noise: a leaky sum of white noise.
fn brown(random: &mut Random, count: usize) -> Vec<f32> {
    let mut sum = 0.0;
    (0..count)
        .map(|_| {
            sum = 0.995 * sum + 0.1 * random.next();
            sum
        })
        .collect()
}

/// Short clicks at random times with random levels.
fn crackle(random: &mut Random, count: usize) -> Vec<f32> {
    let mut decay = 0.0;
    (0..count)
        .map(|_| {
            if random.unit() < 0.002 {
                decay = random.next();
            }
            let out = decay;
            decay *= 0.4;
            out
        })
        .collect()
}

/// The surface noise of a record: a dull hiss with crackles and some pops.
fn vinyl(random: &mut Random, count: usize) -> Vec<f32> {
    let mut hiss = 0.0;
    let mut click = 0.0;
    (0..count)
        .map(|_| {
            hiss = 0.9 * hiss + 0.1 * random.next();
            let chance = random.unit();
            if chance < 0.000_05 {
                click = random.next() * 4.0;
            } else if chance < 0.001 {
                click = random.next();
            }
            let out = hiss * 0.5 + click;
            click *= 0.55;
            out
        })
        .collect()
}

/// A random value held for 24 samples: a hard, digital noise.
fn digital(random: &mut Random, count: usize) -> Vec<f32> {
    let mut value = 0.0;
    (0..count)
        .map(|n| {
            if n % 24 == 0 {
                value = random.next();
            }
            value
        })
        .collect()
}

/// White noise through a band pass that moves slowly from 300 to 1500 Hz.
fn wind(random: &mut Random, count: usize) -> Vec<f32> {
    let mut band = Resonator { y: [0.0; 2] };
    (0..count)
        .map(|n| {
            let t = n as f32 / TABLE_RATE;
            let hz = 900.0 + 600.0 * (TAU * 0.37 * t).sin() * (TAU * 0.11 * t).cos();
            band.process(random.next(), hz, 0.995)
        })
        .collect()
}

/// Sixteen partials that do not form a harmonic series, with a little noise.
fn metal(random: &mut Random, count: usize) -> Vec<f32> {
    let partials: Vec<(f32, f32, f32)> = (0..16)
        .map(|_| {
            let hz = 400.0 * 2.0_f32.powf(random.unit() * 4.5);
            (hz / TABLE_RATE, random.unit(), random.unit() * 0.8 + 0.2)
        })
        .collect();
    (0..count)
        .map(|n| {
            let sines: f32 = partials
                .iter()
                .map(|(step, phase, level)| level * (TAU * (phase + step * n as f32)).sin())
                .sum();
            sines + 0.3 * random.next()
        })
        .collect()
}

/// A breath: noise in two bands near the formants of a voice, with a slow flutter.
fn breath(random: &mut Random, count: usize) -> Vec<f32> {
    let mut low = Resonator { y: [0.0; 2] };
    let mut high = Resonator { y: [0.0; 2] };
    (0..count)
        .map(|n| {
            let t = n as f32 / TABLE_RATE;
            let flutter = 0.75 + 0.25 * (TAU * 3.1 * t).sin() * (TAU * 0.7 * t).sin();
            let white = random.next();
            flutter * (low.process(white, 1_200.0, 0.99) + 0.6 * high.process(white, 3_000.0, 0.98))
        })
        .collect()
}

/// The noise source of a voice.
#[derive(Debug, Clone, Copy)]
pub(super) struct Noise {
    seed: u32,
    pink: [f32; 3],
}

impl Noise {
    pub(super) fn new(seed: u32) -> Self {
        Self {
            seed: seed.max(1),
            pink: [0.0; 3],
        }
    }

    /// Give a white noise sample from -1 to 1.
    #[inline]
    pub(super) fn white(&mut self) -> f32 {
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// Give a pink noise sample (the "economy" filter of P. Kellet).
    #[inline]
    pub(super) fn pink(&mut self) -> f32 {
        let w = self.white();
        let b = &mut self.pink;
        b[0] = 0.997_65 * b[0] + w * 0.099_046;
        b[1] = 0.963 * b[1] + w * 0.296_516_4;
        b[2] = 0.57 * b[2] + w * 1.052_691_3;
        (b[0] + b[1] + b[2] + w * 0.184_8) * 0.25
    }
}

/// Give the next sample of a noise loop at `place` and move the place by `step` samples.
#[inline]
pub(super) fn noise_loop(place: &mut f32, table: &[f32], step: f32) -> f32 {
    let index = (*place as usize).min(LENGTH - 1);
    let t = *place - index as f32;
    let a = table[index];
    let b = table[(index + 1) % LENGTH];
    let next = *place + step;
    *place = if next >= LENGTH as f32 {
        next - LENGTH as f32
    } else {
        next
    };
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::rms;

    #[test]
    fn loops_are_full_and_have_no_click_at_the_seam() {
        for (table, name) in tables().iter().zip(&NAMES[GENERATED..]) {
            assert_eq!(table.len(), LENGTH, "{name}");
            let peak = table.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
            assert!((peak - 1.0).abs() < 1e-6, "{name}");
            assert!(rms(table) > 0.01, "{name}");
            // The step over the seam is not larger than the largest step inside.
            let largest = table
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0_f32, f32::max);
            let seam = (table[0] - table[LENGTH - 1]).abs();
            assert!(seam <= largest, "{name}: {seam} > {largest}");
        }
    }

    #[test]
    fn colors_differ() {
        let t = tables();
        // Brown noise changes slowly: a small step from sample to sample.
        let step =
            |table: &[f32]| table.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>() / rms(table);
        assert!(step(&t[0]) * 4.0 < step(&t[5]));
        assert_ne!(t[1][..100], t[2][..100]);
    }
}
