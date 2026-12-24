//! A convolution reverb: the signal through a recorded or a made impulse response.
//!
//! The convolution runs in the frequency domain (overlap-save) in two
//! segments with uniform parts:
//!
//! - The head: the first [`TAIL_START`] frames of the impulse in parts of
//!   [`BLOCK`] frames. Each input block goes through one FFT at the block end.
//!   The products of the older parts are made during the block, spread over
//!   its frames, so the block end does only the FFT, the newest part and the
//!   inverse FFT.
//! - The tail: the rest of the impulse in parts of [`TAIL_BLOCK`] frames. The
//!   work for one input block of the tail (the FFT, the products of all parts
//!   and the inverse FFT) runs in small steps during the next tail block. The
//!   tail starts late enough in the impulse that its result is ready in time.
//!
//! So no frame does the work of a whole long impulse, and the large tail parts
//! read much less memory for each frame than small parts would.
//!
//! The two channels share one complex FFT: the left side is the real part and
//! the right side the imaginary part. The FFT is `rustfft`, which picks the
//! vector code of the CPU (AVX, SSE or NEON). The spectra keep the real and
//! the imaginary values in separate arrays, so the products compile to vector
//! code too.
//!
//! The wet signal of a block comes one block later: the latency is [`BLOCK`]
//! frames. The dry signal has the same delay, and the engine compensates it.
//!
//! [`Convolution::new`] makes all buffers. [`Device::process`] does not allocate.

use std::f32::consts::PI;
use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::{Ramps, flush_tiny};
use crate::device::Device;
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
    ParamInfo::linear("Dry", 0.0, 1.0, 1.0, Unit::Percent),
    ParamInfo::linear("Wet", 0.0, 1.0, 0.3, Unit::Percent),
];

/// The length of one head part and the latency in frames.
pub const BLOCK: usize = 512;

/// The length of one tail part in frames.
pub const TAIL_BLOCK: usize = 4096;

/// The impulse frame where the tail starts. The tail result of an input
/// block is ready one tail block after the block ends. The output reads it
/// [`BLOCK`] frames late, so the tail must start `2 * TAIL_BLOCK - BLOCK`
/// frames into the impulse. It is a multiple of [`BLOCK`].
pub const TAIL_START: usize = 2 * TAIL_BLOCK - BLOCK;

/// The longest impulse in seconds. A longer file is cut.
pub const MAX_SECONDS: f32 = 10.0;

/// The longest pre-delay in seconds.
const MAX_PRE_DELAY: f32 = 0.25;

/// The spectra of a number of parts for one side: the real and the imaginary
/// values in separate arrays, `parts * bins` values each.
struct Spectra {
    re: Box<[f32]>,
    im: Box<[f32]>,
}

impl Spectra {
    fn zeros(len: usize) -> Self {
        Self {
            re: vec![0.0; len].into_boxed_slice(),
            im: vec![0.0; len].into_boxed_slice(),
        }
    }

    fn clear(&mut self) {
        self.re.fill(0.0);
        self.im.fill(0.0);
    }
}

/// Add the products `x * h` of two spectra to `sum`. All slices have the same length.
fn multiply_add(sum: (&mut [f32], &mut [f32]), x: (&[f32], &[f32]), h: (&[f32], &[f32])) {
    let (sum_re, sum_im) = sum;
    let n = sum_re.len();
    // The equal lengths let the compiler drop the bounds checks and use vectors.
    let (sum_im, x_re, x_im, h_re, h_im) =
        (&mut sum_im[..n], &x.0[..n], &x.1[..n], &h.0[..n], &h.1[..n]);
    for k in 0..n {
        sum_re[k] += x_re[k] * h_re[k] - x_im[k] * h_im[k];
        sum_im[k] += x_re[k] * h_im[k] + x_im[k] * h_re[k];
    }
}

/// One uniformly partitioned segment of the impulse. See the module documentation.
struct Segment {
    /// The part length in frames. The FFT has twice as many points.
    size: usize,
    /// The spectrum values of a real block: `size + 1`.
    bins: usize,
    /// The forward and the inverse FFT of `2 * size` points.
    forward_fft: Arc<dyn Fft<f32>>,
    inverse_fft: Arc<dyn Fft<f32>>,
    /// The work memory of the FFTs, made once.
    scratch: Box<[Complex32]>,
    parts: usize,
    /// The spectra of the impulse parts for each side.
    impulse: [Spectra; 2],
    /// The spectra of the last `parts` input blocks for each side, a ring.
    history: [Spectra; 2],
    /// The ring slot of the newest input block.
    newest: usize,
    /// The input of the last two blocks for each side (overlap-save).
    window: [Box<[f32]>; 2],
    /// The FFT work buffer: left + j right.
    buffer: Box<[Complex32]>,
    /// The sum of the products for each side.
    sum: [Spectra; 2],
    /// The work steps that are done in the current block.
    done: usize,
}

impl Segment {
    /// Make a segment with parts of `size` frames for the impulse frames
    /// `start..end` of both sides. Give `None` if the range is empty.
    fn new(size: usize, sides: [&[f32]; 2], start: usize, end: usize) -> Option<Self> {
        if end <= start {
            return None;
        }
        let parts = (end - start).div_ceil(size);
        let bins = size + 1;
        let mut planner = FftPlanner::new();
        let forward_fft = planner.plan_fft_forward(2 * size);
        let inverse_fft = planner.plan_fft_inverse(2 * size);
        let scratch_len = forward_fft
            .get_inplace_scratch_len()
            .max(inverse_fft.get_inplace_scratch_len());
        let mut scratch = vec![Complex32::default(); scratch_len].into_boxed_slice();
        let mut buffer = vec![Complex32::default(); 2 * size].into_boxed_slice();
        let mut spectra = |side: &[f32]| {
            let mut out = Spectra::zeros(parts * bins);
            for part in 0..parts {
                buffer.fill(Complex32::default());
                let from = start + part * size;
                let to = (from + size).min(end);
                for (n, v) in side.iter().take(to).skip(from).enumerate() {
                    buffer[n].re = *v;
                }
                forward_fft.process_with_scratch(&mut buffer, &mut scratch);
                for (k, value) in buffer[..bins].iter().enumerate() {
                    out.re[part * bins + k] = value.re;
                    out.im[part * bins + k] = value.im;
                }
            }
            out
        };
        let impulse = [spectra(sides[0]), spectra(sides[1])];
        Some(Self {
            size,
            bins,
            forward_fft,
            inverse_fft,
            scratch,
            parts,
            impulse,
            history: [Spectra::zeros(parts * bins), Spectra::zeros(parts * bins)],
            newest: 0,
            window: [
                vec![0.0; 2 * size].into_boxed_slice(),
                vec![0.0; 2 * size].into_boxed_slice(),
            ],
            buffer,
            sum: [Spectra::zeros(bins), Spectra::zeros(bins)],
            done: 0,
        })
    }

    /// Copy the input window into the FFT buffer and move the window by one part.
    fn take_window(&mut self) {
        for ((value, left), right) in self
            .buffer
            .iter_mut()
            .zip(&*self.window[0])
            .zip(&*self.window[1])
        {
            *value = Complex32::new(*left, *right);
        }
        let size = self.size;
        for side in &mut self.window {
            side.copy_within(size.., 0);
        }
    }

    /// Transform the FFT buffer and put the spectra of the two real sides
    /// into a new history slot.
    fn forward(&mut self) {
        self.forward_fft
            .process_with_scratch(&mut self.buffer, &mut self.scratch);
        self.newest = (self.newest + 1) % self.parts;
        let slot = self.newest * self.bins;
        let n = 2 * self.size;
        for k in 0..self.bins {
            let (x_re, x_im) = (self.buffer[k].re, self.buffer[k].im);
            let mirror = (n - k) % n;
            // The conjugate of the mirror value.
            let (y_re, y_im) = (self.buffer[mirror].re, -self.buffer[mirror].im);
            // The spectra of the two real signals from the spectrum of the complex signal.
            self.history[0].re[slot + k] = 0.5 * (x_re + y_re);
            self.history[0].im[slot + k] = 0.5 * (x_im + y_im);
            self.history[1].re[slot + k] = 0.5 * (x_im - y_im);
            self.history[1].im[slot + k] = -0.5 * (x_re - y_re);
        }
    }

    /// Add the product of impulse part `part` and the input block `part`
    /// blocks before the block at ring slot `newest` to the sums.
    fn multiply(&mut self, part: usize, newest: usize) {
        let bins = self.bins;
        let input = ((newest + self.parts - part) % self.parts) * bins;
        let parts = part * bins..(part + 1) * bins;
        for side in 0..2 {
            let (history, impulse, sum) = (
                &self.history[side],
                &self.impulse[side],
                &mut self.sum[side],
            );
            multiply_add(
                (&mut sum.re, &mut sum.im),
                (
                    &history.re[input..input + bins],
                    &history.im[input..input + bins],
                ),
                (&impulse.re[parts.clone()], &impulse.im[parts.clone()]),
            );
        }
    }

    /// Turn the sums back into a time signal: the result is in the second
    /// half of the FFT buffer, `size` times too large. The sums start again at zero.
    fn inverse(&mut self) {
        let n = 2 * self.size;
        for k in 0..n {
            // Z = YL + j YR, with the mirror half of each.
            let (l_re, l_im, r_re, r_im) = if k < self.bins {
                (
                    self.sum[0].re[k],
                    self.sum[0].im[k],
                    self.sum[1].re[k],
                    self.sum[1].im[k],
                )
            } else {
                let m = n - k;
                (
                    self.sum[0].re[m],
                    -self.sum[0].im[m],
                    self.sum[1].re[m],
                    -self.sum[1].im[m],
                )
            };
            self.buffer[k] = Complex32::new(l_re - r_im, l_im + r_re);
        }
        self.inverse_fft
            .process_with_scratch(&mut self.buffer, &mut self.scratch);
        for sum in &mut self.sum {
            sum.clear();
        }
    }

    fn reset(&mut self) {
        for side in 0..2 {
            self.history[side].clear();
            self.sum[side].clear();
            self.window[side].fill(0.0);
        }
        self.buffer.fill(Complex32::default());
        self.newest = 0;
        self.done = 0;
    }
}

/// The convolution reverb. See the module documentation.
pub struct Convolution {
    ramps: Ramps<4>,
    /// The impulse frames before [`TAIL_START`], in parts of [`BLOCK`].
    head: Segment,
    /// The impulse frames from [`TAIL_START`], in parts of [`TAIL_BLOCK`].
    tail: Option<Segment>,
    /// The wet output of the head for the current block, for each side.
    wet: [Box<[f32]>; 2],
    /// The wet output of the tail for the next two tail blocks, a ring for each side.
    tail_wet: [Box<[f32]>; 2],
    /// Tells if the tail has an input block to work on.
    tail_pending: bool,
    /// The frame count at the start of the current tail block.
    tail_block_start: usize,
    /// The dry input of the last block, for the dry delay.
    dry: [Box<[f32]>; 2],
    /// The frame in the current head block.
    fill: usize,
    /// The frames since the start or the last reset (it wraps).
    time: usize,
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
        let key = impulse_key(sides, length);
        let head = Segment::new(BLOCK, sides, 0, length.min(TAIL_START))
            .expect("the head has at least one frame");
        let tail = Segment::new(TAIL_BLOCK, sides, TAIL_START, length);
        let block = |n: usize| vec![0.0_f32; n].into_boxed_slice();
        let pre_len = (MAX_PRE_DELAY * sample_rate) as usize + 1;
        Self {
            ramps,
            head,
            tail,
            wet: [block(BLOCK), block(BLOCK)],
            tail_wet: [block(2 * TAIL_BLOCK), block(2 * TAIL_BLOCK)],
            tail_pending: false,
            tail_block_start: 0,
            dry: [block(BLOCK), block(BLOCK)],
            fill: 0,
            time: 0,
            pre: [block(pre_len), block(pre_len)],
            pre_index: 0,
            sample_rate,
            key,
        }
    }

    /// The number of impulse parts: the head parts of [`BLOCK`] frames and
    /// the tail parts of [`TAIL_BLOCK`] frames.
    pub fn parts(&self) -> usize {
        self.head.parts + self.tail.as_ref().map_or(0, |tail| tail.parts)
    }

    /// Do the head work for the frame `fill` (1 to [`BLOCK`]) of the current
    /// block: a share of the products of the older parts, and at the block
    /// end the newest part and the wet block.
    fn head_frame(&mut self, fill: usize) {
        let head = &mut self.head;
        // The parts 1.. use input blocks that exist now. They are for the next
        // block end, when the ring slot after `newest` gets the new block.
        let older = head.parts - 1;
        let target = (older * fill).div_ceil(BLOCK);
        let next = (head.newest + 1) % head.parts;
        while head.done < target {
            head.done += 1;
            head.multiply(head.done, next);
        }
        if fill == BLOCK {
            head.take_window();
            head.forward();
            let newest = head.newest;
            head.multiply(0, newest);
            head.inverse();
            let scale = 1.0 / (2 * BLOCK) as f32;
            for (i, value) in head.buffer[BLOCK..].iter().enumerate() {
                self.wet[0][i] = value.re * scale;
                self.wet[1][i] = value.im * scale;
            }
            head.done = 0;
        }
    }

    /// Do a share of the tail work for the frame `fill` (1 to [`TAIL_BLOCK`])
    /// of the current tail block. The steps: the FFT of the last input block,
    /// one product for each part, then the inverse FFT into the output ring.
    fn tail_frame(&mut self, fill: usize) {
        let Some(tail) = self.tail.as_mut() else {
            return;
        };
        if self.tail_pending {
            let steps = tail.parts + 2;
            let target = (steps * fill).div_ceil(TAIL_BLOCK);
            while tail.done < target {
                let step = tail.done;
                tail.done += 1;
                if step == 0 {
                    tail.forward();
                } else if step <= tail.parts {
                    let newest = tail.newest;
                    tail.multiply(step - 1, newest);
                } else {
                    tail.inverse();
                    // The result of the block before this tail block plays in the
                    // next tail block: the output reads it [`BLOCK`] frames late.
                    let at = self.tail_block_start.wrapping_add(TAIL_BLOCK);
                    let mask = 2 * TAIL_BLOCK - 1;
                    let scale = 1.0 / (2 * TAIL_BLOCK) as f32;
                    for (i, value) in tail.buffer[TAIL_BLOCK..].iter().enumerate() {
                        let slot = at.wrapping_add(i) & mask;
                        self.tail_wet[0][slot] = value.re * scale;
                        self.tail_wet[1][slot] = value.im * scale;
                    }
                }
            }
        }
        if fill == TAIL_BLOCK {
            tail.take_window();
            tail.done = 0;
            self.tail_pending = true;
            self.tail_block_start = self.time.wrapping_add(1);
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
        let slot = self.time & (2 * TAIL_BLOCK - 1);
        let (tail_left, tail_right) = (self.tail_wet[0][slot], self.tail_wet[1][slot]);
        self.tail_wet[0][slot] = 0.0;
        self.tail_wet[1][slot] = 0.0;
        let out = (
            self.dry[0][n] * dry + flush_tiny(self.wet[0][n] + tail_left) * wet,
            self.dry[1][n] * dry + flush_tiny(self.wet[1][n] + tail_right) * wet,
        );
        self.dry[0][n] = left;
        self.dry[1][n] = right;
        self.head.window[0][BLOCK + n] = in_left;
        self.head.window[1][BLOCK + n] = in_right;
        let tail_fill = self.time % TAIL_BLOCK;
        if let Some(tail) = self.tail.as_mut() {
            tail.window[0][TAIL_BLOCK + tail_fill] = in_left;
            tail.window[1][TAIL_BLOCK + tail_fill] = in_right;
        }
        self.fill += 1;
        self.head_frame(self.fill);
        self.tail_frame(tail_fill + 1);
        if self.fill == BLOCK {
            self.fill = 0;
        }
        self.time = self.time.wrapping_add(1);
        out
    }

    fn latency(&self) -> u32 {
        BLOCK as u32
    }

    fn instance_key(&self) -> u64 {
        self.key
    }

    fn reset(&mut self) {
        self.head.reset();
        if let Some(tail) = self.tail.as_mut() {
            tail.reset();
        }
        for side in 0..2 {
            self.wet[side].fill(0.0);
            self.tail_wet[side].fill(0.0);
            self.dry[side].fill(0.0);
            self.pre[side].fill(0.0);
        }
        self.tail_pending = false;
        self.tail_block_start = 0;
        self.fill = 0;
        self.time = 0;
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
    fn a_long_impulse_with_head_and_tail_is_the_direct_convolution() {
        // A dense start and single taps in the head, at the tail start and in
        // later tail parts. The direct sum runs over the taps that are not zero.
        let length = TAIL_START + 3 * TAIL_BLOCK + 700;
        let mut left_impulse = vec![0.0_f32; length];
        let mut right_impulse = vec![0.0_f32; length - 2_000];
        for (n, v) in noise(600, 13).into_iter().enumerate() {
            left_impulse[n] = v;
            right_impulse[n] = -0.5 * v;
        }
        for (i, at) in [
            700,
            BLOCK * 7 + 3,
            TAIL_START - 1,
            TAIL_START,
            TAIL_START + 1,
        ]
        .into_iter()
        .chain((1..40).map(|k| TAIL_START + k * 300))
        .enumerate()
        {
            left_impulse[at] = 0.7 - 0.01 * i as f32;
            if at < right_impulse.len() {
                right_impulse[at] = 0.3 + 0.005 * i as f32;
            }
        }
        let mut values = defaults(&PARAMS);
        values[DRY] = 0.0;
        values[WET] = 1.0;
        let mut reverb = Convolution::new(48_000.0, &values, Some([&left_impulse, &right_impulse]));
        assert_eq!(reverb.parts(), TAIL_START / BLOCK + 4);
        let input_left = noise(length + 3 * TAIL_BLOCK, 3);
        let input_right = noise(length + 3 * TAIL_BLOCK, 5);
        let output: Vec<(f32, f32)> = input_left
            .iter()
            .zip(&input_right)
            .map(|(l, r)| reverb.process(*l, *r))
            .collect();
        let sparse = |impulse: &[f32], input: &[f32], n: usize| -> f32 {
            impulse
                .iter()
                .enumerate()
                .take(n + 1)
                .filter(|(_, h)| **h != 0.0)
                .map(|(k, h)| input[n - k] * h)
                .sum()
        };
        let mut worst = 0.0_f32;
        for (n, (left, right)) in output.iter().enumerate().skip(BLOCK) {
            worst = worst
                .max((left - sparse(&left_impulse, &input_left, n - BLOCK)).abs())
                .max((right - sparse(&right_impulse, &input_right, n - BLOCK)).abs());
        }
        assert!(worst < 1e-4, "largest difference {worst}");
        // After a reset the reverb starts again from silence.
        reverb.reset();
        let again: Vec<(f32, f32)> = input_left
            .iter()
            .zip(&input_right)
            .map(|(l, r)| reverb.process(*l, *r))
            .collect();
        assert_eq!(again, output);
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
