//! The finished partitions of an impulse.

use std::sync::Arc;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::{BLOCK, MAX_SECONDS, TAIL_BLOCK, TAIL_START};

/// The spectra of a number of parts for one side: the real and the imaginary
/// values in separate arrays, `parts * bins` values each.
pub(super) struct Spectra {
    pub(super) re: Box<[f32]>,
    pub(super) im: Box<[f32]>,
}

impl Spectra {
    pub(super) fn zeros(len: usize) -> Self {
        Self {
            re: vec![0.0; len].into_boxed_slice(),
            im: vec![0.0; len].into_boxed_slice(),
        }
    }

    pub(super) fn clear(&mut self) {
        self.re.fill(0.0);
        self.im.fill(0.0);
    }
}

/// The forward and the inverse FFT for parts of one size.
#[derive(Clone)]
pub(super) struct Transforms {
    /// The part length in frames. The FFTs have twice as many points.
    pub(super) size: usize,
    pub(super) forward: Arc<dyn Fft<f32>>,
    pub(super) inverse: Arc<dyn Fft<f32>>,
}

impl Transforms {
    fn new(size: usize) -> Self {
        let mut planner = FftPlanner::new();
        Self {
            size,
            forward: planner.plan_fft_forward(2 * size),
            inverse: planner.plan_fft_inverse(2 * size),
        }
    }

    /// Make the work memory of the FFTs.
    pub(super) fn scratch(&self) -> Box<[Complex32]> {
        let len =
            (self.forward.get_inplace_scratch_len()).max(self.inverse.get_inplace_scratch_len());
        vec![Complex32::default(); len].into_boxed_slice()
    }
}

/// The spectra of a range of the impulse in uniform parts.
pub(super) struct Partition {
    pub(super) parts: usize,
    /// The spectra of the parts for each side.
    pub(super) sides: [Spectra; 2],
}

impl Partition {
    /// Transform the impulse frames `start..end` of both sides. Give `None`
    /// if the range is empty.
    fn new(transforms: &Transforms, sides: [&[f32]; 2], start: usize, end: usize) -> Option<Self> {
        if end <= start {
            return None;
        }
        let size = transforms.size;
        let parts = (end - start).div_ceil(size);
        let bins = size + 1;
        let mut scratch = transforms.scratch();
        let mut buffer = vec![Complex32::default(); 2 * size].into_boxed_slice();
        let sides = sides.map(|side| {
            let mut out = Spectra::zeros(parts * bins);
            for part in 0..parts {
                buffer.fill(Complex32::default());
                let from = start + part * size;
                let to = (from + size).min(end);
                for (n, v) in side.iter().take(to).skip(from).enumerate() {
                    buffer[n].re = *v;
                }
                transforms
                    .forward
                    .process_with_scratch(&mut buffer, &mut scratch);
                for (k, value) in buffer[..bins].iter().enumerate() {
                    out.re[part * bins + k] = value.re;
                    out.im[part * bins + k] = value.im;
                }
            }
            out
        });
        Some(Self { parts, sides })
    }
}

/// An impulse that is ready for the audio thread. It never changes, so reverbs share it.
pub struct Kernel {
    pub(super) head_transforms: Transforms,
    pub(super) tail_transforms: Transforms,
    /// The impulse frames before [`TAIL_START`], in parts of [`BLOCK`].
    pub(super) head: Partition,
    /// The impulse frames from [`TAIL_START`], in parts of [`TAIL_BLOCK`].
    pub(super) tail: Option<Partition>,
    /// A hash of the impulse.
    pub(super) key: u64,
}

impl Kernel {
    /// Transform an impulse with a left and a right side at a sample rate in
    /// Hz. The part after [`MAX_SECONDS`] has no effect. An empty impulse is silent.
    pub fn new(sides: [&[f32]; 2], sample_rate: f32) -> Self {
        let max = longest(sample_rate);
        let length = sides[0].len().max(sides[1].len()).clamp(1, max);
        let (head_transforms, tail_transforms) =
            (Transforms::new(BLOCK), Transforms::new(TAIL_BLOCK));
        Self {
            head: Partition::new(&head_transforms, sides, 0, length.min(TAIL_START))
                .expect("the head has at least one frame"),
            tail: Partition::new(&tail_transforms, sides, TAIL_START, length),
            key: impulse_key(sides, length),
            head_transforms,
            tail_transforms,
        }
    }

    /// The number of impulse parts: the head parts of [`BLOCK`] frames and
    /// the tail parts of [`TAIL_BLOCK`] frames.
    pub fn parts(&self) -> usize {
        self.head.parts + self.tail.as_ref().map_or(0, |tail| tail.parts)
    }
}

/// Give the frames of the longest impulse at a sample rate in Hz.
pub(super) fn longest(sample_rate: f32) -> usize {
    ((MAX_SECONDS * sample_rate) as usize).max(1)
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
