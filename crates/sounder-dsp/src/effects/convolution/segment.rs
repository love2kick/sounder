//! One uniformly partitioned segment of the convolution: the input side and the sums.

use rustfft::num_complex::Complex32;

use super::kernel::{Partition, Spectra, Transforms};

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

/// The input spectra and the sums of one segment. The impulse parts come from
/// a [`Partition`], so the segment can run two impulses during an exchange.
pub(super) struct Segment {
    transforms: Transforms,
    /// The spectrum values of a real block: `size + 1`.
    bins: usize,
    /// The work memory of the FFTs, made once.
    scratch: Box<[Complex32]>,
    /// The number of input blocks that the history holds.
    capacity: usize,
    /// The spectra of the last input blocks for each side, a ring.
    history: [Spectra; 2],
    /// The number of input blocks in the history since the start.
    filled: usize,
    /// The ring slot of the newest input block.
    newest: usize,
    /// The input of the last two blocks for each side (overlap-save).
    window: [Box<[f32]>; 2],
    /// The FFT work buffer: left + j right.
    buffer: Box<[Complex32]>,
    /// The sums of the products of two impulses, for each side.
    sums: [[Spectra; 2]; 2],
    /// The work steps that are done in the current block.
    pub(super) done: usize,
}

impl Segment {
    /// Make a segment that keeps `capacity` input blocks. The system gives the
    /// memory of the history page by page while the segment fills it.
    pub(super) fn new(transforms: &Transforms, capacity: usize) -> Self {
        let size = transforms.size;
        let bins = size + 1;
        let window = || vec![0.0; 2 * size].into_boxed_slice();
        let sum = || [Spectra::zeros(bins), Spectra::zeros(bins)];
        Self {
            transforms: transforms.clone(),
            bins,
            scratch: transforms.scratch(),
            capacity,
            history: [
                Spectra::zeros(capacity * bins),
                Spectra::zeros(capacity * bins),
            ],
            filled: 0,
            newest: 0,
            window: [window(), window()],
            buffer: vec![Complex32::default(); 2 * size].into_boxed_slice(),
            sums: [sum(), sum()],
            done: 0,
        }
    }

    /// Take the input frame `n` of the current block.
    #[inline]
    pub(super) fn write(&mut self, n: usize, frame: (f32, f32)) {
        let at = self.transforms.size + n;
        self.window[0][at] = frame.0;
        self.window[1][at] = frame.1;
    }

    /// Copy the input window into the FFT buffer and move the window by one part.
    pub(super) fn take_window(&mut self) {
        for ((value, left), right) in self
            .buffer
            .iter_mut()
            .zip(&*self.window[0])
            .zip(&*self.window[1])
        {
            *value = Complex32::new(*left, *right);
        }
        let size = self.transforms.size;
        for side in &mut self.window {
            side.copy_within(size.., 0);
        }
    }

    /// Transform the FFT buffer and put the spectra of the two real sides
    /// into a new history slot.
    pub(super) fn forward(&mut self) {
        self.transforms
            .forward
            .process_with_scratch(&mut self.buffer, &mut self.scratch);
        self.newest = (self.newest + 1) % self.capacity;
        self.filled = (self.filled + 1).min(self.capacity);
        let slot = self.newest * self.bins;
        let n = 2 * self.transforms.size;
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

    /// Add the product of part `part` of the impulse `which` (0 or 1) and the
    /// input block that is `age` blocks before the newest one to the sums of this impulse.
    pub(super) fn multiply(&mut self, which: usize, impulse: &Partition, part: usize, age: usize) {
        // A block before the start is silent.
        if part >= impulse.parts || age >= self.filled {
            return;
        }
        let bins = self.bins;
        let input = ((self.newest + self.capacity - age) % self.capacity) * bins;
        let input = input..input + bins;
        let parts = part * bins..(part + 1) * bins;
        for side in 0..2 {
            let (history, impulse, sum) = (
                &self.history[side],
                &impulse.sides[side],
                &mut self.sums[which][side],
            );
            multiply_add(
                (&mut sum.re, &mut sum.im),
                (&history.re[input.clone()], &history.im[input.clone()]),
                (&impulse.re[parts.clone()], &impulse.im[parts.clone()]),
            );
        }
    }

    /// Turn the sums of the impulse `which` back into a time signal and give
    /// each frame of the block to `out`. The sums start again at zero.
    pub(super) fn inverse(&mut self, which: usize, mut out: impl FnMut(usize, (f32, f32))) {
        let size = self.transforms.size;
        let n = 2 * size;
        let sum = &self.sums[which];
        for k in 0..n {
            // Z = YL + j YR, with the mirror half of each.
            let (l_re, l_im, r_re, r_im) = if k < self.bins {
                (sum[0].re[k], sum[0].im[k], sum[1].re[k], sum[1].im[k])
            } else {
                let m = n - k;
                (sum[0].re[m], -sum[0].im[m], sum[1].re[m], -sum[1].im[m])
            };
            self.buffer[k] = Complex32::new(l_re - r_im, l_im + r_re);
        }
        self.transforms
            .inverse
            .process_with_scratch(&mut self.buffer, &mut self.scratch);
        for sum in &mut self.sums[which] {
            sum.clear();
        }
        let scale = 1.0 / n as f32;
        for (i, value) in self.buffer[size..].iter().enumerate() {
            out(i, (value.re * scale, value.im * scale));
        }
    }

    /// Forget the input. The spectra in the history have no effect then.
    pub(super) fn reset(&mut self) {
        for side in 0..2 {
            self.window[side].fill(0.0);
            self.sums.iter_mut().for_each(|sum| sum[side].clear());
        }
        (self.filled, self.newest, self.done) = (0, 0, 0);
    }
}
