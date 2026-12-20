//! The spectral processor: a short-time Fourier transform with four changes.
//!
//! The input goes in frames of [`SIZE`] samples with a Hann window, a new
//! frame each [`HOP`] samples. Each frame changes in the spectrum:
//!
//! - Blur: the level of each bin follows the input slowly (a smear in time).
//! - Shift: each bin moves by a pitch ratio. A phase vocoder keeps the true
//!   frequency of each bin, so a shifted tone stays a tone.
//! - Freeze: the levels stay, the phases turn at the frequency of each bin
//!   (the parameter or a high "Freeze" input).
//! - Whisper: random phases, from none to all.
//!
//! The blur, shift, whisper and mix inputs add to their parameters once for
//! each block. The inverse transform adds the frames with the same window. The output
//! has [`SIZE`] samples of latency. The dry signal of the mix has the same delay.

use std::f32::consts::TAU;
use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::{Dsp, Io, high};

/// The frame size in samples.
pub const SIZE: usize = 1_024;

/// The samples between two frames.
const HOP: usize = SIZE / 4;

/// The bins from 0 Hz to the Nyquist frequency.
const BINS: usize = SIZE / 2 + 1;

/// The gain of the overlap-add: the Hann window twice at 75 % overlap adds up to 1.5.
const OVERLAP_GAIN: f32 = 1.0 / (1.5 * SIZE as f32);

/// A spectral processor.
pub(super) struct Spectral {
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    window: Box<[f32]>,
    /// The last [`SIZE`] input samples, the oldest at `cursor`.
    input: Box<[f32]>,
    /// The overlap-add of the output, the next sample at `cursor`.
    output: Box<[f32]>,
    cursor: usize,
    /// The samples since the last frame.
    count: usize,
    spectrum: Box<[Complex32]>,
    scratch: Box<[Complex32]>,
    /// The level of each bin after the blur (the frozen levels in a freeze).
    levels: Box<[f32]>,
    /// The phase of each bin of the frame before (analysis).
    last_phase: Box<[f32]>,
    /// The phase of each bin of the output (synthesis).
    phase: Box<[f32]>,
    /// The shifted levels and true frequencies (radians per sample).
    moved: Box<[(f32, f32)]>,
    random: u32,
}

impl Spectral {
    /// Make the processor. Call this on the UI thread: it allocates.
    pub(super) fn new(seed: u32) -> Self {
        let mut planner = FftPlanner::new();
        let forward = planner.plan_fft_forward(SIZE);
        let inverse = planner.plan_fft_inverse(SIZE);
        let scratch = forward
            .get_inplace_scratch_len()
            .max(inverse.get_inplace_scratch_len());
        let zero = Complex32::new(0.0, 0.0);
        Self {
            forward,
            inverse,
            window: (0..SIZE)
                .map(|i| 0.5 - 0.5 * (TAU * i as f32 / SIZE as f32).cos())
                .collect(),
            input: vec![0.0; SIZE].into_boxed_slice(),
            output: vec![0.0; SIZE].into_boxed_slice(),
            cursor: 0,
            count: 0,
            spectrum: vec![zero; SIZE].into_boxed_slice(),
            scratch: vec![zero; scratch].into_boxed_slice(),
            levels: vec![0.0; BINS].into_boxed_slice(),
            last_phase: vec![0.0; BINS].into_boxed_slice(),
            phase: vec![0.0; BINS].into_boxed_slice(),
            moved: vec![(0.0, 0.0); BINS].into_boxed_slice(),
            random: seed | 1,
        }
    }

    /// Give a random value from 0 to 1 (xorshift).
    fn next_random(&mut self) -> f32 {
        let mut x = self.random;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.random = x;
        x as f32 / u32::MAX as f32
    }

    /// Transform the last [`SIZE`] input samples, change the spectrum and
    /// add the result to the output.
    fn frame(&mut self, blur: f32, ratio: f32, freeze: bool, whisper: f32) {
        for i in 0..SIZE {
            let x = self.input[(self.cursor + i) % SIZE] * self.window[i];
            self.spectrum[i] = Complex32::new(x, 0.0);
        }
        self.forward
            .process_with_scratch(&mut self.spectrum, &mut self.scratch);
        let plain = (ratio - 1.0).abs() < 1e-4 && !freeze && whisper <= 0.0;
        for slot in self.moved.iter_mut() {
            *slot = (0.0, 0.0);
        }
        for k in 0..BINS {
            let bin = self.spectrum[k];
            let center = TAU * k as f32 / SIZE as f32;
            let phase = bin.im.atan2(bin.re);
            let delta = wrap(phase - self.last_phase[k] - center * HOP as f32);
            self.last_phase[k] = phase;
            if !freeze {
                self.levels[k] = blur * self.levels[k] + (1.0 - blur) * bin.norm();
            }
            if plain {
                self.phase[k] = phase;
                continue;
            }
            let frequency = center + delta / HOP as f32;
            let target = (k as f32 * ratio).round() as usize;
            if let Some(slot) = self.moved.get_mut(target) {
                slot.0 += self.levels[k];
                slot.1 = frequency * ratio;
            }
        }
        for k in 0..BINS {
            let level = if plain {
                self.levels[k]
            } else {
                let (level, frequency) = self.moved[k];
                let frequency = if freeze {
                    TAU * k as f32 / SIZE as f32
                } else {
                    frequency
                };
                let noise = whisper * TAU * self.next_random();
                self.phase[k] = wrap(self.phase[k] + frequency * HOP as f32 + noise);
                level
            };
            // With new phases, the bins at 0 Hz and at the Nyquist frequency
            // stay real. A random or moved phase there gives a rumble: 0 Hz goes away.
            if !plain && k == 0 {
                self.spectrum[k] = Complex32::new(0.0, 0.0);
                continue;
            }
            if !plain && k == BINS - 1 {
                self.spectrum[k] = Complex32::new(level, 0.0);
                continue;
            }
            let (sin, cos) = self.phase[k].sin_cos();
            self.spectrum[k] = Complex32::new(level * cos, level * sin);
        }
        // The upper half mirrors the lower half: the output is real.
        for k in BINS..SIZE {
            self.spectrum[k] = self.spectrum[SIZE - k].conj();
        }
        self.inverse
            .process_with_scratch(&mut self.spectrum, &mut self.scratch);
        for i in 0..SIZE {
            let place = (self.cursor + i) % SIZE;
            self.output[place] += self.spectrum[i].re * self.window[i] * OVERLAP_GAIN;
        }
    }
}

/// Give a phase in radians from -PI to PI.
fn wrap(phase: f32) -> f32 {
    phase - TAU * (phase / TAU).round()
}

impl Dsp for Spectral {
    fn process(&mut self, io: &mut Io<'_>) {
        let first = |input: usize| io.input(input).first().copied().unwrap_or(0.0);
        let blur = (io.param(0) + first(2)).clamp(0.0, 0.99);
        let ratio = ((io.param(1) + first(3)).clamp(-48.0, 48.0) / 12.0).exp2();
        let whisper = (io.param(3) + first(4)).clamp(0.0, 1.0);
        let mix = (io.param(4) + first(5)).clamp(0.0, 1.0);
        let (input, freeze_in) = (io.input(0), io.input(1));
        for i in 0..io.frames {
            let freeze = io.param(2) >= 0.5 || high(freeze_in[i]);
            let dry = self.input[self.cursor];
            self.input[self.cursor] = input[i];
            let wet = self.output[self.cursor];
            self.output[self.cursor] = 0.0;
            self.cursor = (self.cursor + 1) % SIZE;
            self.count += 1;
            if self.count >= HOP {
                self.count = 0;
                self.frame(blur, ratio, freeze, whisper);
            }
            io.outs[i] = dry + (wet - dry) * mix;
        }
    }
}
