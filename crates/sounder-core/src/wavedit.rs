//! The edits of the wavetable editor: draw, formula frames, harmonics,
//! morph between key frames, normalize, remove DC, frames and the harmonic
//! stretch.
//!
//! An edit ([`WaveEdit`]) takes a table and gives a new table: the
//! controller keeps the old one for the undo. The drawing helpers
//! ([`draw_line`], [`draw_curve`], [`set_harmonic`]) change one frame for the
//! picture while the mouse moves, and the window sends the finished frame as
//! [`WaveEdit::SetFrame`]. [`make`] makes the samples of a [`Recipe`].
//!
//! All of this allocates: call it outside the audio thread.

pub mod expr;

use std::f32::consts::TAU;

use rustfft::FftPlanner;
use rustfft::num_complex::Complex32;
use serde::{Deserialize, Serialize};

use crate::wave::{FRAME_SIZE, MAX_FRAMES, Recipe, TableData};

pub use expr::{Expr, ExprError};

/// The number of harmonics that the editor shows and edits.
pub const EDIT_HARMONICS: usize = 64;

/// The number of frames that the harmonic stretch makes from a table of one frame.
pub const STRETCH_FRAMES: usize = 64;

/// The range of the amount of the harmonic stretch.
pub const STRETCH_RANGE: (f32, f32) = (-0.5, 3.0);

/// The most harmonic levels of one key frame of [`Recipe::Harmonics`].
pub const MAX_HARMONICS: usize = 256;

/// How the frames between two key frames come from them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MorphMode {
    /// A crossfade of the samples: the harmonics fade in and out.
    Crossfade,
    /// A crossfade of the level and the phase of each harmonic: the
    /// harmonics move from one level to the other without a dip.
    Spectral,
}

/// Which frames a formula fills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormulaFrames {
    /// One frame of the table: `y` is its position.
    One(usize),
    /// A new table of this number of frames (1 to [`MAX_FRAMES`]).
    Table(usize),
}

/// One edit of a wavetable. Frames count from 0.
#[derive(Debug, Clone, PartialEq)]
pub enum WaveEdit {
    /// Put the samples of one frame (drawn, a line, a curve or harmonics).
    SetFrame {
        /// The frame.
        frame: usize,
        /// [`FRAME_SIZE`] samples.
        samples: Vec<f32>,
    },
    /// Fill frames with the values of a formula (see [`expr`]).
    Formula {
        /// The formula text.
        text: String,
        /// The frames to fill.
        frames: FormulaFrames,
    },
    /// Keep the key frames and make the frames between them with a morph.
    /// The table gets `frames` frames: the key frames move to the same
    /// relative place.
    Morph {
        /// The key frames, at least one.
        keys: Vec<usize>,
        /// The number of frames of the new table.
        frames: usize,
        /// The kind of morph.
        mode: MorphMode,
    },
    /// Bring the peak of each frame to 1.
    Normalize,
    /// Remove the DC part (the mean) of each frame.
    RemoveDc,
    /// Put a sine frame after this frame.
    AddFrame(usize),
    /// Put a copy of this frame after it.
    DuplicateFrame(usize),
    /// Remove this frame. The last frame stays.
    RemoveFrame(usize),
    /// Stretch the distances between the harmonics: harmonic `h` moves to
    /// `1 + (h - 1) × (1 + a)`. The amount `a` grows from 0 on the first
    /// frame to this value on the last frame, so the position sweeps the
    /// stretch. A table of one frame first becomes [`STRETCH_FRAMES`] copies.
    Stretch(f32),
}

impl WaveEdit {
    /// The name of the edit for the undo history.
    pub fn label(&self) -> &'static str {
        match self {
            Self::SetFrame { .. } => "Draw wave",
            Self::Formula { .. } => "Wave formula",
            Self::Morph { .. } => "Morph frames",
            Self::Normalize => "Normalize frames",
            Self::RemoveDc => "Remove DC",
            Self::AddFrame(_) => "Add frame",
            Self::DuplicateFrame(_) => "Duplicate frame",
            Self::RemoveFrame(_) => "Remove frame",
            Self::Stretch(_) => "Harmonic stretch",
        }
    }
}

/// Apply `edit` to `table` (no table: an empty table of one silent frame)
/// and give the new table.
///
/// # Errors
///
/// Gives a message for a formula with an error, a frame that does not
/// exist, a frame of the wrong size, no key frames or a table that would
/// have no frames or too many.
pub fn apply(table: Option<&TableData>, edit: &WaveEdit) -> Result<TableData, String> {
    let (name, mut frames) = match table {
        Some(table) => (table.name.clone(), table.samples().to_vec()),
        None => ("Drawn".to_owned(), vec![0.0; FRAME_SIZE]),
    };
    let count = frames.len() / FRAME_SIZE;
    let check = |frame: usize| {
        if frame < count {
            Ok(())
        } else {
            Err(format!("The table has no frame {}.", frame + 1))
        }
    };
    let name = match edit {
        WaveEdit::SetFrame { frame, samples } => {
            check(*frame)?;
            if samples.len() != FRAME_SIZE {
                return Err(format!("A frame has {FRAME_SIZE} samples."));
            }
            frame_mut(&mut frames, *frame).copy_from_slice(samples);
            name
        }
        WaveEdit::Formula {
            text,
            frames: which,
        } => {
            let expr = Expr::parse(text).map_err(|e| format!("The formula has an error: {e}."))?;
            match *which {
                FormulaFrames::One(frame) => {
                    check(frame)?;
                    formula_frame(&expr, frame, count, frame_mut(&mut frames, frame));
                    name
                }
                FormulaFrames::Table(new) => {
                    let new = check_count(new)?;
                    frames = vec![0.0; new * FRAME_SIZE];
                    for frame in 0..new {
                        formula_frame(&expr, frame, new, frame_mut(&mut frames, frame));
                    }
                    "Formula".to_owned()
                }
            }
        }
        WaveEdit::Morph {
            keys,
            frames: new,
            mode,
        } => {
            for key in keys {
                check(*key)?;
            }
            frames = morph(&frames, keys, check_count(*new)?, *mode)?;
            name
        }
        WaveEdit::Normalize => {
            for frame in frames.as_chunks_mut::<FRAME_SIZE>().0 {
                let peak = frame.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
                if peak > 1e-9 {
                    frame.iter_mut().for_each(|s| *s /= peak);
                }
            }
            name
        }
        WaveEdit::RemoveDc => {
            for frame in frames.as_chunks_mut::<FRAME_SIZE>().0 {
                let mean = frame.iter().sum::<f32>() / FRAME_SIZE as f32;
                frame.iter_mut().for_each(|s| *s -= mean);
            }
            name
        }
        WaveEdit::AddFrame(frame) | WaveEdit::DuplicateFrame(frame) => {
            check(*frame)?;
            if count >= MAX_FRAMES {
                return Err(format!("A table has at most {MAX_FRAMES} frames."));
            }
            let new: Vec<f32> = if matches!(edit, WaveEdit::AddFrame(_)) {
                (0..FRAME_SIZE)
                    .map(|n| (TAU * n as f32 / FRAME_SIZE as f32).sin())
                    .collect()
            } else {
                frame_of(&frames, *frame).to_vec()
            };
            let at = (frame + 1) * FRAME_SIZE;
            frames.splice(at..at, new);
            name
        }
        WaveEdit::RemoveFrame(frame) => {
            check(*frame)?;
            if count == 1 {
                return Err("The table keeps its last frame.".into());
            }
            frames.drain(frame * FRAME_SIZE..(frame + 1) * FRAME_SIZE);
            name
        }
        WaveEdit::Stretch(amount) => {
            if count == 1 {
                frames = frames.repeat(STRETCH_FRAMES);
            }
            let amount = amount.clamp(STRETCH_RANGE.0, STRETCH_RANGE.1);
            let count = frames.len() / FRAME_SIZE;
            let mut spectra = Spectra::new();
            for (n, frame) in frames
                .as_chunks_mut::<FRAME_SIZE>()
                .0
                .iter_mut()
                .enumerate()
            {
                let place = if count > 1 {
                    n as f32 / (count - 1) as f32
                } else {
                    1.0
                };
                spectra.stretch(frame, amount * place);
            }
            name
        }
    };
    let table =
        TableData::new(name, frames).ok_or_else(|| "The table has no frames.".to_owned())?;
    // A formula that makes a new table is a recipe: the files keep the formula.
    Ok(match edit {
        WaveEdit::Formula {
            text,
            frames: FormulaFrames::Table(count),
        } => table.with_recipe(Recipe::Formula {
            text: text.clone(),
            frames: *count,
        }),
        _ => table,
    })
}

/// Make the samples of `recipe`: the same samples in each run for one [`crate::wave::RECIPE_VERSION`].
///
/// # Errors
///
/// Gives a message for a formula with an error, a wrong number of frames,
/// harmonic levels that are not 1 to [`MAX_HARMONICS`] numbers for each of 1
/// to [`MAX_FRAMES`] key frames, or levels that give silence.
pub fn make(recipe: &Recipe) -> Result<Vec<f32>, String> {
    let table = match recipe {
        Recipe::Formula { text, frames } => apply(
            None,
            &WaveEdit::Formula {
                text: text.clone(),
                frames: FormulaFrames::Table(*frames),
            },
        )?,
        Recipe::Harmonics {
            levels,
            frames,
            morph,
        } => {
            let keys = harmonic_table(levels)?;
            match morph {
                None if *frames == levels.len() => keys,
                None => {
                    return Err(
                        "A table of harmonics without a morph has one frame for each list.".into(),
                    );
                }
                Some(mode) => apply(
                    Some(&keys),
                    &WaveEdit::Morph {
                        keys: (0..levels.len()).collect(),
                        frames: *frames,
                        mode: *mode,
                    },
                )?,
            }
        }
    };
    Ok(table.samples().to_vec())
}

/// Make a table of one frame for each list of harmonic levels. The loudest
/// frame gets a peak of 1.
fn harmonic_table(levels: &[Vec<f32>]) -> Result<TableData, String> {
    if levels.is_empty() || levels.len() > MAX_FRAMES {
        return Err(format!("Give 1 to {MAX_FRAMES} lists of harmonic levels."));
    }
    let mut samples = Vec::with_capacity(levels.len() * FRAME_SIZE);
    for (i, list) in levels.iter().enumerate() {
        if list.is_empty() || list.len() > MAX_HARMONICS || list.iter().any(|l| !l.is_finite()) {
            return Err(format!(
                "List {} needs 1 to {MAX_HARMONICS} levels (numbers).",
                i + 1
            ));
        }
        samples.extend((0..FRAME_SIZE).map(|n| {
            let phase = TAU * n as f32 / FRAME_SIZE as f32;
            list.iter()
                .enumerate()
                .map(|(h, level)| level * (phase * (h + 1) as f32).sin())
                .sum::<f32>()
        }));
    }
    let peak = samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    if peak < 1e-6 {
        return Err("The harmonics give silence.".into());
    }
    samples.iter_mut().for_each(|s| *s /= peak);
    TableData::new("Harmonics", samples).ok_or_else(|| "The harmonics give no frame.".to_owned())
}

/// Check a new number of frames.
fn check_count(count: usize) -> Result<usize, String> {
    if (1..=MAX_FRAMES).contains(&count) {
        Ok(count)
    } else {
        Err(format!("A table has 1 to {MAX_FRAMES} frames."))
    }
}

fn frame_of(frames: &[f32], frame: usize) -> &[f32] {
    &frames[frame * FRAME_SIZE..(frame + 1) * FRAME_SIZE]
}

fn frame_mut(frames: &mut [f32], frame: usize) -> &mut [f32] {
    &mut frames[frame * FRAME_SIZE..(frame + 1) * FRAME_SIZE]
}

/// Fill `out` with the values of `expr` for frame `frame` of `count`.
fn formula_frame(expr: &Expr, frame: usize, count: usize, out: &mut [f32]) {
    let y = if count > 1 {
        frame as f64 / (count - 1) as f64
    } else {
        0.0
    };
    for (n, sample) in out.iter_mut().enumerate() {
        let x = n as f64 / FRAME_SIZE as f64;
        let rand = random(frame * FRAME_SIZE + n);
        let value = expr.eval(x, y, rand) as f32;
        *sample = if value.is_finite() { value } else { 0.0 };
    }
}

/// Give a random value from -1 to 1 for `index`, the same in each run (SplitMix64).
fn random(index: usize) -> f64 {
    let mut z = (index as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    (z >> 11) as f64 / (1_u64 << 53) as f64 * 2.0 - 1.0
}

/// Give `count` frames with the frames `keys` of `frames` at their relative
/// places and a morph between them. Before the first and after the last key
/// the frames are copies of the key.
fn morph(
    frames: &[f32],
    keys: &[usize],
    count: usize,
    mode: MorphMode,
) -> Result<Vec<f32>, String> {
    let old = frames.len() / FRAME_SIZE;
    let mut keys = keys.to_vec();
    keys.sort_unstable();
    keys.dedup();
    if keys.is_empty() {
        return Err("Mark one key frame or more.".into());
    }
    // The new place of each key: the same part of the table.
    let place = |key: usize| {
        if old > 1 {
            (key as f32 * (count - 1) as f32 / (old - 1) as f32).round() as usize
        } else {
            0
        }
    };
    let mut placed: Vec<(usize, &[f32])> = keys
        .iter()
        .map(|&key| (place(key), frame_of(frames, key)))
        .collect();
    // Two keys at one place: the later key wins.
    placed.dedup_by(|b, a| {
        if a.0 == b.0 {
            a.1 = b.1;
            true
        } else {
            false
        }
    });
    let mut out = vec![0.0; count * FRAME_SIZE];
    let mut spectra = Spectra::new();
    let (first, last) = (placed[0], placed[placed.len() - 1]);
    for frame in 0..count {
        let target = frame_mut(&mut out, frame);
        if frame <= first.0 {
            target.copy_from_slice(first.1);
        } else if frame >= last.0 {
            target.copy_from_slice(last.1);
        } else {
            let after = placed.partition_point(|(at, _)| *at <= frame);
            let (a, b) = (placed[after - 1], placed[after]);
            let t = (frame - a.0) as f32 / (b.0 - a.0) as f32;
            match mode {
                MorphMode::Crossfade => {
                    for ((out, a), b) in target.iter_mut().zip(a.1).zip(b.1) {
                        *out = a + (b - a) * t;
                    }
                }
                MorphMode::Spectral => spectra.morph(a.1, b.1, t, target),
            }
        }
    }
    Ok(out)
}

/// The FFT plans and buffers for the spectral edits of frames.
struct Spectra {
    planner: FftPlanner<f32>,
    a: Vec<Complex32>,
    b: Vec<Complex32>,
}

impl Spectra {
    fn new() -> Self {
        Self {
            planner: FftPlanner::new(),
            a: vec![Complex32::default(); FRAME_SIZE],
            b: vec![Complex32::default(); FRAME_SIZE],
        }
    }

    /// Put the spectrum of `frame` into `bins`.
    fn forward(planner: &mut FftPlanner<f32>, frame: &[f32], bins: &mut [Complex32]) {
        for (bin, sample) in bins.iter_mut().zip(frame) {
            *bin = Complex32::new(*sample, 0.0);
        }
        planner.plan_fft_forward(FRAME_SIZE).process(bins);
    }

    /// Write the wave of the bins 1 to `FRAME_SIZE / 2 - 1` of `bins` (and
    /// the DC of bin 0) into `out`. The other half is made from them.
    fn inverse(planner: &mut FftPlanner<f32>, bins: &mut [Complex32], out: &mut [f32]) {
        bins[FRAME_SIZE / 2] = Complex32::default();
        for h in 1..FRAME_SIZE / 2 {
            bins[FRAME_SIZE - h] = bins[h].conj();
        }
        planner.plan_fft_inverse(FRAME_SIZE).process(bins);
        for (sample, bin) in out.iter_mut().zip(bins.iter()) {
            *sample = bin.re / FRAME_SIZE as f32;
        }
    }

    /// Write the spectral morph of `a` and `b` at `t` (0 to 1) into `out`.
    fn morph(&mut self, a: &[f32], b: &[f32], t: f32, out: &mut [f32]) {
        Self::forward(&mut self.planner, a, &mut self.a);
        Self::forward(&mut self.planner, b, &mut self.b);
        for h in 0..=FRAME_SIZE / 2 {
            let (x, y) = (self.a[h], self.b[h]);
            let level = x.norm() + (y.norm() - x.norm()) * t;
            // A harmonic that is silent on one side takes the phase of the other.
            let (pa, pb) = match (x.norm() > 1e-9, y.norm() > 1e-9) {
                (true, true) => (x.arg(), y.arg()),
                (true, false) => (x.arg(), x.arg()),
                (false, _) => (y.arg(), y.arg()),
            };
            let turn = (pb - pa + std::f32::consts::PI).rem_euclid(TAU) - std::f32::consts::PI;
            self.a[h] = Complex32::from_polar(level, pa + turn * t);
        }
        Self::inverse(&mut self.planner, &mut self.a, out);
    }

    /// Move harmonic `h` of `frame` to `1 + (h - 1) × (1 + amount)`
    /// (rounded). Harmonics above the frame limit are dropped.
    fn stretch(&mut self, frame: &mut [f32], amount: f32) {
        Self::forward(&mut self.planner, frame, &mut self.a);
        self.b.fill(Complex32::default());
        self.b[0] = self.a[0];
        for h in 1..FRAME_SIZE / 2 {
            let to = (1.0 + (h - 1) as f32 * (1.0 + amount)).round();
            if to >= 1.0 && to < (FRAME_SIZE / 2) as f32 {
                self.b[to as usize] += self.a[h];
            }
        }
        Self::inverse(&mut self.planner, &mut self.b, frame);
    }
}

/// Give the level (the peak of its sine) and the phase (radians, of a sine)
/// of the harmonics 1 to `count` of `frame`.
pub fn harmonics(frame: &[f32], count: usize) -> Vec<[f32; 2]> {
    let mut bins = vec![Complex32::default(); FRAME_SIZE];
    Spectra::forward(&mut FftPlanner::new(), frame, &mut bins);
    (1..=count.min(FRAME_SIZE / 2 - 1))
        .map(|h| {
            let bin = bins[h] * (2.0 / FRAME_SIZE as f32);
            // A sine `sin(φ + 2πhx)` has the bin `-i e^{iφ}`: turn back by 90°.
            [bin.norm(), (bin * Complex32::i()).arg()]
        })
        .collect()
}

/// Set harmonic `harmonic` (from 1) of `frame` to the level `level` (the
/// peak of its sine) and the phase `phase` (radians, of a sine).
pub fn set_harmonic(frame: &mut [f32], harmonic: usize, level: f32, phase: f32) {
    let now = harmonics(frame, harmonic)
        .get(harmonic - 1)
        .copied()
        .unwrap_or_default();
    for (n, sample) in frame.iter_mut().enumerate() {
        let angle = TAU * (harmonic * n) as f32 / FRAME_SIZE as f32;
        *sample += level * (angle + phase).sin() - now[0] * (angle + now[1]).sin();
    }
}

/// Draw a straight line into `frame` from `from` to `to` (points `[x, y]`,
/// `x` from 0 to 1, `y` the value). The samples between both `x` get the line.
pub fn draw_line(frame: &mut [f32], from: [f32; 2], to: [f32; 2]) {
    draw_curve(frame, from, to, 0.0);
}

/// Draw a curve into `frame` from `from` to `to` like [`draw_line`]. The
/// bend (-1 to 1) makes the curve slow at the start (above 0) or at the end
/// (below 0). 0 is a straight line.
pub fn draw_curve(frame: &mut [f32], from: [f32; 2], to: [f32; 2], bend: f32) {
    let (a, b) = if from[0] <= to[0] {
        (from, to)
    } else {
        (to, from)
    };
    let bend = if from[0] <= to[0] { bend } else { -bend };
    let last = frame.len() - 1;
    let start = (a[0].clamp(0.0, 1.0) * last as f32).round() as usize;
    let end = (b[0].clamp(0.0, 1.0) * last as f32).round() as usize;
    // An exponent of 1 is a line: 4 at the most bend.
    let exponent = 4.0_f32.powf(bend.clamp(-1.0, 1.0));
    for (n, sample) in frame.iter_mut().enumerate().take(end + 1).skip(start) {
        let t = if end > start {
            (n - start) as f32 / (end - start) as f32
        } else {
            1.0
        };
        *sample = a[1] + (b[1] - a[1]) * t.powf(exponent);
    }
}

#[cfg(test)]
mod tests;
