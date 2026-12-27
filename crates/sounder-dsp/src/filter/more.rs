//! More voice filters (phase 106): a diode ladder, a Sallen-Key low pass,
//! a phaser filter, a comb filter and a filter with a drawn response.
//!
//! Each filter keeps its state in a small `Copy` struct and takes
//! coefficients that the voice makes once for each control block.

use std::f32::consts::PI;

use super::{Complex, MAX_CUTOFF_RATIO, div, flush, level_db, mul, warped};
use crate::approx;

/// Give the warped cutoff `g = tan(PI cutoff / rate)` of a cutoff in Hz.
fn warp(cutoff: f32, sample_rate: f32) -> f32 {
    approx::tan_pi(cutoff.clamp(10.0, sample_rate * MAX_CUTOFF_RATIO) / sample_rate)
}

/// Run a one-pole low pass in the topology-preserving form: `alpha` is
/// `g / (1 + g)`, `z` the state. Give the low-pass output.
fn one_pole(z: &mut f32, input: f32, alpha: f32) -> f32 {
    let v = (input - *z) * alpha;
    let low = v + *z;
    *z = flush(low + v);
    low
}

/// The feedback of the diode ladder at the resonance 1: a little above
/// self-oscillation (6.36 for the stage equations of [`DIODE_STAGES`]).
const DIODE_MAX_FEEDBACK: f32 = 6.8;

/// The cutoff scale of the diode ladder: the loop of the coupled stages
/// turns the phase by 180 degrees at 1.024 times the stage frequency. With
/// this scale the resonance peak sits at the cutoff. Without resonance the
/// slope starts about 1.8 octaves below it (a Moog ladder: 1.2 octaves).
const DIODE_CUTOFF_SCALE: f32 = 1.0 / 1.024;

/// The load of each stage on the stage before it.
const DIODE_LOAD: f32 = 0.3;

/// The stage equations of the diode ladder: `y' = A y + b u` (b is the first
/// unit vector). Each stage follows the stage before it and the load of the
/// stage after it pulls it back.
const DIODE_STAGES: [[f32; 4]; 4] = [
    [-1.0 - DIODE_LOAD, DIODE_LOAD, 0.0, 0.0],
    [1.0, -1.0 - DIODE_LOAD, DIODE_LOAD, 0.0],
    [0.0, 1.0, -1.0 - DIODE_LOAD, DIODE_LOAD],
    [0.0, 0.0, 1.0, -1.0],
];

/// The input and the output gain of the diode ladder for each unit of
/// feedback: at the resonance 1 the bass keeps about half its level.
const DIODE_INPUT_GAIN: f32 = 0.25;
const DIODE_OUTPUT_GAIN: f32 = 0.0625;

/// A diode ladder low pass (24 dB/octave, the coupled stages of a TB-303 style filter).
///
/// Four stages where each stage also loads the stage before it. The linear
/// system of the stages is solved without a delay (a 4 x 4 matrix that the
/// coefficients keep), the feedback goes through [`approx::tanh`]. Against
/// the [`super::Ladder`], the resonance takes less bass away and the slope
/// is softer near the cutoff.
#[derive(Debug, Clone, Copy, Default)]
pub struct Diode {
    states: [f32; 4],
}

/// The coefficients of a [`Diode`] for one cutoff and one resonance.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DiodeCoefficients {
    /// The inverse of `I - g A`: the outputs from the states.
    m: [[f32; 4]; 4],
    /// The outputs for an input of 1 with the states at 0.
    p: [f32; 4],
    k: f32,
    input_gain: f32,
    /// The gain after the stages: with the input gain, the resonance keeps half the bass.
    output_gain: f32,
}

impl DiodeCoefficients {
    /// Make the coefficients for a `cutoff` in Hz and a `resonance` from 0 to 1.
    pub fn new(cutoff: f32, resonance: f32, sample_rate: f32) -> Self {
        let g = warp(cutoff * DIODE_CUTOFF_SCALE, sample_rate);
        let mut system = [[0.0; 4]; 4];
        for (row, a) in system.iter_mut().zip(DIODE_STAGES) {
            for (cell, a) in row.iter_mut().zip(a) {
                *cell = -g * a;
            }
        }
        for (i, row) in system.iter_mut().enumerate() {
            row[i] += 1.0;
        }
        let m = invert(system);
        let k = resonance.clamp(0.0, 1.0) * DIODE_MAX_FEEDBACK;
        Self {
            m,
            p: m.map(|row| row[0] * g),
            k,
            input_gain: 1.0 + DIODE_INPUT_GAIN * k,
            output_gain: 1.0 + DIODE_OUTPUT_GAIN * k,
        }
    }
}

/// Give the inverse of a 4 x 4 matrix with a strong diagonal (Gauss-Jordan without pivots).
fn invert(mut a: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut inverse = [[0.0; 4]; 4];
    for (i, row) in inverse.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for col in 0..4 {
        let pivot = 1.0 / a[col][col];
        for j in 0..4 {
            a[col][j] *= pivot;
            inverse[col][j] *= pivot;
        }
        for row in 0..4 {
            if row != col {
                let factor = a[row][col];
                for j in 0..4 {
                    a[row][j] -= factor * a[col][j];
                    inverse[row][j] -= factor * inverse[col][j];
                }
            }
        }
    }
    inverse
}

impl Diode {
    /// Filter one sample with the coefficients `c`.
    pub fn process_with(&mut self, input: f32, c: &DiodeCoefficients) -> f32 {
        // The outputs are `p u + M s`: solve the feedback of the last output first.
        let ms = c.m.map(|row| {
            row.iter()
                .zip(&self.states)
                .map(|(m, s)| m * s)
                .sum::<f32>()
        });
        let u = approx::tanh((input * c.input_gain - c.k * ms[3]) / (1.0 + c.k * c.p[3]));
        for ((state, p), ms) in self.states.iter_mut().zip(c.p).zip(ms) {
            let y = p * u + ms;
            *state = flush(2.0 * y - *state);
        }
        (c.p[3] * u + ms[3]) * c.output_gain
    }
}

impl Diode {
    /// Give the gain in dB at `hz` of the diode ladder with `cutoff` in Hz
    /// and `resonance` (0 to 1), without the soft clip.
    pub fn response_db(hz: f32, cutoff: f32, resonance: f32, rate: f32) -> f32 {
        let w = warped(hz, cutoff * DIODE_CUTOFF_SCALE, rate);
        // Solve (j w I - A) y = b for the last stage.
        let a = DIODE_STAGES.map(|row| row.map(f64::from));
        let mut m: [[Complex; 5]; 4] = [[(0.0, 0.0); 5]; 4];
        for (i, row) in m.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().take(4).enumerate() {
                *cell = (-a[i][j], if i == j { w } else { 0.0 });
            }
        }
        m[0][4] = (1.0, 0.0);
        for col in 0..4 {
            let pivot = m[col][col];
            for cell in &mut m[col] {
                *cell = div(*cell, pivot);
            }
            let pivot_row = m[col];
            for (r, row) in m.iter_mut().enumerate() {
                if r != col {
                    let factor = row[col];
                    for (cell, p) in row.iter_mut().zip(pivot_row) {
                        let q = mul(factor, p);
                        *cell = (cell.0 - q.0, cell.1 - q.1);
                    }
                }
            }
        }
        let stages = m[3][4];
        let k = f64::from(resonance.clamp(0.0, 1.0) * DIODE_MAX_FEEDBACK);
        let gain =
            (1.0 + f64::from(DIODE_INPUT_GAIN) * k) * (1.0 + f64::from(DIODE_OUTPUT_GAIN) * k);
        let h = div(
            (stages.0 * gain, stages.1 * gain),
            (1.0 + k * stages.0, k * stages.1),
        );
        level_db(h)
    }
}

/// A Sallen-Key low pass of 12 dB/octave (the Korg 35 circuit of the MS-20).
///
/// Two one-pole low passes with a high pass in the feedback. The saturation
/// sits inside the loop: a high resonance screams and stays stable.
#[derive(Debug, Clone, Copy, Default)]
pub struct SallenKey {
    first: f32,
    second: f32,
    high: f32,
}

/// The coefficients of a [`SallenKey`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SallenKeyCoefficients {
    alpha: f32,
    alpha0: f32,
    second_beta: f32,
    high_beta: f32,
    k: f32,
}

impl SallenKeyCoefficients {
    /// Make the coefficients for a `cutoff` in Hz and a `resonance` from 0 to 1.
    pub fn new(cutoff: f32, resonance: f32, sample_rate: f32) -> Self {
        let g = warp(cutoff, sample_rate);
        let alpha = g / (1.0 + g);
        // The loop oscillates from k = 2.
        let k = 0.01 + 1.98 * resonance.clamp(0.0, 1.0);
        Self {
            alpha,
            alpha0: 1.0 / (1.0 - k * alpha + k * alpha * alpha),
            second_beta: (k - k * alpha) / (1.0 + g),
            high_beta: -1.0 / (1.0 + g),
            k,
        }
    }
}

impl SallenKey {
    /// Filter one sample with the coefficients `c`.
    pub fn process_with(&mut self, input: f32, c: &SallenKeyCoefficients) -> f32 {
        let y1 = one_pole(&mut self.first, input, c.alpha);
        let feedback = self.high * c.high_beta + self.second * c.second_beta;
        let u = approx::tanh(c.alpha0 * (y1 + feedback));
        let low = one_pole(&mut self.second, u, c.alpha);
        let y = c.k * low;
        // The high pass of the feedback: only its state matters.
        one_pole(&mut self.high, y, c.alpha);
        low
    }
}

impl SallenKey {
    /// Give the gain in dB at `hz` of the Sallen-Key low pass, without the soft clip.
    pub fn response_db(hz: f32, cutoff: f32, resonance: f32, rate: f32) -> f32 {
        let w = warped(hz, cutoff, rate);
        let k = f64::from(0.01 + 1.98 * resonance.clamp(0.0, 1.0));
        // H(s) = 1 / (s^2 + (2 - k) s + 1).
        level_db(div((1.0, 0.0), (1.0 - w * w, (2.0 - k) * w)))
    }
}

/// The number of all-pass stages of the phaser filter: three notches.
const PHASER_STAGES: usize = 6;

/// A phaser filter: six first-order all-pass stages at the cutoff with
/// feedback, added to the input. The notches move with the cutoff.
#[derive(Debug, Clone, Copy, Default)]
pub struct Phaser {
    stages: [f32; PHASER_STAGES],
    last: f32,
}

/// The coefficients of a [`Phaser`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PhaserCoefficients {
    alpha: f32,
    feedback: f32,
}

impl PhaserCoefficients {
    /// Make the coefficients for a `cutoff` in Hz and a `resonance` (the feedback) from 0 to 1.
    pub fn new(cutoff: f32, resonance: f32, sample_rate: f32) -> Self {
        let g = warp(cutoff, sample_rate);
        Self {
            alpha: g / (1.0 + g),
            feedback: 0.9 * resonance.clamp(0.0, 1.0),
        }
    }
}

impl Phaser {
    /// Filter one sample with the coefficients `c`.
    pub fn process_with(&mut self, input: f32, c: &PhaserCoefficients) -> f32 {
        let mut x = input + c.feedback * self.last;
        for state in &mut self.stages {
            // A first-order all pass: 2 x low pass - input.
            x = 2.0 * one_pole(state, x, c.alpha) - x;
        }
        self.last = flush(approx::tanh(x));
        0.5 * (input + x)
    }
}

impl Phaser {
    /// Give the gain in dB at `hz` of the phaser filter, without the soft clip.
    pub fn response_db(hz: f32, cutoff: f32, resonance: f32, rate: f32) -> f32 {
        let w = warped(hz, cutoff, rate);
        // One stage: (1 - j w) / (1 + j w).
        let stage = div((1.0, -w), (1.0, w));
        let chain = (0..PHASER_STAGES).fold((1.0, 0.0), |h, _| mul(h, stage));
        let feedback = f64::from(0.9 * resonance.clamp(0.0, 1.0));
        let y = div(chain, (1.0 - feedback * chain.0, -feedback * chain.1));
        level_db((0.5 * (1.0 + y.0), 0.5 * y.1))
    }
}

/// The lowest pitch of the comb filters in Hz: it sets the length of their delay lines.
pub const MIN_COMB_HZ: f32 = 40.0;

/// Give the length of a comb delay line for a sample rate: the period of
/// [`MIN_COMB_HZ`] and a few samples for the interpolation.
pub fn comb_line_length(sample_rate: f32) -> usize {
    (sample_rate / MIN_COMB_HZ).ceil() as usize + 4
}

/// A comb filter with feedback: peaks at the harmonics of its pitch.
///
/// A positive feedback gives all harmonics, a negative one the odd ones
/// (the delay is half as long, so the pitch stays). The caller keeps the
/// delay line (see [`comb_line_length`]). A one-pole low pass in the loop
/// damps the high harmonics.
#[derive(Debug, Clone, Copy, Default)]
pub struct Comb {
    write: usize,
    damp: f32,
}

/// The coefficients of a [`Comb`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CombCoefficients {
    /// The delay in samples.
    pub(super) delay: f32,
    pub(super) feedback: f32,
    /// The coefficient of the low pass in the loop (1: no damping).
    pub(super) damp: f32,
    /// The gain of the output: a strong feedback has a high peak.
    pub(super) gain: f32,
}

impl CombCoefficients {
    /// Make the coefficients for a pitch `cutoff` in Hz, a `resonance` from 0
    /// to 1 (the feedback), the sign of the feedback, a `damping` from 0 to 1
    /// and the sample rate.
    pub fn new(
        cutoff: f32,
        resonance: f32,
        negative: bool,
        damping: f32,
        sample_rate: f32,
    ) -> Self {
        let pitch = cutoff.clamp(MIN_COMB_HZ, sample_rate * MAX_CUTOFF_RATIO);
        let period = sample_rate / pitch;
        let amount = 0.98 * resonance.clamp(0.0, 1.0);
        Self {
            delay: if negative { 0.5 * period } else { period },
            feedback: if negative { -amount } else { amount },
            damp: 1.0 - 0.9 * damping.clamp(0.0, 1.0),
            gain: 1.0 - 0.7 * amount,
        }
    }
}

impl Comb {
    /// Filter one sample with the coefficients `c` and the delay line `line`.
    pub fn process_with(&mut self, input: f32, line: &mut [f32], c: &CombCoefficients) -> f32 {
        let delayed = read_line(line, self.write, c.delay);
        self.damp = flush(self.damp + (delayed - self.damp) * c.damp);
        let y = input + c.feedback * self.damp;
        write_line(line, &mut self.write, y);
        y * c.gain
    }
}

impl CombCoefficients {
    /// Give the gain in dB of the comb filter at `hz`.
    pub fn response_db(&self, hz: f32, rate: f32) -> f32 {
        level_db(self.response(hz, rate))
    }

    /// Give the complex response of the comb filter at `hz`.
    pub(crate) fn response(&self, hz: f32, rate: f32) -> Complex {
        let w = std::f64::consts::TAU * f64::from(hz) / f64::from(rate);
        let one = w.sin_cos();
        // The line reads between two samples (see `read_line`): the high sound gets weaker.
        let delay = f64::from(self.delay).max(1.0);
        let (whole, t) = (delay.floor(), delay.fract());
        let phase = (w * whole).sin_cos();
        let read = mul((phase.1, -phase.0), (1.0 - t + t * one.1, -t * one.0));
        // The low pass of the loop: c / (1 - (1 - c) z^-1).
        let c = f64::from(self.damp);
        let damp = div((c, 0.0), (1.0 - (1.0 - c) * one.1, (1.0 - c) * one.0));
        let loop_gain = mul(damp, read);
        let g = f64::from(self.feedback);
        div(
            (f64::from(self.gain), 0.0),
            (1.0 - g * loop_gain.0, -g * loop_gain.1),
        )
    }
}

/// Give the sample `delay` samples before the write place `write` of `line`,
/// with a linear interpolation. The delay goes from 1 to the length - 2.
pub(crate) fn read_line(line: &[f32], write: usize, delay: f32) -> f32 {
    let len = line.len();
    if len < 4 {
        return 0.0;
    }
    let delay = delay.clamp(1.0, (len - 2) as f32);
    let whole = delay as usize;
    let t = delay - whole as f32;
    let a = line[(write + len - whole) % len];
    let b = line[(write + len - whole - 1) % len];
    a + (b - a) * t
}

/// Write `value` at the write place of `line` and move the place one sample on.
pub(crate) fn write_line(line: &mut [f32], write: &mut usize, value: f32) {
    if line.is_empty() {
        return;
    }
    let place = *write % line.len();
    line[place] = value;
    *write = (place + 1) % line.len();
}

/// The number of bands of the drawn filter.
pub const DRAWN_BANDS: usize = 8;

/// The octaves of the bands of the drawn filter around the cutoff.
const DRAWN_OCTAVES: [f32; DRAWN_BANDS] = [-3.5, -2.5, -1.5, -0.5, 0.5, 1.5, 2.5, 3.5];

/// The Q of each band of the drawn filter: about one octave wide.
const DRAWN_Q: f32 = 1.4;

/// The range of a drawn response in dB to each side of 0 dB.
pub const DRAWN_RANGE_DB: f32 = 24.0;

/// Give the gain of each band of the drawn filter for a response: points
/// `[x, y]` from 0 to 1 in order of `x` (see
/// `sounder_core::route::RoutePatch::responses`). The result is the
/// amplitude `A` of each peaking band (`10^(dB / 40)`).
pub fn drawn_gains(points: &[[f32; 2]]) -> [f32; DRAWN_BANDS] {
    DRAWN_OCTAVES.map(|octave| {
        let x = (octave + 4.0) / 8.0;
        let y = curve_at(points, x);
        10.0_f32.powf((y - 0.5) * 2.0 * DRAWN_RANGE_DB / 40.0)
    })
}

/// Give the value of a line through `points` at `x`: the first and the last
/// point hold their values outside, no points give 0.5.
fn curve_at(points: &[[f32; 2]], x: f32) -> f32 {
    match points {
        [] => 0.5,
        [first, ..] if x <= first[0] => first[1],
        [.., last] if x >= last[0] => last[1],
        _ => points.windows(2).find(|w| x <= w[1][0]).map_or(0.5, |w| {
            let span = (w[1][0] - w[0][0]).max(1e-6);
            w[0][1] + (w[1][1] - w[0][1]) * (x - w[0][0]) / span
        }),
    }
}

/// A filter with a drawn response: [`DRAWN_BANDS`] peaking bands one octave
/// apart around the cutoff. The bands move with the cutoff.
#[derive(Debug, Clone, Copy, Default)]
pub struct Drawn {
    bands: [[f32; 2]; DRAWN_BANDS],
}

/// The coefficients of a [`Drawn`] filter: `b0 b1 b2 a1 a2` of each band.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DrawnCoefficients {
    bands: [[f32; 5]; DRAWN_BANDS],
}

impl DrawnCoefficients {
    /// Make the coefficients for a `cutoff` in Hz and the band gains of [`drawn_gains`].
    pub fn new(cutoff: f32, gains: &[f32; DRAWN_BANDS], sample_rate: f32) -> Self {
        let mut bands = [[1.0, 0.0, 0.0, 0.0, 0.0]; DRAWN_BANDS];
        for ((band, octave), a) in bands.iter_mut().zip(DRAWN_OCTAVES).zip(gains) {
            let hz = cutoff * approx::exp2(octave);
            if hz >= sample_rate * 0.45 || hz < 10.0 {
                // A band out of range stays flat.
                continue;
            }
            let cycles = hz / sample_rate;
            let (sin, cos) = (
                approx::sin_cycles(cycles),
                approx::sin_cycles(cycles + 0.25),
            );
            let alpha = sin / (2.0 * DRAWN_Q);
            let a0 = 1.0 / (1.0 + alpha / a);
            *band = [
                (1.0 + alpha * a) * a0,
                -2.0 * cos * a0,
                (1.0 - alpha * a) * a0,
                -2.0 * cos * a0,
                (1.0 - alpha / a) * a0,
            ];
        }
        Self { bands }
    }

    /// Give the gain in dB of the coefficients at `hz`.
    pub fn response_db(&self, hz: f32, sample_rate: f32) -> f32 {
        let w = 2.0 * PI * hz.min(sample_rate * 0.499) / sample_rate;
        let (c1, s1, c2, s2) = (w.cos(), -w.sin(), (2.0 * w).cos(), -(2.0 * w).sin());
        self.bands
            .iter()
            .map(|[b0, b1, b2, a1, a2]| {
                let num = (b0 + b1 * c1 + b2 * c2, b1 * s1 + b2 * s2);
                let den = (1.0 + a1 * c1 + a2 * c2, a1 * s1 + a2 * s2);
                let level = (num.0 * num.0 + num.1 * num.1) / (den.0 * den.0 + den.1 * den.1);
                10.0 * level.max(1e-12).log10()
            })
            .sum::<f32>()
    }
}

impl Drawn {
    /// Filter one sample with the coefficients `c` (transposed direct form II).
    pub fn process_with(&mut self, input: f32, c: &DrawnCoefficients) -> f32 {
        let mut x = input;
        for (state, [b0, b1, b2, a1, a2]) in self.bands.iter_mut().zip(c.bands) {
            let y = b0 * x + state[0];
            state[0] = flush(b1 * x - a1 * y + state[1]);
            state[1] = flush(b2 * x - a2 * y);
            x = y;
        }
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    /// Give the peak output of a sine at `hz` after the filter settles.
    fn gain_at(hz: f32, mut filter: impl FnMut(f32) -> f32) -> f32 {
        let mut peak = 0.0_f32;
        for n in 0..24_000 {
            let output = filter((2.0 * PI * hz * n as f32 / RATE).sin() * 0.1) / 0.1;
            assert!(output.is_finite());
            if n > 12_000 {
                peak = peak.max(output.abs());
            }
        }
        peak
    }

    #[test]
    fn the_diode_ladder_passes_bass_cuts_highs_and_rings() {
        let run = |hz: f32, resonance: f32| {
            let c = DiodeCoefficients::new(1_000.0, resonance, RATE);
            let mut filter = Diode::default();
            gain_at(hz, |x| filter.process_with(x, &c))
        };
        assert!(run(40.0, 0.0) > 0.7, "{}", run(40.0, 0.0));
        assert!(run(8_000.0, 0.0) < 0.01, "{}", run(8_000.0, 0.0));
        assert!(run(1_000.0, 0.9) > 4.0 * run(1_000.0, 0.0));
        // A high resonance oscillates and stays in range.
        let c = DiodeCoefficients::new(500.0, 1.0, RATE);
        let mut filter = Diode::default();
        let mut peak = 0.0_f32;
        for n in 0..RATE as usize {
            let out = filter.process_with(if n == 0 { 1.0 } else { 0.0 }, &c);
            assert!(out.is_finite() && out.abs() < 4.0);
            if n > 24_000 {
                peak = peak.max(out.abs());
            }
        }
        assert!(peak > 0.01, "{peak}");
    }

    #[test]
    fn the_diode_resonance_peaks_at_the_cutoff_and_the_knee_is_near_it() {
        let run = |hz: f32, resonance: f32| {
            let c = DiodeCoefficients::new(1_000.0, resonance, RATE);
            let mut filter = Diode::default();
            gain_at(hz, |x| filter.process_with(x, &c))
        };
        // The loudest frequency of a resonant filter is within a third of an octave of the cutoff.
        let peak = (0..=40)
            .map(|n| 250.0 * 2_f32.powf(n as f32 / 10.0))
            .max_by(|a, b| run(*a, 0.7).total_cmp(&run(*b, 0.7)))
            .unwrap();
        assert!((800.0..1_260.0).contains(&peak), "{peak}");
        assert!(run(1_000.0, 0.7) > 2.0 * run(40.0, 0.7));
        // Without resonance two octaves below the cutoff keep most of the level.
        assert!(run(250.0, 0.0) > 0.6, "{}", run(250.0, 0.0));
        // The response for the plot agrees with the filter.
        for hz in [100.0, 1_000.0, 3_000.0] {
            let db = Diode::response_db(hz, 1_000.0, 0.5, RATE);
            let measured = 20.0 * run(hz, 0.5).log10();
            assert!((db - measured).abs() < 1.5, "{hz}: {db} {measured}");
        }
    }

    #[test]
    fn the_sallen_key_low_pass_has_a_peak_and_stays_stable() {
        let run = |hz: f32, resonance: f32| {
            let c = SallenKeyCoefficients::new(1_000.0, resonance, RATE);
            let mut filter = SallenKey::default();
            gain_at(hz, |x| filter.process_with(x, &c))
        };
        assert!(run(100.0, 0.0) > 0.8);
        assert!(run(10_000.0, 0.0) < 0.05);
        assert!(run(1_000.0, 0.9) > 2.0 * run(1_000.0, 0.0));
        let c = SallenKeyCoefficients::new(15_000.0, 1.0, RATE);
        let mut filter = SallenKey::default();
        for n in 0..RATE as usize {
            let out = filter.process_with((n as f32 * 0.3).sin(), &c);
            assert!(out.is_finite() && out.abs() < 4.0);
        }
    }

    #[test]
    fn the_phaser_makes_a_notch_and_passes_far_frequencies() {
        let c = PhaserCoefficients::new(1_000.0, 0.0, RATE);
        let run = |hz: f32| {
            let mut filter = Phaser::default();
            gain_at(hz, |x| filter.process_with(x, &c))
        };
        // Six stages turn the phase by 540 degrees at most: notches where it is 180 and 540.
        let notch = (100..4_000)
            .step_by(25)
            .map(|hz| run(hz as f32))
            .fold(f32::MAX, f32::min);
        assert!(notch < 0.1, "{notch}");
        assert!(run(20.0) > 0.95);
    }

    #[test]
    fn the_comb_rings_at_its_pitch_and_the_negative_comb_at_odd_harmonics() {
        let mut line = vec![0.0; comb_line_length(RATE)];
        let run = |hz: f32, negative: bool, line: &mut [f32]| {
            line.fill(0.0);
            let c = CombCoefficients::new(200.0, 0.9, negative, 0.0, RATE);
            let mut filter = Comb::default();
            gain_at(hz, |x| filter.process_with(x, line, &c))
        };
        assert!(run(400.0, false, &mut line) > 3.0 * run(300.0, false, &mut line));
        assert!(run(600.0, true, &mut line) > 3.0 * run(400.0, true, &mut line));
        // A pitch below the line length takes the lowest pitch.
        let c = CombCoefficients::new(5.0, 1.0, false, 0.5, RATE);
        let mut filter = Comb::default();
        for n in 0..RATE as usize {
            assert!(
                filter
                    .process_with((n as f32 * 0.01).sin(), &mut line, &c)
                    .is_finite()
            );
        }
    }

    #[test]
    fn the_drawn_filter_follows_its_curve() {
        let flat = drawn_gains(&[]);
        assert!(flat.iter().all(|a| (a - 1.0).abs() < 1e-6));
        // +24 dB below the cutoff, -24 dB above it.
        let shelf = drawn_gains(&[[0.0, 1.0], [0.45, 1.0], [0.55, 0.0], [1.0, 0.0]]);
        let c = DrawnCoefficients::new(1_000.0, &shelf, RATE);
        let mut filter = Drawn::default();
        let low = gain_at(150.0, |x| filter.process_with(x, &c));
        let mut filter = Drawn::default();
        let high = gain_at(7_000.0, |x| filter.process_with(x, &c));
        assert!(low > 8.0 && high < 0.15, "{low} {high}");
        let db = |hz: f32| c.response_db(hz, RATE);
        assert!(
            (20.0 * low.log10() - db(150.0)).abs() < 1.5,
            "{}",
            db(150.0)
        );
        assert!(db(7_000.0) < -15.0);
        // Bands above the top of the range stay flat.
        let c = DrawnCoefficients::new(20_000.0, &shelf, RATE);
        assert!(c.response_db(1_800.0, RATE) > 15.0);
        assert!(c.response_db(21_000.0, RATE).abs() < 6.0);
    }

    #[test]
    fn the_matrix_inverse_is_exact_for_the_diode_system() {
        let a = [
            [3.0, -1.0, 0.0, 0.0],
            [-0.5, 2.0, -0.5, 0.0],
            [0.0, -0.5, 2.0, -0.5],
            [0.0, 0.0, -0.5, 1.5],
        ];
        let inverse = invert(a);
        for (i, row) in a.iter().enumerate() {
            for j in 0..4 {
                let dot: f32 = row.iter().zip(&inverse).map(|(x, inv)| x * inv[j]).sum();
                let expected = if i == j { 1.0 } else { 0.0 };
                assert!((dot - expected).abs() < 1e-5);
            }
        }
    }
}
