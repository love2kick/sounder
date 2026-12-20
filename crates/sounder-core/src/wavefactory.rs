//! The factory wavetables: tables that the code makes, so there is no
//! licence question.
//!
//! Each table has [`FRAMES`] frames. A shape table reads a function of the
//! phase and the frame position at 4 times the frame size and keeps the
//! harmonics up to half the frame size, so a frame has no folded
//! harmonics. A spectrum table gives the level and the phase of each
//! harmonic. Each table has no DC and a peak of 1 on its loudest frame.
//!
//! [`table`] makes a table on each call (a few milliseconds): call it
//! outside the audio thread. A factory table that nobody edited goes into a
//! project or a preset with its name and [`VERSION`] only: the load makes it
//! again (see [`crate::wave::TableData`]). A change of a maker changes the
//! sound of saved projects, so it needs a new [`VERSION`] and the old maker
//! stays.

use std::f32::consts::{PI, TAU};

use crate::wave::{FRAME_SIZE, TableData};
use rustfft::FftPlanner;
use rustfft::num_complex::Complex32;

/// The version of the makers. A saved factory table has it.
pub const VERSION: u32 = 1;

/// The number of frames of a factory table.
pub const FRAMES: usize = 32;

/// The oversampling of the shape tables before the band limit.
const OVERSAMPLE: usize = 4;

/// The highest harmonic of a spectrum table.
const TOP: usize = FRAME_SIZE / 2 - 1;

/// How a factory table gets its frames.
#[derive(Clone, Copy)]
enum Maker {
    /// The value at phase `x` (0 to 1) and position `y` (0 to 1).
    Shape(fn(f32, f32) -> f32),
    /// The level and the phase (radians, of a sine) of harmonic `h` (from 1)
    /// at position `y`.
    Spectrum(fn(f32, usize) -> (f32, f32)),
}

/// A factory table: its name, its group and its maker.
struct Factory {
    name: &'static str,
    group: &'static str,
    maker: Maker,
}

/// All factory tables, in the order of the menus.
const TABLES: [Factory; 28] = [
    shape("Basic Shapes", "Basic", basic_shapes),
    shape("PWM", "Basic", pwm),
    shape("Skew Triangle", "Basic", skew_triangle),
    spectrum("Harmonic Sweep", "Harmonic", harmonic_sweep),
    spectrum("Odd Harmonics", "Harmonic", odd_harmonics),
    spectrum("Even Harmonics", "Harmonic", even_harmonics),
    spectrum("Partial Scan", "Harmonic", partial_scan),
    spectrum("Organ Drawbars", "Harmonic", organ),
    spectrum("Comb Sweep", "Harmonic", comb),
    spectrum("Bell Bright", "Harmonic", bell),
    spectrum("Vowels AEIOU", "Vocal", vowels),
    spectrum("Choir Ooh Aah", "Vocal", choir),
    spectrum("Formant Sweep", "Vocal", formant_sweep),
    spectrum("Talk Yeah", "Vocal", talk),
    shape("FM Sweep", "FM", fm_1_1),
    shape("FM 2 to 1", "FM", fm_2_1),
    shape("FM 3 to 1", "FM", fm_3_1),
    shape("FM Feedback", "FM", fm_feedback),
    shape("Sync Saw", "Sync", sync_saw),
    shape("Sync Square", "Sync", sync_square),
    shape("Sync Sine", "Sync", sync_sine),
    shape("Bit Crush", "Digital", bit_crush),
    shape("Sample Steps", "Digital", sample_steps),
    shape("Digital Glitch", "Digital", glitch),
    spectrum("Noise Spectra", "Noise", noise_spectra),
    shape("Noise Grit", "Noise", noise_grit),
    shape("Wavefold", "Drive", wavefold),
    shape("Phase Distortion", "Drive", phase_distortion),
];

const fn shape(name: &'static str, group: &'static str, f: fn(f32, f32) -> f32) -> Factory {
    Factory {
        name,
        group,
        maker: Maker::Shape(f),
    }
}

const fn spectrum(
    name: &'static str,
    group: &'static str,
    f: fn(f32, usize) -> (f32, f32),
) -> Factory {
    Factory {
        name,
        group,
        maker: Maker::Spectrum(f),
    }
}

/// Give the names and the groups of the factory tables, in menu order.
pub fn names() -> impl Iterator<Item = (&'static str, &'static str)> {
    TABLES.iter().map(|t| (t.name, t.group))
}

/// Make the factory table `name` (the case does not matter), or `None` if
/// there is no table with this name. The table keeps its origin: a save
/// writes its name, not its samples.
pub fn table(name: &str) -> Option<TableData> {
    let (name, samples) = samples(name)?;
    Some(TableData::factory(name, samples))
}

/// Give the exact name and the samples of the factory table `name`, or
/// `None` if there is no table with this name.
pub(crate) fn samples(name: &str) -> Option<(&'static str, Vec<f32>)> {
    let factory = TABLES.iter().find(|t| t.name.eq_ignore_ascii_case(name))?;
    let mut planner = FftPlanner::<f32>::new();
    let mut samples = Vec::with_capacity(FRAMES * FRAME_SIZE);
    for frame in 0..FRAMES {
        let y = frame as f32 / (FRAMES - 1) as f32;
        let bins = match factory.maker {
            Maker::Shape(f) => shape_bins(&mut planner, |x| f(x, y)),
            Maker::Spectrum(f) => {
                let mut bins = vec![Complex32::default(); FRAME_SIZE];
                for (h, bin) in bins.iter_mut().enumerate().take(TOP + 1).skip(1) {
                    let (level, phase) = f(y, h);
                    // A sine of peak `level` and phase `phase`: see `wavedit::harmonics`.
                    *bin = Complex32::from_polar(level * FRAME_SIZE as f32 / 2.0, phase - PI / 2.0);
                }
                bins
            }
        };
        samples.extend(synthesize(&mut planner, bins));
    }
    let peak = samples.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
    if peak > 1e-9 {
        samples.iter_mut().for_each(|s| *s /= peak);
    }
    Some((factory.name, samples))
}

/// Give the bins 0 to `TOP` of a frame (in the scale of [`FRAME_SIZE`]
/// points) of the shape `f`, read at [`OVERSAMPLE`] times the frame size.
fn shape_bins(planner: &mut FftPlanner<f32>, f: impl Fn(f32) -> f32) -> Vec<Complex32> {
    let size = FRAME_SIZE * OVERSAMPLE;
    let mut bins: Vec<Complex32> = (0..size)
        .map(|n| Complex32::new(f(n as f32 / size as f32), 0.0))
        .collect();
    planner.plan_fft_forward(size).process(&mut bins);
    bins.truncate(FRAME_SIZE);
    let scale = 1.0 / OVERSAMPLE as f32;
    bins.iter_mut().for_each(|b| *b *= scale);
    bins
}

/// Give the frame of the harmonics 1 to `TOP` of `bins` (no DC).
fn synthesize(planner: &mut FftPlanner<f32>, mut bins: Vec<Complex32>) -> Vec<f32> {
    bins[0] = Complex32::default();
    bins[TOP + 1..].fill(Complex32::default());
    for h in 1..=TOP {
        bins[FRAME_SIZE - h] = bins[h].conj();
    }
    planner.plan_fft_inverse(FRAME_SIZE).process(&mut bins);
    bins.iter().map(|b| b.re / FRAME_SIZE as f32).collect()
}

/// Give a random value from 0 to 1 for `seed`, the same in each run.
fn hash(seed: u32) -> f32 {
    let mut z = seed.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    z ^= z >> 16;
    z = z.wrapping_mul(0x7FEB_352D);
    z ^= z >> 15;
    z = z.wrapping_mul(0x846C_A68B);
    z ^= z >> 16;
    z as f32 / u32::MAX as f32
}

fn sine(x: f32) -> f32 {
    (TAU * x).sin()
}

fn saw(x: f32) -> f32 {
    2.0 * x.rem_euclid(1.0) - 1.0
}

fn square(x: f32) -> f32 {
    if x.rem_euclid(1.0) < 0.5 { 1.0 } else { -1.0 }
}

fn triangle(x: f32) -> f32 {
    1.0 - 4.0 * (x.rem_euclid(1.0) - 0.5).abs()
}

/// Give a crossfade of the shapes `shapes` at the position `y`.
fn blend(shapes: &[f32], y: f32) -> f32 {
    let place = y * (shapes.len() - 1) as f32;
    let n = (place as usize).min(shapes.len() - 2);
    let t = place - n as f32;
    shapes[n] + (shapes[n + 1] - shapes[n]) * t
}

fn basic_shapes(x: f32, y: f32) -> f32 {
    blend(&[sine(x), triangle(x), saw(x + 0.5), square(x)], y)
}

fn pwm(x: f32, y: f32) -> f32 {
    let width = 0.5 - 0.47 * y;
    if x < width { 1.0 } else { -1.0 }
}

fn skew_triangle(x: f32, y: f32) -> f32 {
    // The peak moves from the middle to the end: a triangle becomes a saw.
    let peak = 0.5 + 0.49 * y;
    if x < peak {
        2.0 * x / peak - 1.0
    } else {
        1.0 - 2.0 * (x - peak) / (1.0 - peak)
    }
}

/// A saw spectrum: the level `1 / h`.
fn saw_level(h: usize) -> f32 {
    1.0 / h as f32
}

/// A soft edge from 1 to 0 around the harmonic `edge`.
fn soft_edge(h: usize, edge: f32) -> f32 {
    (edge - h as f32 + 1.0).clamp(0.0, 1.0)
}

fn harmonic_sweep(y: f32, h: usize) -> (f32, f32) {
    let edge = 1.0 + 63.0 * y * y;
    (saw_level(h) * soft_edge(h, edge), 0.0)
}

fn odd_harmonics(y: f32, h: usize) -> (f32, f32) {
    let edge = 1.0 + 127.0 * y * y;
    let level = if h % 2 == 1 { saw_level(h) } else { 0.0 };
    (level * soft_edge(h, edge), 0.0)
}

fn even_harmonics(y: f32, h: usize) -> (f32, f32) {
    let edge = 2.0 + 126.0 * y * y;
    let level = if h == 1 || h.is_multiple_of(2) {
        saw_level(h)
    } else {
        0.0
    };
    (level * soft_edge(h, edge), 0.0)
}

fn partial_scan(y: f32, h: usize) -> (f32, f32) {
    // The fundamental and one loud partial that moves from 2 to 32.
    let center = 2.0 + 30.0 * y;
    let level = if h == 1 {
        0.6
    } else {
        (-(h as f32 - center).powi(2) / 0.8).exp()
    };
    (level, 0.0)
}

fn organ(y: f32, h: usize) -> (f32, f32) {
    // The drawbars 16', 8', 5 1/3', 4', 2 2/3', 2', 1 3/5', 1 1/3', 1'
    // play the harmonics 1, 2, 3, 4, 6, 8, 10, 12, 16 of the 16' pipe.
    const BARS: [usize; 9] = [1, 2, 3, 4, 6, 8, 10, 12, 16];
    const SETTINGS: [[f32; 9]; 4] = [
        [8.0, 8.0, 8.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        [8.0, 8.0, 6.0, 8.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        [8.0, 6.0, 8.0, 6.0, 4.0, 5.0, 3.0, 2.0, 4.0],
        [6.0, 8.0, 8.0, 8.0, 8.0, 8.0, 8.0, 8.0, 8.0],
    ];
    let Some(bar) = BARS.iter().position(|&b| b == h) else {
        return (0.0, 0.0);
    };
    let values: Vec<f32> = SETTINGS.iter().map(|s| s[bar]).collect();
    (blend(&values, y) / 8.0, 0.0)
}

fn comb(y: f32, h: usize) -> (f32, f32) {
    let delay = 0.02 + 0.3 * y;
    let notch = (PI * h as f32 * delay).cos().abs();
    (saw_level(h) * notch * soft_edge(h, 200.0), 0.0)
}

fn bell(y: f32, h: usize) -> (f32, f32) {
    const PARTIALS: [(usize, f32); 8] = [
        (1, 1.0),
        (2, 0.6),
        (3, 0.35),
        (5, 0.5),
        (7, 0.4),
        (11, 0.3),
        (13, 0.25),
        (19, 0.2),
    ];
    let Some(&(_, level)) = PARTIALS.iter().find(|(p, _)| *p == h) else {
        return (0.0, 0.0);
    };
    // The high partials fade out toward the end of the table.
    let fade = (-(h as f32 - 1.0) * y * 0.25).exp();
    (level * fade, h as f32 * 0.7)
}

/// The formant frequencies (Hz) and widths of the vowels A, E, I, O, U.
const VOWELS: [[f32; 3]; 5] = [
    [800.0, 1150.0, 2900.0],
    [400.0, 1600.0, 2700.0],
    [250.0, 1750.0, 2600.0],
    [450.0, 800.0, 2830.0],
    [325.0, 700.0, 2530.0],
];

/// Give the level of harmonic `h` of a saw at `f0` Hz through the formants `formants`.
fn formant_level(h: usize, f0: f32, formants: [f32; 3], width: f32) -> f32 {
    let hz = h as f32 * f0;
    let gains = [1.0, 0.5, 0.25];
    let peak: f32 = formants
        .iter()
        .zip(gains)
        .map(|(f, g)| g * (-((hz - f) / (width * (1.0 + f / 2000.0))).powi(2)).exp())
        .sum();
    saw_level(h).sqrt() * (0.03 + peak)
}

/// Give the formants at the position `y` along the vowels `order`.
fn vowel_path(order: &[usize], y: f32) -> [f32; 3] {
    std::array::from_fn(|n| {
        let values: Vec<f32> = order.iter().map(|&v| VOWELS[v][n]).collect();
        blend(&values, y)
    })
}

fn vowels(y: f32, h: usize) -> (f32, f32) {
    let formants = vowel_path(&[0, 1, 2, 3, 4], y);
    (formant_level(h, 110.0, formants, 90.0), 0.0)
}

fn choir(y: f32, h: usize) -> (f32, f32) {
    let formants = vowel_path(&[4, 3, 0], y);
    (formant_level(h, 220.0, formants, 160.0), 0.0)
}

fn formant_sweep(y: f32, h: usize) -> (f32, f32) {
    let formant = 200.0 * 2.0_f32.powf(4.0 * y);
    (
        formant_level(h, 110.0, [formant, formant * 2.5, 3000.0], 70.0),
        0.0,
    )
}

fn talk(y: f32, h: usize) -> (f32, f32) {
    // "Y" (an I), then E, then A.
    let formants = vowel_path(&[2, 2, 1, 0, 0], y);
    (formant_level(h, 82.0, formants, 60.0), 0.0)
}

fn fm(x: f32, ratio: f32, index: f32) -> f32 {
    (TAU * x + index * (TAU * ratio * x).sin()).sin()
}

fn fm_1_1(x: f32, y: f32) -> f32 {
    fm(x, 1.0, 6.0 * y)
}

fn fm_2_1(x: f32, y: f32) -> f32 {
    fm(x, 2.0, 5.0 * y)
}

fn fm_3_1(x: f32, y: f32) -> f32 {
    fm(x, 3.0, 4.0 * y)
}

fn fm_feedback(x: f32, y: f32) -> f32 {
    // The fixed point of `out = sin(2πx + β out)`, found by a few steps.
    let beta = 1.4 * y;
    let mut out = 0.0;
    for _ in 0..12 {
        out = (TAU * x + beta * out).sin();
    }
    out
}

/// The ratio of a sync table at the position `y`: 1 to 8.
fn sync_ratio(y: f32) -> f32 {
    1.0 + 7.0 * y
}

fn sync_saw(x: f32, y: f32) -> f32 {
    saw(x * sync_ratio(y))
}

fn sync_square(x: f32, y: f32) -> f32 {
    square(x * sync_ratio(y))
}

fn sync_sine(x: f32, y: f32) -> f32 {
    // A window on the reset keeps the sync sine from a click.
    sine(x * sync_ratio(y)) * (PI * x).sin().sqrt()
}

fn bit_crush(x: f32, y: f32) -> f32 {
    let steps = 2.0_f32.powf(7.0 - 6.0 * y);
    (sine(x) * steps).round() / steps
}

fn sample_steps(x: f32, y: f32) -> f32 {
    let steps = (64.0 * 2.0_f32.powf(-4.0 * y)).round();
    let held = (x * steps).floor() / steps;
    sine(held)
}

fn glitch(x: f32, y: f32) -> f32 {
    let cell = (x * 64.0) as u32;
    let factor = 1 + (y * 15.0) as u32;
    ((cell * factor) ^ (cell >> 2)) as f32 % 16.0 / 7.5 - 1.0
}

fn noise_spectra(y: f32, h: usize) -> (f32, f32) {
    // A random level and phase for each harmonic, the same on all frames.
    // The low-pass opens over the table.
    let edge = 8.0 + 400.0 * y * y;
    let level = hash(h as u32) / (h as f32).sqrt();
    (level * soft_edge(h, edge), TAU * hash(h as u32 + 7919))
}

fn noise_grit(x: f32, y: f32) -> f32 {
    // Smooth noise of 256 points with less smoothing over the table.
    let points = 256.0;
    let at = x * points;
    let n = at as u32;
    let t = at - n as f32;
    let value = |k: u32| hash(k % 256) * 2.0 - 1.0;
    let noise = value(n) + (value(n + 1) - value(n)) * t;
    let mix = 0.15 + 0.85 * y;
    sine(x) * (1.0 - mix) + noise * mix
}

fn wavefold(x: f32, y: f32) -> f32 {
    let drive = 1.0 + 6.0 * y;
    (sine(x) * drive * PI / 2.0).sin()
}

fn phase_distortion(x: f32, y: f32) -> f32 {
    // The phase runs fast to the knee and slow after it (the CZ saw).
    let knee = 0.5 - 0.48 * y;
    let phase = if x < knee {
        0.5 * x / knee
    } else {
        0.5 + 0.5 * (x - knee) / (1.0 - knee)
    };
    -(TAU * phase).cos()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_factory_tables_load_with_full_level_and_no_dc() {
        assert!(TABLES.len() >= 24);
        let mut seen = std::collections::HashSet::new();
        for (name, group) in names() {
            assert!(seen.insert(name), "{name} twice");
            assert!(!group.is_empty());
            let table = table(name).unwrap();
            assert_eq!(table.frame_count(), FRAMES, "{name}");
            assert_eq!(table.name, name);
            let peak = table.samples().iter().fold(0.0_f32, |m, s| m.max(s.abs()));
            assert!((peak - 1.0).abs() < 1e-5, "{name}: {peak}");
            for frame in 0..FRAMES {
                let samples = table.frame(frame);
                let mean = samples.iter().sum::<f32>() / FRAME_SIZE as f32;
                assert!(mean.abs() < 1e-4, "{name} frame {frame}: {mean}");
            }
            // The frames change over the table.
            assert_ne!(table.frame(0), table.frame(FRAMES - 1), "{name}");
        }
        assert!(table("pwm").is_some());
        assert!(table("Nothing").is_none());
    }
}
