//! A convolution reverb: the signal through a recorded or a made impulse response.
//!
//! The convolution is uniformly partitioned and runs in the frequency domain
//! (overlap-save). The impulse is cut into parts of [`BLOCK`] frames. Each
//! block of input goes through one FFT. A delay line keeps the spectra of the
//! last input blocks, and each one multiplies the spectrum of its impulse part.
//! One inverse FFT gives the wet block. The two channels share one complex FFT:
//! the left side is the real part and the right side the imaginary part.
//!
//! The wet signal of a block comes one block later: the latency is [`BLOCK`]
//! frames. The dry signal has the same delay, and the engine compensates it.
//!
//! [`Convolution::new`] makes all buffers. [`Device::process`] does not allocate.

use std::f32::consts::PI;

use super::{Ramps, flush_tiny};
use crate::device::Device;
use crate::fft::Fft;
use crate::param::{ParamInfo, Unit};

/// The parameter index of the factory space (used without an impulse file).
pub const SPACE: usize = 0;
/// The parameter index of the pre-delay in milliseconds.
pub const PRE_DELAY: usize = 1;
/// The parameter index of the dry level.
pub const DRY: usize = 2;
/// The parameter index of the wet level.
pub const WET: usize = 3;

/// The names of the factory spaces, in the order of the [`SPACE`] parameter.
pub const SPACES: [&str; 3] = ["Room", "Plate", "Hall"];

/// The parameters of the convolution reverb.
pub static PARAMS: [ParamInfo; 4] = [
    ParamInfo::stepped("Space", &SPACES, 2),
    ParamInfo::linear("Pre-delay", 0.0, 250.0, 0.0, Unit::Suffix("ms")),
    ParamInfo::linear("Dry", 0.0, 1.0, 1.0, Unit::None),
    ParamInfo::linear("Wet", 0.0, 1.0, 0.3, Unit::None),
];

/// The length of one impulse part and the latency in frames.
pub const BLOCK: usize = 512;

/// The longest impulse in seconds. A longer file is cut.
pub const MAX_SECONDS: f32 = 10.0;

/// The longest pre-delay in seconds.
const MAX_PRE_DELAY: f32 = 0.25;

/// The FFT size: two blocks.
const SIZE: usize = 2 * BLOCK;

/// The number of spectrum bins of a real block: `SIZE / 2 + 1`.
const BINS: usize = BLOCK + 1;

/// A complex number as two `f32` values.
#[derive(Debug, Clone, Copy, Default)]
struct Complex {
    re: f32,
    im: f32,
}

impl Complex {
    fn mul_add(self, other: Self, sum: &mut Self) {
        sum.re += self.re * other.re - self.im * other.im;
        sum.im += self.re * other.im + self.im * other.re;
    }

    fn conj(self) -> Self {
        Self {
            re: self.re,
            im: -self.im,
        }
    }
}

/// The convolution reverb. See the module documentation.
pub struct Convolution {
    ramps: Ramps<4>,
    fft: Fft,
    /// The spectra of the impulse parts: `parts * BINS` values for each side.
    impulse: [Box<[Complex]>; 2],
    parts: usize,
    /// The spectra of the last `parts` input blocks, a ring: `parts * BINS` for each side.
    history: [Box<[Complex]>; 2],
    /// The ring slot of the newest input block.
    newest: usize,
    /// The input of the last two blocks for each side (overlap-save).
    window: [Box<[f32]>; 2],
    /// The wet output of the last block for each side.
    wet: [Box<[f32]>; 2],
    /// The dry input of the last block, for the dry delay.
    dry: [Box<[f32]>; 2],
    /// The frame in the current block.
    fill: usize,
    /// The FFT work buffers.
    re: Box<[f32]>,
    im: Box<[f32]>,
    sum: [Box<[Complex]>; 2],
    /// The pre-delay line of the wet input, and its write index.
    pre: [Box<[f32]>; 2],
    pre_index: usize,
    sample_rate: f32,
    /// A hash of the impulse, so a graph swap keeps the instance only for the same impulse.
    key: u64,
}

impl Convolution {
    /// Make a convolution reverb for a sample rate in Hz with parameter values
    /// in index order. `impulse` is the left and the right impulse at the same
    /// sample rate, or `None` for the factory space of the [`SPACE`] parameter.
    pub fn new(sample_rate: f32, values: &[f32], impulse: Option<[&[f32]; 2]>) -> Self {
        let ramps = Ramps::new(&PARAMS, values, sample_rate);
        let factory;
        let sides = match impulse {
            Some(sides) => sides,
            None => {
                let space = values.get(SPACE).copied().unwrap_or(PARAMS[SPACE].default);
                factory = factory_impulse(space.round().clamp(0.0, 2.0) as usize, sample_rate);
                [factory[0].as_slice(), factory[1].as_slice()]
            }
        };
        let max = (MAX_SECONDS * sample_rate) as usize;
        let length = sides[0].len().max(sides[1].len()).clamp(1, max.max(1));
        let parts = length.div_ceil(BLOCK);
        let fft = Fft::new(SIZE);
        let mut re = vec![0.0; SIZE].into_boxed_slice();
        let mut im = vec![0.0; SIZE].into_boxed_slice();
        let spectra = |side: &[f32], re: &mut [f32], im: &mut [f32]| {
            let mut out = vec![Complex::default(); parts * BINS].into_boxed_slice();
            for part in 0..parts {
                re.fill(0.0);
                im.fill(0.0);
                let start = part * BLOCK;
                for (n, v) in side.iter().skip(start).take(BLOCK).enumerate() {
                    re[n] = *v;
                }
                fft.forward(re, im);
                for k in 0..BINS {
                    out[part * BINS + k] = Complex {
                        re: re[k],
                        im: im[k],
                    };
                }
            }
            out
        };
        let key = impulse_key(sides, length);
        let left = spectra(&sides[0][..sides[0].len().min(length)], &mut re, &mut im);
        let right = spectra(&sides[1][..sides[1].len().min(length)], &mut re, &mut im);
        let ring = || vec![Complex::default(); parts * BINS].into_boxed_slice();
        let block = |n: usize| vec![0.0_f32; n].into_boxed_slice();
        let pre_len = (MAX_PRE_DELAY * sample_rate) as usize + 1;
        Self {
            ramps,
            fft,
            impulse: [left, right],
            parts,
            history: [ring(), ring()],
            newest: 0,
            window: [block(SIZE), block(SIZE)],
            wet: [block(BLOCK), block(BLOCK)],
            dry: [block(BLOCK), block(BLOCK)],
            fill: 0,
            re,
            im,
            sum: [
                vec![Complex::default(); BINS].into_boxed_slice(),
                vec![Complex::default(); BINS].into_boxed_slice(),
            ],
            pre: [block(pre_len), block(pre_len)],
            pre_index: 0,
            sample_rate,
            key,
        }
    }

    /// The number of impulse parts of [`BLOCK`] frames.
    pub fn parts(&self) -> usize {
        self.parts
    }

    /// Convolve the full input block in `window` and put the result into `wet`.
    fn convolve_block(&mut self) {
        // One complex FFT for both sides: left + j right.
        self.re.copy_from_slice(&self.window[0]);
        self.im.copy_from_slice(&self.window[1]);
        self.fft.forward(&mut self.re, &mut self.im);
        self.newest = (self.newest + 1) % self.parts;
        let slot = self.newest * BINS;
        for k in 0..BINS {
            let x = Complex {
                re: self.re[k],
                im: self.im[k],
            };
            let mirror = (SIZE - k) % SIZE;
            let y = Complex {
                re: self.re[mirror],
                im: self.im[mirror],
            }
            .conj();
            // The spectra of the two real signals from the spectrum of the complex signal.
            self.history[0][slot + k] = Complex {
                re: 0.5 * (x.re + y.re),
                im: 0.5 * (x.im + y.im),
            };
            self.history[1][slot + k] = Complex {
                re: 0.5 * (x.im - y.im),
                im: -0.5 * (x.re - y.re),
            };
        }
        for side in 0..2 {
            let sum = &mut self.sum[side];
            sum.fill(Complex::default());
            for part in 0..self.parts {
                let input = ((self.newest + self.parts - part) % self.parts) * BINS;
                let history = &self.history[side][input..input + BINS];
                let impulse = &self.impulse[side][part * BINS..(part + 1) * BINS];
                for ((x, h), s) in history.iter().zip(impulse).zip(sum.iter_mut()) {
                    x.mul_add(*h, s);
                }
            }
        }
        // Back to one complex spectrum: Z = YL + j YR, with the mirror half of each.
        for k in 0..SIZE {
            let (l, r) = if k < BINS {
                (self.sum[0][k], self.sum[1][k])
            } else {
                (self.sum[0][SIZE - k].conj(), self.sum[1][SIZE - k].conj())
            };
            self.re[k] = l.re - r.im;
            self.im[k] = l.im + r.re;
        }
        self.fft.inverse(&mut self.re, &mut self.im);
        self.wet[0].copy_from_slice(&self.re[BLOCK..]);
        self.wet[1].copy_from_slice(&self.im[BLOCK..]);
        for side in &mut self.window {
            side.copy_within(BLOCK.., 0);
        }
    }
}

impl Device for Convolution {
    fn set_param(&mut self, index: usize, value: f32) {
        self.ramps.set(index, value);
    }

    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        self.ramps.advance();
        let (pre_delay, dry, wet) = (
            self.ramps.get(PRE_DELAY),
            self.ramps.get(DRY),
            self.ramps.get(WET),
        );
        // The pre-delay of the wet input.
        let len = self.pre[0].len();
        self.pre[0][self.pre_index] = left;
        self.pre[1][self.pre_index] = right;
        let delay = ((pre_delay * 0.001 * self.sample_rate) as usize).min(len - 1);
        let read = (self.pre_index + len - delay) % len;
        let (in_left, in_right) = (self.pre[0][read], self.pre[1][read]);
        self.pre_index = (self.pre_index + 1) % len;

        let n = self.fill;
        let out = (
            self.dry[0][n] * dry + flush_tiny(self.wet[0][n]) * wet,
            self.dry[1][n] * dry + flush_tiny(self.wet[1][n]) * wet,
        );
        self.dry[0][n] = left;
        self.dry[1][n] = right;
        self.window[0][BLOCK + n] = in_left;
        self.window[1][BLOCK + n] = in_right;
        self.fill += 1;
        if self.fill == BLOCK {
            self.fill = 0;
            self.convolve_block();
        }
        out
    }

    fn latency(&self) -> u32 {
        BLOCK as u32
    }

    fn instance_key(&self) -> u64 {
        self.key
    }

    fn reset(&mut self) {
        for side in 0..2 {
            self.history[side].fill(Complex::default());
            self.window[side].fill(0.0);
            self.wet[side].fill(0.0);
            self.dry[side].fill(0.0);
            self.pre[side].fill(0.0);
        }
        self.fill = 0;
    }
}

/// Give a hash (FNV-1a) of the first `length` frames of both impulse sides.
/// Never 0, the key of the other built-in devices.
fn impulse_key(sides: [&[f32]; 2], length: usize) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut add = |value: u64| {
        hash ^= value;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    };
    add(length as u64);
    for side in sides {
        add(side.len() as u64);
        for value in side.iter().take(length) {
            add(u64::from(value.to_bits()));
        }
    }
    hash | 1
}

/// Make the impulse of factory space `space` (see [`SPACES`]) at a sample rate in Hz.
///
/// The impulse is noise with an exponential decay, a few early reflections and
/// a low-pass filter that closes over time (air). It is the same on each call.
/// Its energy is 0.5 on each side.
pub fn factory_impulse(space: usize, sample_rate: f32) -> [Vec<f32>; 2] {
    // RT60 in seconds, the start of the tail in seconds, the brightness of the end.
    let (rt60, gap, end_brightness, reflections): (f32, f32, f32, &[(f32, f32)]) = match space {
        0 => (
            0.6,
            0.004,
            0.25,
            &[(0.003, 0.6), (0.007, 0.45), (0.011, 0.35)],
        ),
        1 => (1.8, 0.0005, 0.55, &[]),
        _ => (
            3.0,
            0.02,
            0.15,
            &[(0.012, 0.5), (0.019, 0.4), (0.027, 0.3), (0.033, 0.25)],
        ),
    };
    let frames = ((rt60 * 1.2 + gap) * sample_rate) as usize;
    let mut out = [vec![0.0; frames], vec![0.0; frames]];
    for (side, impulse) in out.iter_mut().enumerate() {
        let mut seed: u32 =
            0x9E37_79B9 ^ (side as u32 + 1).wrapping_mul(0x85EB_CA6B) ^ space as u32;
        let mut noise = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32 * 2.0 - 1.0
        };
        let mut low = 0.0_f32;
        let start = (gap * sample_rate) as usize;
        for (n, value) in impulse.iter_mut().enumerate().skip(start) {
            let t = (n - start) as f32 / sample_rate;
            // -60 dB at rt60: 10^(-3 t / rt60).
            let envelope = 10_f32.powf(-3.0 * t / rt60);
            let brightness = 1.0 - (1.0 - end_brightness) * (t / (rt60 * 1.2)).min(1.0);
            let a = 1.0 - (-2.0 * PI * (500.0 + 15_000.0 * brightness) / sample_rate).exp();
            low += a * (noise() - low);
            *value = low * envelope;
        }
        for (i, (time, gain)) in reflections.iter().enumerate() {
            // The two sides get the reflections at slightly different times.
            let at = ((time + 0.0007 * side as f32 * (i as f32 + 1.0)) * sample_rate) as usize;
            if let Some(v) = impulse.get_mut(at) {
                *v += gain * if (i + side) % 2 == 0 { 1.0 } else { -1.0 };
            }
        }
        let energy: f32 = impulse.iter().map(|v| v * v).sum();
        let scale = (0.5 / energy.max(1e-12)).sqrt();
        impulse.iter_mut().for_each(|v| *v *= scale);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::param::defaults;

    fn noise(count: usize, mut seed: u32) -> Vec<f32> {
        (0..count)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as f32 / u32::MAX as f32 - 0.5
            })
            .collect()
    }

    fn direct(input: &[f32], impulse: &[f32]) -> Vec<f32> {
        (0..input.len())
            .map(|n| {
                (0..impulse.len().min(n + 1))
                    .map(|k| input[n - k] * impulse[k])
                    .sum()
            })
            .collect()
    }

    #[test]
    fn the_output_is_the_direct_convolution_one_block_later() {
        let left_impulse = noise(1_500, 7);
        let mut right_impulse = noise(900, 11);
        right_impulse.iter_mut().for_each(|v| *v *= 0.3);
        let mut values = defaults(&PARAMS);
        values[DRY] = 0.0;
        values[WET] = 1.0;
        let mut reverb = Convolution::new(48_000.0, &values, Some([&left_impulse, &right_impulse]));
        assert_eq!(reverb.parts(), 3);
        let input_left = noise(6_000, 3);
        let input_right = noise(6_000, 5);
        let output: Vec<(f32, f32)> = input_left
            .iter()
            .zip(&input_right)
            .map(|(l, r)| reverb.process(*l, *r))
            .collect();
        let expected_left = direct(&input_left, &left_impulse);
        let expected_right = direct(&input_right, &right_impulse);
        let mut worst = 0.0_f32;
        for n in BLOCK..output.len() {
            worst = worst
                .max((output[n].0 - expected_left[n - BLOCK]).abs())
                .max((output[n].1 - expected_right[n - BLOCK]).abs());
        }
        assert!(worst < 1e-4, "largest difference {worst}");
        assert_eq!(reverb.latency(), BLOCK as u32);
    }

    #[test]
    fn the_dry_signal_has_the_delay_of_the_wet_signal() {
        let mut values = defaults(&PARAMS);
        values[DRY] = 1.0;
        values[WET] = 0.0;
        let mut reverb = Convolution::new(48_000.0, &values, Some([&[1.0], &[1.0]]));
        let mut out = Vec::new();
        for n in 0..2 * BLOCK {
            out.push(reverb.process(if n == 0 { 1.0 } else { 0.0 }, 0.0).0);
        }
        assert_eq!(out.iter().position(|v| *v > 0.5), Some(BLOCK));
    }

    #[test]
    fn the_pre_delay_moves_the_wet_signal() {
        let mut values = defaults(&PARAMS);
        values[DRY] = 0.0;
        values[WET] = 1.0;
        values[PRE_DELAY] = 10.0;
        let mut reverb = Convolution::new(48_000.0, &values, Some([&[1.0], &[1.0]]));
        let out: Vec<f32> = (0..3 * BLOCK)
            .map(|n| reverb.process(if n == 0 { 1.0 } else { 0.0 }, 0.0).0)
            .collect();
        assert_eq!(out.iter().position(|v| *v > 0.5), Some(BLOCK + 480));
    }

    /// The cost of the hall (the longest factory space) on one core. Run it
    /// with `cargo test --release -p sounder-dsp convolution_cost -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measure, not a check"]
    fn convolution_cost() {
        let mut reverb = Convolution::new(48_000.0, &defaults(&PARAMS), None);
        let input = noise(48_000 * 10, 9);
        let start = std::time::Instant::now();
        let mut sum = 0.0;
        for v in &input {
            sum += reverb.process(*v, -*v).0;
        }
        let seconds = start.elapsed().as_secs_f64();
        println!(
            "hall, {} parts: {:.2} % of one core, {:.1} µs for each block of {BLOCK} frames ({sum})",
            reverb.parts(),
            seconds / 10.0 * 100.0,
            seconds * 1e6 / (input.len() / BLOCK) as f64
        );
    }

    #[test]
    fn factory_spaces_decay_and_have_the_same_energy() {
        for space in 0..SPACES.len() {
            let [left, right] = factory_impulse(space, 48_000.0);
            for side in [&left, &right] {
                let energy: f32 = side.iter().map(|v| v * v).sum();
                assert!((energy - 0.5).abs() < 1e-3, "{space}: {energy}");
                let tenth = side.len() / 10;
                let head: f32 = side[..tenth].iter().map(|v| v * v).sum();
                let tail: f32 = side[side.len() - tenth..].iter().map(|v| v * v).sum();
                assert!(tail < head * 1e-3, "{space}: {head} {tail}");
            }
            assert_eq!(factory_impulse(space, 48_000.0)[0], left);
        }
    }
}
