//! The warp modes of the oscillators: two warps for each oscillator change
//! the phase, the copy level or the value of the wave.
//!
//! - Phase warps: Sync, Bend + and -, PWM, Asym + and -, Mirror, Remap (a
//!   drawn curve), FM (from another oscillator or the noise), Phase dist and
//!   Formant (a sync with a window: the formants move up).
//! - Spectral warps: Spectral LP and HP move a brick-wall filter over the
//!   harmonics. They read two band-limited copies and crossfade them.
//! - Value warps: Flip (the wave turns over from a point of the cycle),
//!   Quantize, AM and RM (from another oscillator or the noise).
//!
//! A phase warp makes the wave faster in parts of the cycle. The read takes
//! the copy for the fastest part (the increment times the largest slope of
//! the warp), so the warps keep the band limit. A warp that makes a step at
//! the end of the cycle (Sync, Mirror, Remap, Formant) or at the flip point
//! gets a BLEP there. Quantize and the value warps can add harmonics above
//! half the sample rate: they are effects that make a rough sound.
//!
//! Each warp has an amount from 0 to 1. Amount 0 does not change the wave.

use std::f32::consts::TAU;

use sounder_core::wave::{FRAME_SIZE, MAX_REMAP_POINTS, TableData};

use crate::approx;
use crate::wavebank::WaveBank;
use crate::wavetable::{LEVELS, Wavetable, level_for};

/// The names of the warp modes, in the order of the steps of a warp.
pub const WARP_NAMES: [&str; 18] = [
    "Off",
    "Sync",
    "Bend +",
    "Bend -",
    "PWM",
    "Asym +",
    "Asym -",
    "Flip",
    "Mirror",
    "Quantize",
    "Remap",
    "FM",
    "AM",
    "RM",
    "Phase dist",
    "Spectral LP",
    "Spectral HP",
    "Formant",
];

/// The names of the sources of the FM, AM and RM warps.
pub const WARP_SOURCES: [&str; 4] = ["Osc 1", "Osc 2", "Osc 3", "Noise"];

/// The source step of the noise.
pub const NOISE_SOURCE: usize = 3;

/// The phase change of the FM warp for amount 1 and a full source, in cycles.
const FM_DEPTH: f32 = 1.0;

/// The largest slope of the warps for the choice of the copy.
const MAX_SLOPE: f32 = 64.0;

/// The extra factor of the increment for the copy choice of a phase warp.
const MARGIN: f32 = 2.0;

/// The distance before an edge for the value just before it, in cycles.
const EPSILON: f32 = 1e-6;

/// The distance for the slope on each side of an edge, in cycles.
const DELTA: f32 = 1e-4;

/// A warp mode. See the module documentation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Warp {
    #[default]
    Off,
    Sync,
    BendPlus,
    BendMinus,
    Pwm,
    AsymPlus,
    AsymMinus,
    Flip,
    Mirror,
    Quantize,
    Remap,
    Fm,
    Am,
    Rm,
    PhaseDist,
    SpectralLow,
    SpectralHigh,
    Formant,
}

impl Warp {
    /// Give the mode of a step of [`WARP_NAMES`].
    pub(crate) fn from_step(step: f32) -> Self {
        const ALL: [Warp; WARP_NAMES.len()] = [
            Warp::Off,
            Warp::Sync,
            Warp::BendPlus,
            Warp::BendMinus,
            Warp::Pwm,
            Warp::AsymPlus,
            Warp::AsymMinus,
            Warp::Flip,
            Warp::Mirror,
            Warp::Quantize,
            Warp::Remap,
            Warp::Fm,
            Warp::Am,
            Warp::Rm,
            Warp::PhaseDist,
            Warp::SpectralLow,
            Warp::SpectralHigh,
            Warp::Formant,
        ];
        ALL.get(step as usize).copied().unwrap_or_default()
    }

    /// Tell if the warp reads the source signal (FM, AM, RM).
    pub(crate) fn uses_source(self) -> bool {
        matches!(self, Self::Fm | Self::Am | Self::Rm)
    }

    /// Tell if the warp makes corners inside the cycle that alias on high
    /// notes: the warps that [`super::warp_over`] runs at twice the rate.
    pub(crate) fn has_corners(self) -> bool {
        matches!(
            self,
            Self::Pwm | Self::Flip | Self::Mirror | Self::Remap | Self::PhaseDist
        )
    }

    /// Tell if the warp changes the phase.
    fn moves_phase(self) -> bool {
        matches!(
            self,
            Self::Sync
                | Self::BendPlus
                | Self::BendMinus
                | Self::Pwm
                | Self::AsymPlus
                | Self::AsymMinus
                | Self::Mirror
                | Self::Remap
                | Self::Fm
                | Self::PhaseDist
                | Self::Formant
        )
    }
}

/// A remap curve, ready for the audio thread: points with a straight line
/// between them, flat before the first and after the last point.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Remap {
    x: [f32; MAX_REMAP_POINTS],
    y: [f32; MAX_REMAP_POINTS],
    count: usize,
    /// The largest slope of the curve (at least 1).
    slope: f32,
}

impl Default for Remap {
    fn default() -> Self {
        Self {
            x: [0.0; MAX_REMAP_POINTS],
            y: [0.0; MAX_REMAP_POINTS],
            count: 0,
            slope: 1.0,
        }
    }
}

impl Remap {
    /// Make a curve from points `[x, y]` in the order of `x` (see
    /// [`sounder_core::wave::WavePatch::remaps`]). No points: no change.
    pub(crate) fn new(points: &[[f32; 2]]) -> Self {
        let mut remap = Self::default();
        for (n, point) in points.iter().take(MAX_REMAP_POINTS).enumerate() {
            remap.x[n] = point[0];
            remap.y[n] = point[1];
            remap.count = n + 1;
        }
        for n in 1..remap.count {
            let dx = remap.x[n] - remap.x[n - 1];
            if dx > 1e-6 {
                let slope = ((remap.y[n] - remap.y[n - 1]) / dx).abs();
                remap.slope = remap.slope.max(slope.min(MAX_SLOPE));
            }
        }
        remap
    }

    /// Give the `x` of the points before and after `p` (2 when there is none).
    fn neighbors(&self, p: f32) -> (f32, f32) {
        let points = &self.x[..self.count];
        let after = points.partition_point(|x| *x <= p);
        let before = after.checked_sub(1).map_or(2.0, |i| self.x[i]);
        (before, points.get(after).copied().unwrap_or(2.0))
    }

    /// Give the curve value at `p` (0 to 1).
    fn map(&self, p: f32) -> f32 {
        if self.count == 0 {
            return p;
        }
        let points = &self.x[..self.count];
        let after = points.partition_point(|x| *x <= p);
        if after == 0 {
            return self.y[0];
        }
        if after == self.count {
            return self.y[self.count - 1];
        }
        let (x0, x1) = (self.x[after - 1], self.x[after]);
        let (y0, y1) = (self.y[after - 1], self.y[after]);
        y0 + (y1 - y0) * (p - x0) / (x1 - x0)
    }
}

/// A table that an oscillator reads.
#[derive(Clone, Copy)]
pub(crate) enum TableRef<'a> {
    /// A built-in table.
    Builtin(&'a Wavetable),
    /// A user table.
    User(&'a WaveBank),
    /// The frames of a user table without copies, for the pictures of the panel.
    Raw(&'a TableData),
}

impl TableRef<'_> {
    /// Give the sample at `phase` and `position` for the phase `increment`.
    #[inline(always)]
    pub(crate) fn sample(self, phase: f32, position: f32, increment: f32) -> f32 {
        match self {
            Self::Builtin(table) => table.sample(phase, position, increment),
            Self::User(bank) => bank.sample(phase, position, increment),
            Self::Raw(table) => raw_sample(table, phase, position),
        }
    }
}

/// A table that the warps read: a built-in table, a user table, or the
/// frames of a user table for a picture.
pub(crate) trait WaveRead {
    /// Give the sample at `phase` and `position` for the phase `increment`.
    fn read_at(&self, phase: f32, position: f32, increment: f32) -> f32;

    /// Give the sample of copy `level` (with a part, see [`WaveBank::sample_level`]).
    fn read_level(&self, phase: f32, position: f32, level: f32) -> f32;
}

impl WaveRead for Wavetable {
    #[inline(always)]
    fn read_at(&self, phase: f32, position: f32, increment: f32) -> f32 {
        self.sample(phase, position, increment)
    }

    fn read_level(&self, phase: f32, position: f32, level: f32) -> f32 {
        self.sample_level(phase, position, level)
    }
}

impl WaveRead for WaveBank {
    #[inline(always)]
    fn read_at(&self, phase: f32, position: f32, increment: f32) -> f32 {
        self.sample(phase, position, increment)
    }

    fn read_level(&self, phase: f32, position: f32, level: f32) -> f32 {
        self.sample_level(phase, position, level)
    }
}

impl WaveRead for TableData {
    fn read_at(&self, phase: f32, position: f32, _increment: f32) -> f32 {
        raw_sample(self, phase, position)
    }

    /// The picture shows the filter as a fade of the wave.
    fn read_level(&self, phase: f32, position: f32, level: f32) -> f32 {
        raw_sample(self, phase, position) * (1.0 - level / LEVELS as f32).max(0.0)
    }
}

/// Give the value of the frames of `table` at `phase` and `position` with
/// linear interpolations.
fn raw_sample(table: &TableData, phase: f32, position: f32) -> f32 {
    let place = position.clamp(0.0, 1.0) * (table.frame_count() - 1) as f32;
    let frame = place as usize;
    let mix = place - frame as f32;
    let read = |frame: usize| {
        let samples = table.frame(frame);
        let x = phase.clamp(0.0, 1.0) * FRAME_SIZE as f32;
        let index = (x as usize).min(FRAME_SIZE - 1);
        let t = x - index as f32;
        let a = samples[index];
        let b = samples[(index + 1) % FRAME_SIZE];
        a + (b - a) * t
    };
    let a = read(frame);
    if mix == 0.0 {
        a
    } else {
        a + (read(frame + 1) - a) * mix
    }
}

/// The warps of one oscillator for one frame. See the module documentation.
pub(crate) struct Warper<'a, T: WaveRead> {
    /// The table and the position in it.
    pub(crate) table: &'a T,
    pub(crate) position: f32,
    /// The two warp modes, in their order.
    pub(crate) modes: [Warp; 2],
    /// The curve of the remap warp.
    pub(crate) remap: &'a Remap,
    /// The source signal of the FM, AM and RM warps, from -1 to 1.
    pub(crate) source: f32,
    /// The phase increment of the source, for the copy choice of the FM.
    pub(crate) source_increment: f32,
    /// The reads for each frame: 1, or 2 with [`super::warp_over`]. The
    /// choice of the copy takes the increment of a frame, so the wave has the
    /// same harmonics in both cases.
    pub(crate) reads: f32,
}

impl<T: WaveRead> Warper<'_, T> {
    /// Give the sample at the oscillator phase `t` (0 to 1) with the phase
    /// `increment` and the `amounts` of the two warps, with the corrections
    /// of the steps and the corners.
    ///
    /// The places with a step or a corner: the end of the cycle when a phase
    /// warp or a flip is on, the flip point, and the corners of a phase warp
    /// before the first phase warp (a later warp moves them).
    #[inline(always)]
    pub(crate) fn sample(&self, t: f32, increment: f32, amounts: [f32; 2]) -> f32 {
        let mut value = self.eval(t, increment, amounts);
        if !self
            .modes
            .iter()
            .any(|mode| mode.moves_phase() || *mode == Warp::Flip)
        {
            return value;
        }
        let mut moved = false;
        let mut shaped = false;
        for (mode, a) in self.modes.into_iter().zip(amounts) {
            if a <= 0.0 {
                continue;
            }
            shaped |= mode.moves_phase() || mode == Warp::Flip;
            match mode {
                Warp::Flip => value += self.near(1.0 - a, t, increment, amounts),
                _ if moved => {}
                Warp::Pwm => value += self.near(1.0 - 0.95 * a, t, increment, amounts),
                Warp::Mirror => value += self.near(0.5, t, increment, amounts),
                Warp::PhaseDist => value += self.near(0.5 - 0.49 * a, t, increment, amounts),
                Warp::Remap => {
                    let (before, after) = self.remap.neighbors(t);
                    value += self.near(before, t, increment, amounts);
                    value += self.near(after, t, increment, amounts);
                }
                _ => {}
            }
            moved |= mode.moves_phase();
        }
        if shaped && (t < increment || t > 1.0 - increment) {
            let x = if t < 0.5 { t } else { t - 1.0 } / increment;
            value += self.correction(0.0, x, increment, amounts);
        }
        value
    }

    /// Give the correction of the edge at `edge` (0 to 1, not the cycle end)
    /// for the phase `t`, or 0 when `t` is more than one sample away.
    fn near(&self, edge: f32, t: f32, increment: f32, amounts: [f32; 2]) -> f32 {
        if edge <= 0.0 || edge >= 1.0 {
            return 0.0;
        }
        let mut d = t - edge;
        if d > 0.5 {
            d -= 1.0;
        } else if d < -0.5 {
            d += 1.0;
        }
        if d.abs() < increment {
            self.correction(edge, d / increment, increment, amounts)
        } else {
            0.0
        }
    }

    /// Give the correction at `x` samples from `edge` (-1 to 1): a BLEP for
    /// the step of the value and a BLAMP for the step of the slope there.
    fn correction(&self, edge: f32, x: f32, increment: f32, amounts: [f32; 2]) -> f32 {
        let at = |t: f32| self.eval(t, increment, amounts);
        // The values just before and at the edge. The cycle ends at 1.
        let left_place = if edge == 0.0 { 1.0 } else { edge - EPSILON };
        let (left, right) = (at(left_place), at(edge));
        let left_slope = (left - at(left_place - DELTA)) / DELTA;
        let right_slope = (at(edge + DELTA) - right) / DELTA;
        let step = right - left;
        // The slope change for each sample.
        let bend = (right_slope - left_slope) * increment;
        if x < 0.0 {
            let u = 1.0 + x;
            0.5 * step * u * u + bend * u * u * u / 6.0
        } else {
            let u = 1.0 - x;
            -0.5 * step * u * u + bend * u * u * u / 6.0
        }
    }

    /// Give the warped value at the oscillator phase `t` without the BLEPs.
    #[inline(always)]
    fn eval(&self, t: f32, increment: f32, amounts: [f32; 2]) -> f32 {
        let mut p = t;
        let mut slope = 1.0_f32;
        let mut gain = 1.0;
        let (mut low, mut high) = (0.0, 0.0);
        let mut flip = false;
        for (mode, a) in self.modes.into_iter().zip(amounts) {
            if a <= 0.0 {
                continue;
            }
            match mode {
                Warp::Sync => {
                    let ratio = approx::exp2(4.0 * a);
                    p = approx::wrap(p * ratio);
                    slope *= ratio;
                }
                Warp::BendPlus | Warp::BendMinus => {
                    let k = if mode == Warp::BendPlus { 0.9 } else { -0.9 } * a;
                    p -= k * approx::sin_cycles_positive(p) / TAU;
                    slope *= 1.0 + 0.9 * a;
                }
                Warp::AsymPlus | Warp::AsymMinus => {
                    // Slow in the first half and fast in the second (Asym +), with
                    // the same speed at both ends of the cycle: no corner at the wrap.
                    let k = if mode == Warp::AsymPlus { 0.9 } else { -0.9 } * a;
                    p -= k * (1.0 - approx::sin_cycles_positive(p + 0.25)) / TAU;
                    slope *= 1.0 + 0.9 * a;
                }
                Warp::Pwm => {
                    let width = 1.0 - 0.95 * a;
                    p = (p / width).min(1.0);
                    slope /= width;
                }
                Warp::Mirror => {
                    let mirrored = if p < 0.5 { 2.0 * p } else { 2.0 - 2.0 * p };
                    p += a * (mirrored - p);
                    slope *= 1.0 + a;
                }
                Warp::Remap => {
                    p += a * (self.remap.map(p) - p);
                    slope *= 1.0 + a * (self.remap.slope - 1.0);
                }
                Warp::Fm => {
                    p = approx::wrap(p + a * FM_DEPTH * self.source);
                    slope *= 1.0 + a * FM_DEPTH * TAU * self.source_increment / increment.max(1e-6);
                }
                Warp::PhaseDist => {
                    let knee = 0.5 - 0.49 * a;
                    p = if p < knee {
                        p * 0.5 / knee
                    } else {
                        0.5 + (p - knee) * 0.5 / (1.0 - knee)
                    };
                    slope *= 0.5 / knee;
                }
                Warp::Formant => {
                    let ratio = approx::exp2(2.0 * a);
                    p = approx::wrap(p * ratio);
                    slope *= ratio;
                    let wet = (4.0 * a).min(1.0);
                    let window = 0.5 - 0.5 * approx::sin_cycles_positive(t + 0.25);
                    gain *= 1.0 - wet + wet * window;
                }
                Warp::SpectralLow => low = a,
                Warp::SpectralHigh => high = a,
                Warp::Flip => flip = true,
                Warp::Off | Warp::Quantize | Warp::Am | Warp::Rm => {}
            }
        }
        let increment = increment * self.reads;
        if increment * slope >= 0.5 {
            // Even the fundamental is above half the sample rate.
            return 0.0;
        }
        // A phase warp makes harmonics past its fastest part (the side bands
        // of a phase modulation), a flip makes corners: the read takes a copy
        // with fewer harmonics.
        let margin = if slope > 1.0 || flip { MARGIN } else { 1.0 };
        let read_increment = increment * (slope * margin).min(MAX_SLOPE);
        let mut value = if low > 0.0 || high > 0.0 {
            let level = level_for(read_increment) as f32;
            let top = LEVELS as f32;
            let full = if low > 0.0 {
                self.table
                    .read_level(p, self.position, level + low * (top - 1.0 - level))
            } else {
                self.table.read_at(p, self.position, read_increment)
            };
            if high > 0.0 {
                full - self
                    .table
                    .read_level(p, self.position, top - high * (top - level))
            } else {
                full
            }
        } else {
            self.table.read_at(p, self.position, read_increment)
        };
        value *= gain;
        for (mode, a) in self.modes.into_iter().zip(amounts) {
            if a <= 0.0 {
                continue;
            }
            match mode {
                Warp::Flip if t >= 1.0 - a => value = -value,
                Warp::Quantize => {
                    let steps = approx::exp2(1.0 + 7.0 * (1.0 - a));
                    value = (value * steps).round() / steps;
                }
                Warp::Am => value *= 1.0 - a * 0.5 * (1.0 - self.source),
                Warp::Rm => value *= 1.0 - a + a * self.source,
                _ => {}
            }
        }
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wavetable;

    /// Give the warps `modes` on the basic table at `position` (0: sine, 2/3: saw).
    fn warper(remap: &Remap, modes: [Warp; 2], position: f32) -> Warper<'_, Wavetable> {
        Warper {
            table: &wavetable::tables()[0],
            position,
            modes,
            remap,
            source: 0.5,
            source_increment: 0.01,
            reads: 1.0,
        }
    }

    #[test]
    fn amount_zero_keeps_the_wave() {
        let remap = Remap::new(&[[0.0, 1.0], [1.0, 0.0]]);
        let sine = &wavetable::tables()[0];
        for (step, name) in WARP_NAMES.iter().enumerate() {
            let mode = Warp::from_step(step as f32);
            let w = warper(&remap, [mode, mode], 0.0);
            for t in [0.0, 0.13, 0.5, 0.99] {
                assert_eq!(
                    w.sample(t, 0.01, [0.0, 0.0]),
                    sine.sample(t, 0.0, 0.01),
                    "{}",
                    name
                );
            }
        }
    }

    #[test]
    fn warps_change_the_wave_and_stay_in_range() {
        let remap = Remap::new(&[[0.0, 0.0], [0.3, 0.9], [1.0, 1.0]]);
        for (step, name) in WARP_NAMES.iter().enumerate().skip(1) {
            let mode = Warp::from_step(step as f32);
            let w = warper(&remap, [mode, Warp::Off], 2.0 / 3.0);
            let mut changed = false;
            for n in 0..64 {
                let t = n as f32 / 64.0;
                let value = w.sample(t, 0.002, [0.8, 0.0]);
                assert!(value.abs() < 1.6, "{} {t}: {value}", name);
                changed |= (value - w.sample(t, 0.002, [0.0, 0.0])).abs() > 0.01;
            }
            assert!(changed, "{}", name);
        }
    }

    #[test]
    fn the_blep_removes_the_step_of_the_sync() {
        // With a sync ratio that is not whole, the wave makes a step at the
        // cycle end. The BLEP takes a quarter of the step away from the
        // samples half a step before and after the wrap.
        let remap = Remap::default();
        let w = warper(&remap, [Warp::Sync, Warp::Off], 0.0);
        let increment = 0.01;
        let before = w.sample(1.0 - 0.5 * increment, increment, [0.3, 0.0]);
        let after = w.sample(0.5 * increment, increment, [0.3, 0.0]);
        let raw_before = w.eval(1.0 - 0.5 * increment, increment, [0.3, 0.0]);
        let raw_after = w.eval(0.5 * increment, increment, [0.3, 0.0]);
        let raw = raw_after - raw_before;
        assert!(raw.abs() > 0.5);
        assert!(((after - before) - 0.75 * raw).abs() < 0.05 * raw.abs());
    }

    #[test]
    fn remap_follows_its_points() {
        let remap = Remap::new(&[[0.25, 0.0], [0.75, 1.0]]);
        assert_eq!(remap.map(0.1), 0.0);
        assert_eq!(remap.map(0.5), 0.5);
        assert_eq!(remap.map(0.9), 1.0);
        assert_eq!(remap.slope, 2.0);
        assert_eq!(Remap::default().map(0.3), 0.3);
    }
}

#[cfg(test)]
mod alias_tests {
    use std::f32::consts::TAU;

    use rustfft::FftPlanner;
    use rustfft::num_complex::Complex32;
    use sounder_core::wave::{FRAME_SIZE, TableData};

    use super::*;

    /// The FFT size: the tones are exact bins of it.
    const SIZE: usize = 1 << 15;

    /// Give the loudest part of `signal` that is not a harmonic of bin `k`,
    /// in dB against all harmonics.
    fn alias_db(signal: &[f32], k: usize) -> f32 {
        let mut bins: Vec<Complex32> = signal.iter().map(|s| Complex32::new(*s, 0.0)).collect();
        FftPlanner::new().plan_fft_forward(SIZE).process(&mut bins);
        let magnitudes = bins[..SIZE / 2].iter().map(|c| c.norm()).enumerate();
        let (mut harmonics, mut worst) = (0.0, 0.0_f32);
        for (bin, magnitude) in magnitudes {
            if bin % k == 0 {
                harmonics += magnitude * magnitude;
            } else {
                worst = worst.max(magnitude);
            }
        }
        20.0 * (worst / harmonics.sqrt()).max(1e-12).log10()
    }

    /// Give the worst aliasing of warp `mode` at 50 % on a saw table, for
    /// tones from 60 Hz to 3.4 kHz at 48 kHz.
    fn worst_aliasing(bank: &WaveBank, mode: Warp) -> f32 {
        let remap = Remap::new(&[[0.0, 0.0], [0.3, 0.7], [1.0, 1.0]]);
        let warper = Warper {
            table: bank,
            position: 0.0,
            modes: [mode, Warp::Off],
            remap: &remap,
            source: 0.0,
            source_increment: 0.0,
            reads: 1.0,
        };
        let mut worst = f32::NEG_INFINITY;
        // Odd bins: a folded harmonic never falls on a harmonic.
        let mut k = 41;
        while k < 2_400 {
            let increment = k as f32 / SIZE as f32;
            let mut phase = 0.0;
            let signal: Vec<f32> = (0..SIZE)
                .map(|_| {
                    let value = warper.sample(phase, increment, [0.5, 0.0]);
                    phase += increment;
                    if phase >= 1.0 {
                        phase -= 1.0;
                    }
                    value
                })
                .collect();
            worst = worst.max(alias_db(&signal, k));
            k = ((k as f32 * 1.5) as usize) | 1;
        }
        worst
    }

    #[test]
    fn smooth_warps_keep_the_band_limit_and_corners_get_corrections() {
        let saw = (0..FRAME_SIZE)
            .map(|n| {
                let x = n as f32 / FRAME_SIZE as f32;
                (1..=1000)
                    .map(|h| (TAU * h as f32 * x).sin() / h as f32)
                    .sum::<f32>()
                    * 0.55
            })
            .collect();
        let bank = WaveBank::new(&TableData::new("Saw", saw).unwrap());
        for (step, name) in WARP_NAMES.iter().enumerate().skip(1) {
            let mode = Warp::from_step(step as f32);
            let db = worst_aliasing(&bank, mode);
            // The warps with corners and the quantize add harmonics that the
            // corrections take away only in part.
            let limit = match mode {
                Warp::Pwm
                | Warp::Flip
                | Warp::Mirror
                | Warp::Remap
                | Warp::PhaseDist
                | Warp::Quantize => -35.0,
                _ => -90.0,
            };
            println!("{}: {db:.1} dB", name);
            assert!(db < limit, "{}: {db:.1} dB", name);
        }
    }
}
