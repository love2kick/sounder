//! User wavetables for the oscillators of Synth v2: the band-limited copies
//! of a [`TableData`] and the import of tables from audio.
//!
//! A [`WaveBank`] has [`LEVELS`] copies of each frame: copy `n` has the
//! harmonics up to `512 >> n`, the same levels as the built-in tables
//! ([`crate::wavetable`]). Each copy has more samples than twice its
//! highest harmonic (see [`LENGTHS`]), and the read is a cubic (Catmull-Rom)
//! interpolation. Thus the images of the interpolation stay under -95 dB
//! for a saw (the test sweeps 30 Hz to 10 kHz), and the oscillator has no
//! audible aliasing at all pitches. A frame takes 54 kB: a table of 256
//! frames takes 14 MB.
//!
//! [`bank`] makes a bank once for each table content and keeps it while a
//! synth uses it. [`make_table`] makes a table from audio: frames of a
//! fixed size (a wavetable file, also with the `clm` chunk of Serum), one
//! cycle, or a sample cut into frames at its pitch.
//!
//! Everything here except the reads allocates: call it outside the audio
//! thread. The reads ([`WaveBank::sample`], [`WaveBank::sample_level`]) do
//! not allocate.

use std::sync::{Arc, Mutex, Weak};

use rustfft::FftPlanner;
use rustfft::num_complex::Complex32;
use sounder_core::wave::{FRAME_SIZE, MAX_FRAMES, TableData};

use crate::analysis::detect_pitch;

pub use crate::wavetable::{LEVELS, level_for};

/// The highest harmonic of the full copy (level 0), as in the built-in tables.
pub const TOP_HARMONIC: usize = crate::wavetable::SIZE / 2;

/// The number of samples of the copy of each level: 8 or more for each
/// harmonic. The copies with few harmonics need more because their highest
/// harmonic is loud.
pub const LENGTHS: [usize; LEVELS] = [4096, 4096, 2048, 1024, 1024, 512, 256, 256, 128, 64];

/// The extra samples of a copy for the cubic read: one before, two after.
const GUARD: usize = 3;

/// The shortest and the longest frame of a wavetable file, in samples.
pub const FRAME_RANGE: (usize, usize) = (256, 4096);

/// The number of frames of a sample that the import cuts into frames.
pub const CUT_FRAMES: usize = 64;

/// The part of a cut frame at its end that fades into the cycle before it.
const SEAM: f32 = 0.1;

/// A user wavetable with band-limited copies. See the module documentation.
pub struct WaveBank {
    frames: usize,
    /// The samples of all copies of one frame.
    stride: usize,
    /// The start of the copy of each level in the samples of a frame.
    offsets: [usize; LEVELS],
    samples: Vec<f32>,
}

impl std::fmt::Debug for WaveBank {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WaveBank")
            .field("frames", &self.frames)
            .finish()
    }
}

impl WaveBank {
    /// Make the band-limited copies of the frames of `table`. Drop the DC
    /// part of each frame.
    pub fn new(table: &TableData) -> Self {
        let mut offsets = [0; LEVELS];
        let mut stride = 0;
        for (offset, length) in offsets.iter_mut().zip(LENGTHS) {
            *offset = stride;
            stride += length + GUARD;
        }
        let frames = table.frame_count();
        let mut samples = vec![0.0; frames * stride];
        let mut planner = FftPlanner::<f32>::new();
        let forward = planner.plan_fft_forward(FRAME_SIZE);
        let mut spectrum = vec![Complex32::default(); FRAME_SIZE];
        let mut wave = Vec::new();
        for frame in 0..frames {
            for (bin, sample) in spectrum.iter_mut().zip(table.frame(frame)) {
                *bin = Complex32::new(*sample, 0.0);
            }
            forward.process(&mut spectrum);
            for level in 0..LEVELS {
                let length = LENGTHS[level];
                let highest = (TOP_HARMONIC >> level).min(length / 2 - 1);
                synthesize(
                    &mut planner,
                    &spectrum[..=highest],
                    FRAME_SIZE,
                    length,
                    &mut wave,
                );
                let start = frame * stride + offsets[level];
                let copy = &mut samples[start..start + length + GUARD];
                copy[0] = wave[length - 1];
                copy[1..=length].copy_from_slice(&wave);
                copy[length + 1] = wave[0];
                copy[length + 2] = wave[1];
            }
        }
        Self {
            frames,
            stride,
            offsets,
            samples,
        }
    }

    /// The number of frames.
    pub fn frame_count(&self) -> usize {
        self.frames
    }

    /// Give the sample at `phase` (cycles, 0 to 1) and `position` (0 to 1)
    /// for an oscillator with the phase `increment` for each sample. The
    /// position crossfades the two nearest frames.
    #[inline]
    pub fn sample(&self, phase: f32, position: f32, increment: f32) -> f32 {
        self.morph(phase, position, level_for(increment))
    }

    /// Give the sample at `phase` and `position` of copy `level`, a level
    /// from 0 with a part: the part crossfades two levels. From
    /// `LEVELS - 1` to `LEVELS` the sound fades out.
    pub fn sample_level(&self, phase: f32, position: f32, level: f32) -> f32 {
        let level = level.max(0.0);
        let first = level as usize;
        if first >= LEVELS {
            return 0.0;
        }
        let mix = level - first as f32;
        let a = self.morph(phase, position, first);
        if mix == 0.0 {
            return a;
        }
        let b = if first + 1 < LEVELS {
            self.morph(phase, position, first + 1)
        } else {
            0.0
        };
        a + (b - a) * mix
    }

    /// Give the sample of copy `level` with the crossfade of the frames.
    ///
    /// The spline is linear in its points: the crossfade of the points of
    /// the two frames and one spline give the crossfade of two splines.
    #[inline]
    fn morph(&self, phase: f32, position: f32, level: usize) -> f32 {
        let place = position.clamp(0.0, 1.0) * (self.frames - 1) as f32;
        let frame = place as usize;
        let mix = place - frame as f32;
        let length = LENGTHS[level];
        let x = phase * length as f32;
        let index = (x as usize).min(length - 1);
        let t = x - index as f32;
        let start = frame * self.stride + self.offsets[level] + index;
        let a = &self.samples[start..start + 4];
        if mix == 0.0 || frame + 1 >= self.frames {
            return catmull_rom(a[0], a[1], a[2], a[3], t);
        }
        let b = &self.samples[start + self.stride..start + self.stride + 4];
        let p = |n: usize| a[n] + (b[n] - a[n]) * mix;
        catmull_rom(p(0), p(1), p(2), p(3), t)
    }
}

/// Give the Catmull-Rom spline between `b` and `c` at `t` (0 to 1).
#[inline(always)]
fn catmull_rom(a: f32, b: f32, c: f32, d: f32, t: f32) -> f32 {
    let c1 = 0.5 * (c - a);
    let c2 = a - 2.5 * b + 2.0 * c - 0.5 * d;
    let c3 = 0.5 * (d - a) + 1.5 * (b - c);
    ((c3 * t + c2) * t + c1) * t + b
}

/// Fill `out` with `length` samples of one cycle with the harmonics 1 and up
/// of `bins` (the bins of an FFT of `size` points; bin 0, the DC, is not used).
fn synthesize(
    planner: &mut FftPlanner<f32>,
    bins: &[Complex32],
    size: usize,
    length: usize,
    out: &mut Vec<f32>,
) {
    let mut spectrum = vec![Complex32::default(); length];
    // The inverse FFT has no `1 / length` scale: the bins of `size` points
    // give the amplitudes of `size` samples.
    let scale = 1.0 / size as f32;
    for (h, bin) in bins.iter().enumerate().skip(1).take(length / 2 - 1) {
        spectrum[h] = bin * scale;
        spectrum[length - h] = bin.conj() * scale;
    }
    planner.plan_fft_inverse(length).process(&mut spectrum);
    out.clear();
    out.extend(spectrum.iter().map(|c| c.re));
}

/// The banks that synths use now, with the key of their table.
static BANKS: Mutex<Vec<(u64, Weak<WaveBank>)>> = Mutex::new(Vec::new());

/// Give the bank of `table`: the bank that a synth uses now for the same
/// content, or a new bank. Making a bank of 256 frames takes about 0.1 s.
pub fn bank(table: &TableData) -> Arc<WaveBank> {
    let key = table.key();
    // A poisoned lock has a list that is still correct: take it.
    let mut banks = BANKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    banks.retain(|(_, bank)| bank.strong_count() > 0);
    if let Some(bank) = banks
        .iter()
        .find(|(k, _)| *k == key)
        .and_then(|(_, bank)| bank.upgrade())
    {
        return bank;
    }
    let bank = Arc::new(WaveBank::new(table));
    banks.push((key, Arc::downgrade(&bank)));
    bank
}

/// How [`make_table`] reads the audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableForm {
    /// Find the form: the `clm` frame size, frames of 2048 samples, one
    /// cycle of 256 to 4096 samples, else [`TableForm::Cut`] with
    /// [`CUT_FRAMES`] frames.
    Auto,
    /// Frames of this number of samples (256 to 4096), one after the other.
    Frames(usize),
    /// A sample with a pitch, cut into this number of frames of one cycle
    /// each, at equal distances.
    Cut(usize),
}

/// Make a table from mono `samples` at `sample_rate` in the form `form`.
/// `clm_size` is the frame size of the `clm` chunk of the file, if any.
///
/// The frames get [`FRAME_SIZE`] samples (a resample through the spectrum),
/// no DC part and one gain for all frames: the loudest frame has a peak of 1.
///
/// # Errors
///
/// Gives a message for silence, a frame size out of range or audio shorter than one frame.
pub fn make_table(
    name: &str,
    samples: &[f32],
    sample_rate: f32,
    form: TableForm,
    clm_size: Option<usize>,
) -> Result<TableData, String> {
    let form = match form {
        TableForm::Auto => auto_form(samples.len(), clm_size),
        form => form,
    };
    let mut frames = match form {
        TableForm::Frames(size) => {
            if !(FRAME_RANGE.0..=FRAME_RANGE.1).contains(&size) {
                return Err(format!(
                    "The frame size must be {} to {} samples.",
                    FRAME_RANGE.0, FRAME_RANGE.1
                ));
            }
            if samples.len() < size {
                return Err(format!(
                    "The audio has {} samples: less than one frame of {size}.",
                    samples.len()
                ));
            }
            samples
                .chunks_exact(size)
                .take(MAX_FRAMES)
                .flat_map(|cycle| resample_cycle(cycle, size as f32))
                .collect()
        }
        TableForm::Cut(count) => cut_frames(samples, sample_rate, count.clamp(1, MAX_FRAMES))?,
        TableForm::Auto => unreachable!("the form is known"),
    };
    let peak = frames.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    if peak < 1e-6 {
        return Err("The audio is silent.".into());
    }
    for sample in &mut frames {
        *sample /= peak;
    }
    TableData::new(name, frames).ok_or_else(|| "The audio has no full frame.".to_owned())
}

/// Give the form of audio with `length` samples for [`TableForm::Auto`].
fn auto_form(length: usize, clm_size: Option<usize>) -> TableForm {
    if let Some(size) = clm_size {
        return TableForm::Frames(size);
    }
    if length >= FRAME_SIZE
        && length.is_multiple_of(FRAME_SIZE)
        && length / FRAME_SIZE <= MAX_FRAMES
    {
        TableForm::Frames(FRAME_SIZE)
    } else if (FRAME_RANGE.0..=FRAME_RANGE.1).contains(&length) {
        TableForm::Frames(length)
    } else {
        TableForm::Cut(CUT_FRAMES)
    }
}

/// Give one frame of [`FRAME_SIZE`] samples from one cycle of `length`
/// samples (with a part): the harmonics up to the frame limit, without DC.
fn resample_cycle(cycle: &[f32], length: f32) -> Vec<f32> {
    // Read the cycle at 2048 points first when its length has a part.
    let points = length.round() as usize;
    let mut planner = FftPlanner::<f32>::new();
    let mut spectrum: Vec<Complex32> = (0..points)
        .map(|n| Complex32::new(read_linear(cycle, n as f32 * length / points as f32), 0.0))
        .collect();
    planner.plan_fft_forward(points).process(&mut spectrum);
    let highest = (points / 2).saturating_sub(1).min(FRAME_SIZE / 2 - 1);
    let mut wave = Vec::new();
    synthesize(
        &mut planner,
        &spectrum[..=highest],
        points,
        FRAME_SIZE,
        &mut wave,
    );
    wave
}

/// Give the value of `samples` at the place `x` with a linear interpolation.
fn read_linear(samples: &[f32], x: f32) -> f32 {
    let index = (x as usize).min(samples.len() - 1);
    let t = x - index as f32;
    let a = samples[index];
    let b = samples.get(index + 1).copied().unwrap_or(a);
    a + (b - a) * t
}

/// Cut `samples` into `count` frames of one cycle at its pitch (2048 samples
/// without a pitch). The end of each cycle fades into the cycle before it,
/// so the frame has no step at its loop point.
fn cut_frames(samples: &[f32], sample_rate: f32, count: usize) -> Result<Vec<f32>, String> {
    let window = &samples[samples.len().saturating_sub(16_384) / 2..];
    let window = &window[..window.len().min(16_384)];
    let cycle = detect_pitch(window, sample_rate)
        .map_or(FRAME_SIZE as f32, |hz| sample_rate / hz)
        .clamp(FRAME_RANGE.0 as f32 / 8.0, FRAME_RANGE.1 as f32 * 2.0);
    // Each frame reads one cycle before its start for the fade.
    let span = samples.len() as f32 - 2.0 * cycle - 1.0;
    if span < 0.0 {
        return Err(format!(
            "The audio is too short: it needs two cycles of {cycle:.0} samples."
        ));
    }
    let count = count.min(span as usize + 1).max(1);
    let mut frames = Vec::with_capacity(count * FRAME_SIZE);
    let mut one = vec![0.0; cycle.ceil() as usize + 1];
    for k in 0..count {
        let start = cycle
            + if count > 1 {
                span * k as f32 / (count - 1) as f32
            } else {
                0.0
            };
        for (n, value) in one.iter_mut().enumerate() {
            let x = n as f32;
            let fade = ((x / cycle - (1.0 - SEAM)) / SEAM).clamp(0.0, 1.0);
            let now = read_linear(samples, start + x);
            let before = read_linear(samples, start + x - cycle);
            *value = now + (before - now) * fade;
        }
        frames.extend(resample_cycle(&one, cycle));
    }
    Ok(frames)
}

#[cfg(test)]
mod tests;
